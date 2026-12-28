//! Runs a session script as JavaScript (Boa). `sessionFetch` is its only way out to the network, and `console` its way to say
//! something: the answer is what it printed, then what it returned.
//!
//! The script is the body of an async function, so it may `await` (and `return`) as a browser console allows; `sessionFetch`
//! answers at once, and `await` on its answer gives the same answer.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use boa_engine::builtins::promise::PromiseState;
use boa_engine::object::ObjectInitializer;
use boa_engine::object::builtins::JsPromise;
use boa_engine::property::Attribute;
use boa_engine::{Context, JsError, JsNativeError, JsResult, JsString, JsValue, NativeFunction, Source, js_string};

use serde_json::Value;

use super::{FetchCall, FetchReply, NEEDS_LEAVE, Script, SessionPort, is_write, origin_of, skill_held};
use crate::browse::SitePage;

/// The loop iterations one function of a script may run, all its loops together: a loop that never ends stops here, with an
/// error the script cannot catch.
const MAX_LOOP_ITERATIONS: u64 = 1_000_000;
/// How long a script may take, its requests included. It is checked at each request and each line printed: a script that only
/// computes is held by the loop limit instead.
const TIME: Duration = Duration::from_secs(180);
/// A body as large as the site tool sends.
const MAX_BODY_BYTES: usize = 1024 * 1024;
/// Headers the browser sets itself: the login above all, which a script never supplies.
const HEADERS_OF_THE_BROWSER: [&str; 4] = ["cookie", "cookie2", "host", "content-length"];
const METHODS: [&str; 6] = ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE"];

/// What a request or a skill's function gives is there when it returns, and is no promise. A script writes `await f().catch(…)` for it as
/// readily as for one, and ended there with "not a callable function"; so a value takes the call and stays as it is.
const NO_PROMISE: &str = "Object.defineProperties(Object.prototype, { catch: { value() { return this.valueOf(); }, writable: true, configurable: true }, finally: { value(then) { then && then(); return this.valueOf(); }, writable: true, configurable: true } });";

thread_local! {
    static ACTIVE: RefCell<Option<Active>> = const { RefCell::new(None) };
}

/// The script that runs on this thread. Set by `execute` and cleared when it returns, or unwinds (`Running`).
struct Active {
    /// The origin `sessionFetch` stays on; none for a script of skills only.
    origin: Option<String>,
    write: bool,
    deadline: Instant,
    printed: Vec<String>,
    /// A change was asked for without leave: a request to the origin, or a skill's.
    held: Option<Held>,
    /// The time ran out.
    late: bool,
    port: Port,
    /// The skills the script was given, those of them allowed to change things, and whether the person chose Read only.
    skills: Vec<String>,
    allowed: Vec<String>,
    read_only: bool,
}

/// What a script was held at for want of the person's leave.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Held {
    Origin,
    Skill(String),
}

/// The caller's port, valid only while `execute` is on the stack: what a request and a function in a site's page go
/// through.
#[derive(Clone, Copy)]
pub(crate) struct Port {
    data: *mut (),
    fetch: fn(*mut (), &FetchCall) -> Result<FetchReply, String>,
    batch: fn(*mut (), &[FetchCall]) -> Vec<Result<FetchReply, String>>,
    native: fn(*mut (), &crate::browse::SkillRequest) -> Result<Value, String>,
    page: fn(*mut (), &SitePage) -> Result<Value, String>,
}

impl Port {
    pub(crate) fn fetch(&self, call: &FetchCall) -> Result<FetchReply, String> {
        (self.fetch)(self.data, call)
    }

    pub(crate) fn fetch_all(&self, calls: &[FetchCall]) -> Vec<Result<FetchReply, String>> {
        (self.batch)(self.data, calls)
    }

    pub(crate) fn native(&self, call: &crate::browse::SkillRequest) -> Result<Value, String> {
        (self.native)(self.data, call)
    }

    pub(crate) fn site_page(&self, call: &SitePage) -> Result<Value, String> {
        (self.page)(self.data, call)
    }
}

struct DynPort<'a> {
    inner: &'a mut dyn SessionPort,
}

fn fetch_dyn(data: *mut (), call: &FetchCall) -> Result<FetchReply, String> {
    // SAFETY: `data` is the `DynPort` that `execute` keeps on its stack for as long as `ACTIVE` holds it.
    let port = unsafe { &mut *(data as *mut DynPort<'_>) };
    port.inner.fetch(call)
}

fn batch_dyn(data: *mut (), calls: &[FetchCall]) -> Vec<Result<FetchReply, String>> {
    // SAFETY: as fetch_dyn, only the synchronous call borrows the port.
    let port = unsafe { &mut *(data as *mut DynPort<'_>) };
    port.inner.fetch_all(calls)
}

fn native_dyn(data: *mut (), call: &crate::browse::SkillRequest) -> Result<Value, String> {
    // SAFETY: as in fetch_dyn, this adapter lives for the current execution.
    let port = unsafe { &mut *(data as *mut DynPort<'_>) };
    port.inner.native(call)
}

fn page_dyn(data: *mut (), call: &SitePage) -> Result<Value, String> {
    // SAFETY: as `fetch_dyn`.
    let port = unsafe { &mut *(data as *mut DynPort<'_>) };
    port.inner.site_page(call)
}

/// Clears `ACTIVE` however `execute` ends, so that no pointer to its stack outlives it.
struct Running;

impl Drop for Running {
    fn drop(&mut self) {
        ACTIVE.with(|slot| *slot.borrow_mut() = None);
    }
}

pub(super) fn execute(script: &Script, port: &mut dyn SessionPort, context: &mut Context, research: &[Value]) -> Result<String, String> {
    let mut adapter = DynPort { inner: port };
    ACTIVE.with(|slot| {
        *slot.borrow_mut() = Some(Active {
            origin: script.origin.clone(),
            write: script.write && !script.read_only,
            deadline: Instant::now() + TIME,
            printed: Vec::new(),
            held: None,
            late: false,
            port: Port { data: &mut adapter as *mut DynPort<'_> as *mut (), fetch: fetch_dyn, batch: batch_dyn, native: native_dyn, page: page_dyn },
            skills: script.skills.clone(),
            allowed: script.allowed.clone(),
            read_only: script.read_only,
        });
    });
    let _running = Running;
    let outcome = evaluate(context, &script.source, &script.skills, research);
    let (printed, held, late) = ACTIVE.with(|slot| {
        slot.borrow_mut().take().map_or((Vec::new(), None, false), |active| (active.printed, active.held, active.late))
    });
    // These are said whatever the script made of them: a script that caught the error still did not do what it asked.
    match held {
        Some(Held::Origin) => return Err(NEEDS_LEAVE.into()),
        Some(Held::Skill(name)) => return Err(skill_held(&name)),
        None => {}
    }
    if late {
        return Err(failed(&format!("it ran out of its {} seconds", TIME.as_secs()), &printed));
    }
    match outcome {
        Ok(value) => Ok(answer(&printed, value)),
        Err(error) => Err(failed(&error, &printed)),
    }
}

/// Runs the script to its end, with the jobs its promises left. The value it returned, as text; none when it returned nothing.
fn evaluate(context: &mut Context, source: &str, skills: &[String], research: &[Value]) -> Result<Option<String>, String> {
    context.runtime_limits_mut().set_loop_iteration_limit(MAX_LOOP_ITERATIONS);
    let shown = |error: JsError| error.to_string();
    context
        .register_global_builtin_callable(js_string!("sessionFetch"), 2, NativeFunction::from_fn_ptr(session_fetch))
        .map_err(shown)?;
    context.register_global_builtin_callable(js_string!("sessionFetchAll"), 1, NativeFunction::from_fn_ptr(fetch_all)).map_err(shown)?;
    context.eval(Source::from_bytes(NO_PROMISE.as_bytes())).map_err(shown)?;
    if !context.global_object().has_own_property(js_string!("sid"), context).map_err(shown)? {
        context.eval(Source::from_bytes(include_bytes!("workspace.js"))).map_err(shown)?;
    }
    if !research.is_empty() {
        // Data is never interpolated as executable source.
        let value = JsValue::from_json(&Value::Array(research.to_vec()), context).map_err(shown)?;
        context.register_global_property(js_string!("__sidBatch"), value, Attribute::all()).map_err(shown)?;
        context.eval(Source::from_bytes("sid.ingest(__sidBatch); delete globalThis.__sidBatch")).map_err(shown)?;
    }
    let print = NativeFunction::from_fn_ptr(print);
    let console = ObjectInitializer::new(context)
        .function(print.clone(), js_string!("log"), 0)
        .function(print.clone(), js_string!("info"), 0)
        .function(print.clone(), js_string!("warn"), 0)
        .function(print.clone(), js_string!("error"), 0)
        .function(print, js_string!("debug"), 0)
        .build();
    context.register_global_property(js_string!("console"), console, Attribute::all()).map_err(shown)?;
    crate::skillset::bind::register(context, skills, source)?;
    // The script's first line is the wrapper's, so the lines an error names are the script's own.
    let wrapped = format!(
        "(async () => {{{source}\n}})().then((value) => value === undefined ? undefined : typeof value === \"string\" ? value : JSON.stringify(value))"
    );
    let promise = context.eval(Source::from_bytes(wrapped.as_bytes())).map_err(shown)?;
    context.run_jobs().map_err(shown)?;
    let promise = promise
        .as_object()
        .and_then(|object| JsPromise::from_object(object).ok())
        .ok_or("the script did not run as a function")?;
    match promise.state() {
        PromiseState::Fulfilled(value) if value.is_undefined() || value.is_null() => Ok(None),
        PromiseState::Fulfilled(value) => Ok(Some(js_text(&value, context).map_err(shown)?)),
        PromiseState::Rejected(reason) => Err(describe(reason, context)),
        PromiseState::Pending => Err("it waited for something that never came: there are no timers or events here, and sessionFetch and the skills' functions answer at once".into()),
    }
}

fn answer(printed: &[String], value: Option<String>) -> String {
    let mut lines: Vec<String> = printed.to_vec();
    lines.extend(value);
    if lines.is_empty() {
        "The script ran and returned nothing. End it with return and what to read, or print it with console.log.".into()
    } else {
        lines.join("\n")
    }
}

fn failed(error: &str, printed: &[String]) -> String {
    if printed.is_empty() {
        format!("The script failed: {error}")
    } else {
        format!("The script failed: {error}\nIt printed before that:\n{}", printed.join("\n"))
    }
}

/// A thrown value as the model reads it: "TypeError: …" for an error, the value itself for anything else.
fn describe(reason: JsValue, context: &mut Context) -> String {
    let error = JsError::from_opaque(reason);
    match error.try_native(context) {
        Ok(native) => native.to_string(),
        Err(_) => error.to_string(),
    }
}

/// `console.log` and the others: the arguments on one line, a string as it is and anything else as JSON.
fn print(_this: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let mut words = Vec::with_capacity(args.len());
    for arg in args {
        words.push(match arg.as_string() {
            Some(text) => text.to_std_string_escaped(),
            None => stringify(arg, context)?.map_or_else(|| js_text(arg, context), Ok)?,
        });
    }
    with_active(|active| {
        if Instant::now() > active.deadline {
            active.late = true;
            return Err(error("the script ran out of time"));
        }
        active.printed.push(words.join(" "));
        Ok(())
    })?;
    Ok(JsValue::undefined())
}

/// Independent reads only. Preflight every address before dispatch and preserve result order.
fn fetch_all(_: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let raw = args.first().ok_or_else(|| error("sessionFetchAll needs an array of HTTPS addresses"))?;
    let urls: Vec<String> = serde_json::from_str(&stringify(raw, context)?.unwrap_or_default())
        .map_err(|_| error("sessionFetchAll needs an array of HTTPS addresses"))?;
    if urls.is_empty() || urls.len() > crate::model::MAX_READ_PAGES {
        return Err(error("sessionFetchAll accepts 1 to 40 URLs per batch"));
    }
    let port = with_active(|active| {
        if Instant::now() > active.deadline {
            active.late = true;
            return Err(error("the script ran out of time"));
        }
        let origin = active.origin.as_ref().ok_or_else(|| error("sessionFetchAll needs an origin"))?;
        if urls.iter().any(|url| origin_of(url).as_ref() != Some(origin)) {
            return Err(error("every request must stay on the eval origin"));
        }
        Ok(active.port)
    })?;
    let calls: Vec<_> = urls.into_iter().map(|url| FetchCall { url, method: "GET".into(), headers: vec![], body: String::new() }).collect();
    let results = (port.batch)(port.data, &calls).into_iter().zip(calls).map(|(r,c)| match r {
        Ok(r) => serde_json::json!({"url":c.url,"status":r.status,"ok":(200..300).contains(&r.status),"text":r.text,"cut":r.cut}),
        Err(why) => serde_json::json!({"url":c.url,"ok":false,"error":why}),
    }).collect();
    JsValue::from_json(&Value::Array(results), context)
}

fn session_fetch(_this: &JsValue, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let url = match args.first() {
        Some(url) if !url.is_undefined() => js_text(url, context)?,
        _ => return Err(error("sessionFetch needs an address")),
    };
    let options = args.get(1).cloned().unwrap_or_default();
    let method = option(&options, "method", context)?
        .map(|method| js_text(&method, context))
        .transpose()?
        .unwrap_or_else(|| "GET".into())
        .trim()
        .to_ascii_uppercase();
    if !METHODS.contains(&method.as_str()) {
        return Err(error(format!("{method} is not a method sessionFetch sends")));
    }
    // A body may be text, or a value that is sent as its JSON.
    let body = match option(&options, "body", context)? {
        None => String::new(),
        Some(body) if body.is_string() => js_text(&body, context)?,
        Some(body) => stringify(&body, context)?.ok_or_else(|| error("the body cannot be written as JSON"))?,
    };
    if body.len() > MAX_BODY_BYTES {
        return Err(error(format!("the body is longer than {} KB", MAX_BODY_BYTES / 1024)));
    }
    let headers = headers(&options, context)?;
    // The fetch is called with `ACTIVE` let go: it waits for the network, and holds nothing of the script's.
    let port = with_active(|active| {
        if Instant::now() > active.deadline {
            active.late = true;
            return Err(error("the script ran out of time"));
        }
        let Some(origin) = active.origin.as_deref() else {
            return Err(error("this script was given no origin: sessionFetch needs the eval's origin (https://host); a skill's functions need none"));
        };
        if origin_of(&url).as_deref() != Some(origin) {
            return Err(error(format!("{url} is not on {origin}: a script stays on the origin it was given")));
        }
        if is_write(&method) && !active.write {
            active.held.get_or_insert(Held::Origin);
            return Err(error(NEEDS_LEAVE));
        }
        Ok(active.port)
    })?;
    let reply = port.fetch(&FetchCall { url, method, body, headers }).map_err(error)?;
    let mut object = ObjectInitializer::new(context);
    object.property(js_string!("text"), JsString::from(reply.text.as_str()), Attribute::all());
    object.property(js_string!("status"), i32::from(reply.status), Attribute::all());
    object.property(js_string!("ok"), (200..300).contains(&reply.status), Attribute::all());
    object.property(js_string!("cut"), reply.cut, Attribute::all());
    Ok(object.build().into())
}

/// What a skill's function may do as it is called: the port, whether the person allowed the skill's changes in this task, and
/// whether they chose Read only. An error when the script's time is up, or when the skill was not given to the script.
pub(crate) fn skill_call(skill: &str) -> JsResult<(Port, bool, bool)> {
    with_active(|active| {
        if Instant::now() > active.deadline {
            active.late = true;
            return Err(error("the script ran out of time"));
        }
        if !active.skills.iter().any(|given| given == skill) {
            return Err(error(format!("the {skill} skill is not given to this script")));
        }
        Ok((active.port, active.allowed.iter().any(|allowed| allowed == skill), active.read_only))
    })
}

/// The port of the script that runs, for a call of the files tool: the chat's own files are the run's to work with.
pub(crate) fn files_call() -> JsResult<Port> {
    with_active(|active| {
        if Instant::now() > active.deadline {
            active.late = true;
            return Err(error("the script ran out of time"));
        }
        Ok(active.port)
    })
}

/// A skill's function was held before a change: the script ends with [`skill_held`] whatever it makes of the error.
pub(crate) fn hold_skill(skill: &str) {
    let _ = with_active(|active| {
        active.held.get_or_insert(Held::Skill(skill.to_string()));
        Ok(())
    });
}

/// Something a skill's function says along the way, as `console.log` prints it.
pub(crate) fn say(line: String) {
    let _ = with_active(|active| {
        active.printed.push(line);
        Ok(())
    });
}

fn with_active<T>(f: impl FnOnce(&mut Active) -> JsResult<T>) -> JsResult<T> {
    ACTIVE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let active = slot.as_mut().ok_or_else(|| error("the session script is not running"))?;
        f(active)
    })
}

/// A field of the options object; none when it is missing, null or undefined.
fn option(options: &JsValue, name: &str, context: &mut Context) -> JsResult<Option<JsValue>> {
    if options.is_undefined() || options.is_null() {
        return Ok(None);
    }
    let object = options.as_object().ok_or_else(|| error("the options of sessionFetch must be an object"))?;
    let value = object.get(JsString::from(name), context)?;
    Ok((!value.is_undefined() && !value.is_null()).then_some(value))
}

fn headers(options: &JsValue, context: &mut Context) -> JsResult<Vec<(String, String)>> {
    let Some(headers) = option(options, "headers", context)? else {
        return Ok(Vec::new());
    };
    let headers = headers.as_object().ok_or_else(|| error("headers must be an object"))?;
    let mut out = Vec::new();
    for key in headers.own_property_keys(context)? {
        let name = key.to_string();
        if HEADERS_OF_THE_BROWSER.iter().any(|own| name.eq_ignore_ascii_case(own)) {
            continue;
        }
        let value = headers.get(key, context)?;
        out.push((name, js_text(&value, context)?));
    }
    Ok(out)
}

/// `JSON.stringify(value)`: none for a value JSON has no words for, such as a function.
pub(crate) fn stringify(value: &JsValue, context: &mut Context) -> JsResult<Option<String>> {
    let json = context.global_object().get(js_string!("JSON"), context)?;
    let json = json.as_object().ok_or_else(|| error("JSON is missing"))?;
    let stringify = json.get(js_string!("stringify"), context)?;
    let stringify = stringify.as_object().ok_or_else(|| error("JSON.stringify is missing"))?;
    let text = stringify.call(&JsValue::from(json), std::slice::from_ref(value), context)?;
    if text.is_undefined() { Ok(None) } else { js_text(&text, context).map(Some) }
}

pub(crate) fn js_text(value: &JsValue, context: &mut Context) -> JsResult<String> {
    Ok(value.to_string(context)?.to_std_string_escaped())
}

pub(crate) fn error(message: impl Into<String>) -> JsError {
    JsNativeError::typ().with_message(message.into()).into()
}
