//! A service of Google's own, asked with the person's login: the request is made on a page of Google's kept out of sight
//! (`google_page.js`), as Google's web apps make theirs, with the key the web app's page carries for every visitor. When Google
//! does not take that key any more, the keys the page carries now are tried, so that a new key needs no new harness.

use std::sync::{Mutex, PoisonError};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

use super::ctx::{Ctx, Reply, brief};

/// A small page, on every host of Google's, which has the session's cookies and nothing to load.
const PATH: &str = "/robots.txt";
const PAGE: &str = include_str!("google_page.js");
/// How a web key begins, and how long it is.
const KEY: (&str, usize) = ("AIza", 39);
/// How many of a page's keys are tried.
const KEYS: usize = 30;

pub(super) struct Service {
    /// The site whose page asks: the origin the authorization is made for.
    pub(super) origin: &'static str,
    /// Where the service is: a request's path goes behind it.
    pub(super) base: &'static str,
    /// The key of the web app, and the page of the web app that carries it, `{uid}` for the account.
    pub(super) key: &'static str,
    pub(super) app: &'static str,
    /// The key that was found when `key` was not taken any more.
    pub(super) found: Mutex<Option<String>>,
}

/// One request: `path` with its query, and what is sent with its kind.
pub(super) struct Ask<'a> {
    pub(super) uid: u64,
    pub(super) method: &'a str,
    pub(super) path: &'a str,
    pub(super) body: Option<(&'a str, String)>,
    /// A time zone the call takes for the computer's own: nothing is asked when it is another.
    pub(super) own_zone: Option<&'a str>,
}

/// A file that goes with a request, as its bytes are.
pub(super) struct File<'a> {
    pub(super) kind: &'a str,
    pub(super) bytes: &'a [u8],
}

impl Service {
    /// The service's answer to `ask`. A key it does not take is a request it did not do, so another key asks again.
    pub(super) fn ask(&self, ctx: &mut Ctx<'_>, ask: &Ask<'_>) -> Result<Reply, String> {
        self.ask_with(ctx, ask, None)
    }

    /// As `ask`, with a file behind the request's own body, which says what the file is to be (`uploadType=multipart`). The page
    /// puts the two together, for a file is bytes and what goes to the page is text.
    pub(super) fn ask_with(&self, ctx: &mut Ctx<'_>, ask: &Ask<'_>, file: Option<&File<'_>>) -> Result<Reply, String> {
        let known = self.found.lock().unwrap_or_else(PoisonError::into_inner).clone().unwrap_or_else(|| self.key.to_string());
        let reply = self.send(ctx, ask, file, &known)?;
        if !key_refused(&reply) {
            return Ok(reply);
        }
        let page = ctx.get(&self.app.replace("{uid}", &ask.uid.to_string()))?;
        for key in keys(&page.text).into_iter().filter(|key| *key != known) {
            let other = self.send(ctx, ask, file, &key)?;
            if !key_refused(&other) {
                *self.found.lock().unwrap_or_else(PoisonError::into_inner) = Some(key);
                return Ok(other);
            }
        }
        Ok(reply)
    }

    fn send(&self, ctx: &mut Ctx<'_>, ask: &Ask<'_>, file: Option<&File<'_>>, key: &str) -> Result<Reply, String> {
        let join = if ask.path.contains('?') { '&' } else { '?' };
        let mut argument = json!({
            "host": self.origin.trim_start_matches("https://"),
            "uid": ask.uid,
            "method": ask.method,
            "url": format!("{}{}{join}key={key}", self.base, ask.path),
        });
        if let Some((kind, body)) = &ask.body {
            argument["type"] = json!(kind);
            argument["body"] = json!(body);
        }
        if let Some(file) = file {
            argument["file"] = json!({"type": file.kind, "data": STANDARD.encode(file.bytes)});
        }
        if let Some(zone) = ask.own_zone {
            argument["ownZone"] = json!(zone);
        }
        // What may have been done is not asked for again by the platform when the page goes away under it.
        if ask.method != "GET" {
            argument["singleDispatch"] = json!(true);
        }
        let answer = ctx.in_page(self.origin, PATH, PAGE, argument)?;
        let status = answer["status"].as_u64().and_then(|status| u16::try_from(status).ok()).unwrap_or(0);
        Ok(Reply { status, text: answer["text"].as_str().unwrap_or_default().to_string(), cut: false })
    }

    /// Why `reply` is not what was asked for, in words the run can act on: with no login, the person is asked to sign in.
    pub(super) fn refusal(&self, ctx: &mut Ctx<'_>, uid: u64, what: &str, reply: &Reply) -> String {
        if matches!(reply.status, 401 | 403)
            && let Some(signed_out) = super::google_accounts::signed_out(ctx, Some(uid))
        {
            return ctx.signed_out(&format!("{what}: {signed_out}"));
        }
        let said = reply.json().ok().and_then(|answer: Value| answer["error"]["message"].as_str().map(|said| format!(": {said}")));
        format!("{what} (HTTP {}){}", reply.status, said.unwrap_or_else(|| brief(&reply.text)))
    }
}

/// One of several requests that do not wait for one another (`Service::ask_all`): what is sent with it is JSON.
pub(super) struct Call {
    pub(super) method: &'static str,
    pub(super) path: String,
    pub(super) body: Option<Value>,
}

impl Call {
    pub(super) fn get(path: impl Into<String>) -> Self {
        Call { method: "GET", path: path.into(), body: None }
    }
}

/// How many requests go to the page at a time: it asks some side by side, and has to be through before the platform gives it up.
const AT_ONCE: usize = 60;

impl Service {
    /// The service's answers to `calls`, in their order. One the network broke off has the status 0.
    pub(super) fn ask_all(&self, ctx: &mut Ctx<'_>, uid: u64, calls: &[Call]) -> Result<Vec<Reply>, String> {
        let mut replies = Vec::with_capacity(calls.len());
        for some in calls.chunks(AT_ONCE) {
            replies.extend(self.send_all(ctx, uid, &some.iter().collect::<Vec<_>>())?);
        }
        let refused: Vec<usize> = (0..calls.len()).filter(|at| key_refused(&replies[*at])).collect();
        // The first that a key kept out looks for the one that is taken now; what was refused for its key was not done.
        let Some((first, rest)) = refused.split_first() else { return Ok(replies) };
        let call = &calls[*first];
        let body = call.body.as_ref().map(|body| ("application/json", body.to_string()));
        replies[*first] = self.ask(ctx, &Ask { uid, method: call.method, path: &call.path, body, own_zone: None })?;
        if !rest.is_empty() && !key_refused(&replies[*first]) {
            let again = self.send_all(ctx, uid, &rest.iter().map(|at| &calls[*at]).collect::<Vec<_>>())?;
            rest.iter().zip(again).for_each(|(at, reply)| replies[*at] = reply);
        }
        Ok(replies)
    }

    fn send_all(&self, ctx: &mut Ctx<'_>, uid: u64, calls: &[&Call]) -> Result<Vec<Reply>, String> {
        if calls.is_empty() {
            return Ok(Vec::new());
        }
        let key = self.found.lock().unwrap_or_else(PoisonError::into_inner).clone().unwrap_or_else(|| self.key.to_string());
        let all: Vec<Value> = calls
            .iter()
            .map(|call| {
                let join = if call.path.contains('?') { '&' } else { '?' };
                let mut one = json!({"method": call.method, "url": format!("{}{}{join}key={key}", self.base, call.path)});
                if let Some(body) = &call.body {
                    one["type"] = json!("application/json");
                    one["body"] = json!(body.to_string());
                }
                one
            })
            .collect();
        let mut argument = json!({"host": self.origin.trim_start_matches("https://"), "uid": uid, "all": all});
        if calls.iter().any(|call| call.method != "GET") {
            argument["singleDispatch"] = json!(true);
        }
        let answer = ctx.in_page(self.origin, PATH, PAGE, argument)?;
        let given = answer["all"].as_array().filter(|given| given.len() == calls.len()).ok_or("Google's page did not say what came of each request")?;
        Ok(given.iter().map(|one| Reply { status: one["status"].as_u64().and_then(|status| u16::try_from(status).ok()).unwrap_or(0), text: one["text"].as_str().unwrap_or_default().to_string(), cut: false }).collect())
    }
}

/// Whether Google refused the key and not the person: the key is not valid, or not one for this service.
fn key_refused(reply: &Reply) -> bool {
    matches!(reply.status, 400 | 403) && ["API key not valid", "API_KEY_", "are blocked", "SERVICE_DISABLED", "has not been used in project"].iter().any(|sign| reply.text.contains(sign))
}

/// The web keys a page carries, each once.
fn keys(page: &str) -> Vec<String> {
    let mut keys: Vec<String> = Vec::new();
    for (at, _) in page.match_indices(KEY.0) {
        let key: String = page[at..].chars().take(KEY.1).take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).collect();
        if key.len() == KEY.1 && !keys.contains(&key) && keys.len() < KEYS {
            keys.push(key);
        }
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skillset::google_drive::SKILL;
    use crate::skillset::testing::FakeSite;

    fn service() -> Service {
        Service { origin: "https://drive.google.com", base: "https://clients6.google.com/drive", key: "AIzaOld", app: "https://drive.google.com/drive/u/{uid}/my-drive", found: Mutex::new(None) }
    }

    #[test]
    fn a_key_google_takes_no_more_is_looked_up_in_the_web_apps_page_and_kept() {
        let (blocked, good) = (format!("AIza{}", "b".repeat(35)), format!("AIza{}", "g".repeat(35)));
        let taken = good.clone();
        let mut site = FakeSite::new().get("https://drive.google.com/drive/u/1/my-drive", 200, &format!("{{\"a\":\"{blocked}\",\"b\":\"{good}\",\"c\":\"{good}\",\"d\":\"AIzaShort\"}}")).page("https://drive.google.com", move |call| {
            let url = call.argument["url"].as_str().unwrap();
            assert_eq!((call.argument["method"].as_str(), call.argument["singleDispatch"].as_bool(), call.argument["body"].as_str()), (Some("POST"), Some(true), Some("{}")));
            Ok(match url.ends_with(&format!("?a=1&key={taken}")) {
                true => json!({"status": 200, "text": "{\"done\":true}"}),
                false => json!({"status": 403, "text": "{\"error\":{\"message\":\"Requests to this API are blocked.\"}}"}),
            })
        });
        let service = service();
        let ask = Ask { uid: 1, method: "POST", path: "/files?a=1", body: Some(("application/json", "{}".into())), own_zone: None };
        let reply = service.ask(&mut Ctx::new(&mut site, &SKILL, true, false), &ask).unwrap();
        assert_eq!((reply.status, site.pages_run().len(), site.sent().len()), (200, 3, 1), "the old key, the blocked one, the good one");
        service.ask(&mut Ctx::new(&mut site, &SKILL, true, false), &ask).unwrap();
        assert_eq!((site.pages_run().len(), site.sent().len()), (4, 1), "the key that was taken is asked with first from then on");
    }

    #[test]
    fn several_requests_go_side_by_side_and_those_a_key_kept_out_go_again_with_the_one_that_is_taken() {
        let good = format!("AIza{}", "g".repeat(35));
        let taken = good.clone();
        let mut site = FakeSite::new().get("https://drive.google.com/drive/u/1/my-drive", 200, &format!("\"{good}\"")).page("https://drive.google.com", move |call| {
            let answer = |one: &Value| match one["url"].as_str().unwrap().ends_with(&format!("key={taken}")) {
                true => json!({"status": 200, "text": one["url"].as_str().unwrap().contains("/files/a").to_string()}),
                false => json!({"status": 403, "text": "API_KEY_INVALID"}),
            };
            Ok(match call.argument["all"].as_array() {
                Some(all) => json!({"all": all.iter().map(answer).collect::<Vec<_>>()}),
                None => answer(&call.argument),
            })
        });
        let service = service();
        let calls = [Call::get("/files/a"), Call { method: "POST", path: "/files/b/trash?x=1".into(), body: Some(json!({"a": 1})) }];
        let replies = service.ask_all(&mut Ctx::new(&mut site, &SKILL, true, false), 1, &calls).unwrap();
        assert_eq!(replies.iter().map(|reply| (reply.status, reply.text.as_str())).collect::<Vec<_>>(), [(200, "true"), (200, "false")]);
        let all = &site.pages_run()[0].argument;
        assert_eq!((all["all"][1]["method"].as_str(), all["all"][1]["body"].as_str(), all["singleDispatch"].as_bool()), (Some("POST"), Some("{\"a\":1}"), Some(true)));
        assert!(service.ask_all(&mut Ctx::new(&mut site, &SKILL, true, false), 1, &[]).unwrap().is_empty());
    }

    #[test]
    fn a_file_goes_to_the_page_beside_the_words_about_it_and_no_other_request_has_one() {
        let mut site = FakeSite::new().page("https://drive.google.com", |_| Ok(json!({"status": 200, "text": "{\"id\":\"f1\"}"})));
        let service = service();
        let mut ctx = Ctx::new(&mut site, &SKILL, true, false);
        let ask = Ask { uid: 0, method: "POST", path: "/files?uploadType=multipart", body: Some(("application/json", "{\"title\":\"A\"}".into())), own_zone: None };
        service.ask_with(&mut ctx, &ask, Some(&File { kind: "image/png", bytes: &[0, 159, 146, 150] })).unwrap();
        service.ask(&mut ctx, &ask).unwrap();
        let [with, without] = site.pages_run() else { panic!("two requests") };
        assert_eq!((&with.argument["file"], with.argument["body"].as_str()), (&json!({"type": "image/png", "data": "AJ+Slg=="}), Some("{\"title\":\"A\"}")));
        assert!(without.argument.get("file").is_none());
    }

    #[test]
    fn a_refusal_of_the_person_says_what_google_said_and_asks_for_no_other_key() {
        let service = service();
        let mut site = FakeSite::new().page("https://drive.google.com", |_| Ok(json!({"status": 404, "text": "{\"error\":{\"message\":\"Not Found\"}}"})));
        let mut ctx = Ctx::new(&mut site, &SKILL, true, false);
        let reply = service.ask(&mut ctx, &Ask { uid: 0, method: "GET", path: "/files/x", body: None, own_zone: None }).unwrap();
        assert_eq!(service.refusal(&mut ctx, 0, "Drive did not give the file", &reply), "Drive did not give the file (HTTP 404): Not Found");
        assert!(site.pages_run()[0].argument.get("singleDispatch").is_none(), "a read may be asked for again");
    }
}
