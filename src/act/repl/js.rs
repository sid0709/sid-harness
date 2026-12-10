//! Runs a session script as JavaScript. `sessionFetch` is the only way out to the network.

use std::cell::RefCell;

use boa_engine::object::ObjectInitializer;
use boa_engine::{
    Context, JsError, JsNativeError, JsResult, JsString, JsValue, NativeFunction, Source, js_string,
};

use super::{FetchCall, FetchReply, SessionCookie, cookie_header, parse_url};

const MAX_BODY: usize = 100_000;

thread_local! {
    static ACTIVE: RefCell<Option<Active>> = const { RefCell::new(None) };
}

struct Active {
    origin: String,
    cookies: Vec<SessionCookie>,
    /// The caller's fetch, valid only while `execute` is on the stack.
    data: *mut (),
    call: fn(*mut (), &FetchCall) -> Result<FetchReply, String>,
}

struct DynFetch<'a> {
    inner: &'a mut dyn FnMut(&FetchCall) -> Result<FetchReply, String>,
}

fn call_dyn(data: *mut (), call: &FetchCall) -> Result<FetchReply, String> {
    let fetch = unsafe { &mut *(data as *mut DynFetch<'_>) };
    (fetch.inner)(call)
}

pub(super) fn execute(
    origin: &str,
    source: &str,
    cookies: &[SessionCookie],
    fetch: &mut dyn FnMut(&FetchCall) -> Result<FetchReply, String>,
) -> Result<String, String> {
    let mut adapter = DynFetch { inner: fetch };
    ACTIVE.with(|slot| {
        *slot.borrow_mut() = Some(Active {
            origin: origin.to_string(),
            cookies: cookies.to_vec(),
            data: &mut adapter as *mut DynFetch<'_> as *mut (),
            call: call_dyn,
        });
    });
    let outcome = (|| {
        let mut context = Context::default();
        let function = NativeFunction::from_fn_ptr(|_this, args, context| {
            let (origin, cookies, data, call) = ACTIVE.with(|slot| -> JsResult<_> {
                let active = slot.borrow();
                let active = active
                    .as_ref()
                    .ok_or_else(|| error("the session script is not running"))?;
                Ok((
                    active.origin.clone(),
                    active.cookies.clone(),
                    active.data,
                    active.call,
                ))
            })?;
            let fetch = &mut |request: &FetchCall| call(data, request);
            session_fetch(args, &origin, &cookies, fetch, context)
        });
        context
            .register_global_builtin_callable(js_string!("sessionFetch"), 2, function)
            .map_err(|error| error.to_string())?;
        let wrapped = format!(
            "(() => {{\nconst __result = (() => {{\n{source}\n}})();\nif (typeof __result === \"string\") return __result;\nif (__result == null) return \"\";\nreturn JSON.stringify(__result);\n}})()"
        );
        let value = context
            .eval(Source::from_bytes(wrapped.as_bytes()))
            .map_err(|error| error.to_string())?;
        let text = value
            .to_string(&mut context)
            .map_err(|error| error.to_string())?
            .to_std_string_escaped();
        clip(&text)
    })();
    ACTIVE.with(|slot| *slot.borrow_mut() = None);
    outcome
}

fn session_fetch(
    args: &[JsValue],
    origin: &str,
    cookies: &[SessionCookie],
    fetch: &mut dyn FnMut(&FetchCall) -> Result<FetchReply, String>,
    context: &mut Context,
) -> JsResult<JsValue> {
    let url = arg_string(args.first(), context)?;
    let options = args.get(1).cloned().unwrap_or(JsValue::undefined());
    let method = option_string(&options, "method", context)?
        .unwrap_or_else(|| "GET".into())
        .to_ascii_uppercase();
    if !matches!(
        method.as_str(),
        "GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD"
    ) {
        return Err(error(format!(
            "{method} is not a method sessionFetch can send"
        )));
    }
    let body = option_string(&options, "body", context)?.unwrap_or_default();
    if body.len() > MAX_BODY {
        return Err(error(format!(
            "the body is longer than {MAX_BODY} characters"
        )));
    }
    let headers = option_headers(&options, context)?;
    let (url_origin, host, path) = parse_url(&url).map_err(error)?;
    if url_origin != origin {
        return Err(error(format!(
            "{url} is not on {origin}: a script stays on the origin it was given"
        )));
    }
    let cookie = cookie_header(&host, &path, cookies);
    if cookie.is_empty() {
        return Err(error(format!(
            "the profile has no login cookie for {origin}"
        )));
    }
    let reply = fetch(&FetchCall {
        url,
        method,
        body,
        headers,
        cookie,
    })
    .map_err(error)?;
    let mut object = ObjectInitializer::new(context);
    object.property(
        js_string!("text"),
        JsString::from(reply.text),
        boa_engine::property::Attribute::all(),
    );
    object.property(
        js_string!("status"),
        reply.status as i32,
        boa_engine::property::Attribute::all(),
    );
    object.property(
        js_string!("ok"),
        (200..300).contains(&reply.status),
        boa_engine::property::Attribute::all(),
    );
    Ok(object.build().into())
}

fn arg_string(value: Option<&JsValue>, context: &mut Context) -> JsResult<String> {
    let Some(value) = value else {
        return Err(error("sessionFetch needs an address"));
    };
    js_string(value, context)
}

fn option_string(options: &JsValue, name: &str, context: &mut Context) -> JsResult<Option<String>> {
    let Some(object) = options.as_object() else {
        return if options.is_undefined() || options.is_null() {
            Ok(None)
        } else {
            Err(error("sessionFetch options must be an object"))
        };
    };
    let value = object.get(JsString::from(name), context)?;
    if value.is_undefined() || value.is_null() {
        return Ok(None);
    }
    Ok(Some(js_string(&value, context)?))
}

fn option_headers(options: &JsValue, context: &mut Context) -> JsResult<Vec<(String, String)>> {
    let Some(object) = options.as_object() else {
        return Ok(Vec::new());
    };
    let headers = object.get(js_string!("headers"), context)?;
    let Some(headers) = headers.as_object() else {
        return if headers.is_undefined() || headers.is_null() {
            Ok(Vec::new())
        } else {
            Err(error("headers must be an object"))
        };
    };
    let mut out = Vec::new();
    for key in headers.own_property_keys(context)? {
        let name = key.to_string();
        if name.eq_ignore_ascii_case("cookie") {
            continue;
        }
        let value = headers.get(JsString::from(name.as_str()), context)?;
        out.push((name, js_string(&value, context)?));
    }
    Ok(out)
}

fn js_string(value: &JsValue, context: &mut Context) -> JsResult<String> {
    Ok(value.to_string(context)?.to_std_string_escaped())
}

fn error(message: impl Into<String>) -> JsError {
    JsNativeError::typ().with_message(message.into()).into()
}

fn clip(text: &str) -> Result<String, String> {
    const MAX_ANSWER: usize = 40_000;
    if text.chars().count() > MAX_ANSWER {
        let end = text
            .char_indices()
            .nth(MAX_ANSWER)
            .map(|(at, _)| at)
            .unwrap_or(text.len());
        Ok(format!("{}… (cut)", &text[..end]))
    } else {
        Ok(text.to_string())
    }
}
