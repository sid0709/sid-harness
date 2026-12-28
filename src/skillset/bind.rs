//! The skills' functions as a script's globals (`repl`): each a native function of the harness's that takes the script's
//! arguments as JSON, runs the skill's code with the script's port and leave, and hands its answer back as a value. A skill
//! the script names that the person turned off is a global that says so.

use boa_engine::object::{FunctionObjectBuilder, ObjectInitializer};
use boa_engine::property::Attribute;
use boa_engine::{Context, JsResult, JsString, JsValue, NativeFunction, Source, js_string};
use serde_json::Value;

use super::{Ctx, SKILLS, SiteSkill, used_in};
use crate::act::repl::js;
use crate::browse::SitePage;
use crate::repl::{FetchCall, FetchReply, SessionPort};

/// Binds the functions of the skills `given`, and a global that says it is off for each other skill `source` names.
pub(crate) fn register(context: &mut Context, given: &[String], source: &str) -> Result<(), String> {
    let shown = |error: boa_engine::JsError| error.to_string();
    for (at, skill) in SKILLS.iter().enumerate() {
        let on = given.iter().any(|name| name == skill.name);
        if !on && !used_in(source).contains(&skill.name) {
            continue;
        }
        let realm = context.realm().clone();
        let mut object = ObjectInitializer::new(context);
        for (index, function) in skill.functions.iter().enumerate() {
            let native = if on {
                NativeFunction::from_copy_closure(move |_this, args, context| call(at, index, args, context))
            } else {
                NativeFunction::from_copy_closure(move |_this, _args, _context| Err(js::error(off(SKILLS[at]))))
            };
            // `Object.keys` names the functions, for a script that does not know what a skill has.
            let seen = if function.name.starts_with("__") { Attribute::WRITABLE } else { Attribute::all() };
            let name = JsString::from(function.name);
            object.property(name.clone(), FunctionObjectBuilder::new(&realm, native).name(name).constructor(false).build(), seen);
        }
        // A prelude's way to say the site showed it no login, in the words the run hears (`sign_in.rs`).
        let signed_out = NativeFunction::from_copy_closure(move |_this, args, context| {
            let detail = args.first().map(|arg| arg.to_string(context).map(|text| text.to_std_string_escaped())).transpose()?.unwrap_or_default();
            Err(js::error(format!("{}: {}", SKILLS[at].global, super::sign_in::words(SKILLS[at], &detail))))
        });
        object.function(signed_out, js_string!("__signedOut"), 1);
        let object = object.build();
        context.register_global_property(JsString::from(skill.global), object, Attribute::all()).map_err(shown)?;
    }
    files(context).map_err(shown)?;
    for skill in SKILLS.iter().filter(|skill| given.iter().any(|name| name == skill.name)) {
        if !skill.prelude.is_empty() {
            context.eval(Source::from_bytes(skill.prelude.as_bytes())).map_err(|error| format!("the {} skill did not start: {error}", skill.name))?;
        }
    }
    Ok(())
}

/// What the files tool does, by the names a script calls it by, and the arguments each takes in a row.
const FILES: [(&str, &[&str]); 7] = [("read", &["file"]), ("find", &["words", "file"]), ("write", &["file", "text"]), ("change", &["file", "old", "new"]), ("convert", &["file", "to"]), ("unpack", &["file"]), ("list", &[])];

/// Binds `files`: the files tool's calls (`work::tool`) in a script, so that a file is made and handed on in one go. A script wrote
/// `files.write(…)` before it gave the file to a skill, as readily as it calls one, and was told that there is no such thing
/// (2026-12-28). Each gives what the tool says.
fn files(context: &mut Context) -> JsResult<()> {
    let realm = context.realm().clone();
    // `files({do: "write", …})` is the tool's own way to be called.
    let whole = NativeFunction::from_copy_closure(|_this, args, context| {
        let given = args.first().map(|arg| to_json(arg, context)).transpose()?.and_then(|given| given.as_object().cloned()).unwrap_or_default();
        done(given, "files", context)
    });
    let object = FunctionObjectBuilder::new(&realm, whole).name(js_string!("files")).constructor(false).build();
    for (index, (name, _)) in FILES.iter().enumerate() {
        let native = NativeFunction::from_copy_closure(move |_this, args, context| {
            let (name, row) = FILES[index];
            let mut given = serde_json::Map::new();
            let mut row = row.iter();
            for arg in args {
                match to_json(arg, context)? {
                    Value::Object(fields) => given.extend(fields),
                    value => given.extend(row.next().map(|field| ((*field).to_string(), value))),
                }
            }
            given.insert("do".into(), name.into());
            done(given, &format!("files.{name}"), context)
        });
        let name = JsString::from(*name);
        let call = FunctionObjectBuilder::new(&realm, native).name(name.clone()).constructor(false).build();
        object.create_data_property_or_throw(name, call, context)?;
    }
    context.register_global_property(js_string!("files"), object, Attribute::all())
}

/// One call of the files tool: what it says, or why it was not done.
fn done(given: serde_json::Map<String, Value>, by: &str, context: &mut Context) -> JsResult<JsValue> {
    let said = js::files_call()?.native(&crate::browse::SkillRequest::Files(Value::Object(given))).map_err(|why| js::error(format!("{by}: {why}")))?;
    from_json(&said, context)
}

/// What a function of a skill the person turned off answers.
fn off(skill: &SiteSkill) -> String {
    format!(
        "The {} skill is off (Sid's Settings, Plugins & MCPs): its functions do not run. Do this on the site's own pages, or ask the person to turn the skill on.",
        skill.name
    )
}

/// A call of function `index` of skill `at`: the arguments as JSON, the skill's code, its answer as a value.
fn call(at: usize, index: usize, args: &[JsValue], context: &mut Context) -> JsResult<JsValue> {
    let skill: &'static SiteSkill = SKILLS[at];
    let function = &skill.functions[index];
    let mut values = Vec::with_capacity(args.len());
    for arg in args {
        values.push(to_json(arg, context)?);
    }
    let (port, allowed, read_only) = js::skill_call(skill.name)?;
    let mut port = Through(port);
    let mut ctx = Ctx::new(&mut port, skill, allowed, read_only);
    let outcome = (function.run)(&mut ctx, &values);
    for line in std::mem::take(&mut ctx.said) {
        js::say(line);
    }
    if ctx.held {
        js::hold_skill(skill.name);
    }
    match outcome {
        Ok(value) => from_json(&value, context),
        Err(message) => Err(js::error(format!("{}.{}: {message}", skill.global, function.name))),
    }
}

/// The script's port, as a skill's code sends through it.
struct Through(js::Port);

impl SessionPort for Through {
    fn fetch(&mut self, call: &FetchCall) -> Result<FetchReply, String> {
        self.0.fetch(call)
    }

    fn fetch_all(&mut self, calls: &[FetchCall]) -> Vec<Result<FetchReply, String>> {
        self.0.fetch_all(calls)
    }

    fn native(&mut self, call: &crate::browse::SkillRequest) -> Result<Value, String> {
        self.0.native(call)
    }

    fn site_page(&mut self, call: &SitePage) -> Result<Value, String> {
        self.0.site_page(call)
    }
}

/// A script's value as JSON: `undefined` and functions as null.
fn to_json(value: &JsValue, context: &mut Context) -> JsResult<Value> {
    if value.is_undefined() {
        return Ok(Value::Null);
    }
    let Some(text) = js::stringify(value, context)? else {
        return Ok(Value::Null);
    };
    serde_json::from_str(&text).map_err(|error| js::error(format!("an argument is not JSON: {error}")))
}

/// JSON as a script's value, through the script's own `JSON.parse`.
fn from_json(value: &Value, context: &mut Context) -> JsResult<JsValue> {
    if value.is_null() {
        return Ok(JsValue::undefined());
    }
    let text = serde_json::to_string(value).map_err(|error| js::error(error.to_string()))?;
    let json = context.global_object().get(js_string!("JSON"), context)?;
    let json = json.as_object().ok_or_else(|| js::error("JSON is missing"))?;
    let parse = json.get(js_string!("parse"), context)?;
    let parse = parse.as_object().ok_or_else(|| js::error("JSON.parse is missing"))?;
    parse.call(&JsValue::from(json.clone()), &[JsValue::from(JsString::from(text.as_str()))], context)
}
