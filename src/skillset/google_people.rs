//! google-people (`googlePeople`): who an email address belongs to (a name, a photo), from Google's people lookup with the
//! person's own Google session, as Google's web apps ask it: from a Google page kept out of sight, with the authorization they
//! make from the session's cookies (`people_page.js`). The cookie never leaves the page.

use serde_json::{Value, json};

use super::ctx::parse_json;
use super::text::{number_arg, text_arg};
use super::{App, Category, Ctx, Function, Group, SiteSkill};

pub(super) static SKILL: SiteSkill = SiteSkill {
    name: "google-people",
    global: "googlePeople",
    sites: &["https://photos.google.com", "https://people-pa.clients6.google.com"],
    pages: &["contacts.google.com"],
    sign_in: "https://accounts.google.com/",
    changes: None,
    functions: &[Function { name: "lookup", run: lookup }, Function { name: "lookupAll", run: lookup_all }],
    prelude: "",
    app: Some(App {
        title: "Google Contacts",
        summary: "Look up the people you know.",
        group: Group::Google,
        category: Category::Google,
        icon: "https://contacts.google.com/",
        signed_in: super::google_accounts::COOKIES,
        account: Some(&super::google_accounts::ACCOUNT),
    }),
};

const ORIGIN: &str = "https://photos.google.com";
const PATH: &str = "/robots.txt";
const PAGE: &str = include_str!("people_page.js");
/// The key Google's Photos web app sends its people lookups with, which its page carries for every visitor.
const WEB_KEY: &str = "AIzaSyAa2odBewW-sPJu3jMORr0aNedh3YlkiQc";
/// The most addresses looked up at once.
const MAX_EMAILS: usize = 50;

fn uid(args: &[Value]) -> Result<u64, String> {
    match args.first() {
        Some(Value::String(text)) => text.trim().parse().map_err(|_| "uid must be the account's number (googleAccounts.list)".to_string()),
        other => number_arg(other, "uid", 0),
    }
}

/// Who the lookups found: an address's person, from `{people: {id: person}, matches: [{lookupId, personId: [id]}]}`.
pub(super) fn person(email: &str, answer: &Value) -> Option<Value> {
    let people = answer.get("people").and_then(Value::as_object)?;
    let matched = answer.get("matches").and_then(Value::as_array).into_iter().flatten().find(|found| found.get("lookupId").and_then(Value::as_str).is_some_and(|id| id.eq_ignore_ascii_case(email)));
    let id = matched.and_then(|found| found.pointer("/personId/0")).and_then(Value::as_str);
    let found = id.and_then(|id| people.get(id)).or_else(|| people.values().next())?;
    let name = found.pointer("/name/0");
    let text = |value: Option<&Value>, key: &str| value.and_then(|value| value.get(key)).and_then(Value::as_str).map(str::to_string);
    let mut entry = json!({"email": email});
    for (key, value) in [
        ("fullName", text(name, "displayName")),
        ("firstName", text(name, "givenName")),
        ("lastName", text(name, "familyName")),
        ("imageUrl", text(found.pointer("/photo/0"), "url")),
    ] {
        if let Some(value) = value.filter(|value| !value.is_empty()) {
            entry[key] = json!(value);
        }
    }
    Some(entry)
}

fn look_up(ctx: &mut Ctx<'_>, uid: u64, emails: Vec<String>) -> Result<Vec<Option<Value>>, String> {
    let answer = ctx.in_page(ORIGIN, PATH, PAGE, json!({"uid": uid, "emails": emails, "key": WEB_KEY}))?;
    let mut found = Vec::new();
    for result in answer.get("results").and_then(Value::as_array).into_iter().flatten() {
        let email = result.get("email").and_then(Value::as_str).unwrap_or_default();
        let status = result.get("status").and_then(Value::as_u64).unwrap_or(0);
        let text = result.get("text").and_then(Value::as_str).unwrap_or_default();
        match status {
            200 => found.push(person(email, &parse_json(text).unwrap_or(Value::Null))),
            404 => found.push(None),
            401 | 403 => return Err(format!("Google refused the lookup for uid {uid} (HTTP {status}): sign the account in again, or try another uid")),
            _ => return Err(format!("Google's people lookup answered HTTP {status}{}", super::ctx::brief(text))),
        }
    }
    Ok(found)
}

/// `googlePeople.lookup(uid, email)`: `{email, fullName?, firstName?, lastName?, imageUrl?}`, or nothing when no one has it.
fn lookup(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let uid = uid(args)?;
    let email = text_arg(args.get(1), "the email address")?.to_string();
    Ok(look_up(ctx, uid, vec![email])?.into_iter().next().flatten().unwrap_or(Value::Null))
}

/// `googlePeople.lookupAll(uid, emails)`: the people found, the addresses no one has left out.
fn lookup_all(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let uid = uid(args)?;
    let emails: Vec<String> = args.get(1).and_then(Value::as_array).ok_or("pass the email addresses as a list")?.iter().filter_map(Value::as_str).map(str::to_string).collect();
    if emails.len() > MAX_EMAILS {
        return Err(format!("look up at most {MAX_EMAILS} addresses at once"));
    }
    Ok(Value::Array(look_up(ctx, uid, emails)?.into_iter().flatten().collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skillset::testing::{FakeSite, call};

    fn answer(email: &str) -> String {
        json!({"people": {"p1": {"personId": "p1", "name": [{"displayName": "Ana Kim", "givenName": "Ana", "familyName": "Kim"}], "photo": [{"url": "https://lh3.googleusercontent.com/a/ana"}]}}, "matches": [{"lookupId": email, "personId": ["p1"]}]}).to_string()
    }

    #[test]
    fn an_address_is_looked_up_in_googles_page_as_the_account_with_its_web_key() {
        let mut site = FakeSite::new().page(ORIGIN, |call| {
            assert_eq!((call.path.as_str(), call.argument["uid"].as_u64(), call.argument["key"].as_str()), (PATH, Some(1), Some(WEB_KEY)));
            assert!(call.function.contains("SAPISIDHASH"), "the page script is the skill's own");
            let results: Vec<Value> = call.argument["emails"].as_array().unwrap().iter().map(|email| {
                let email = email.as_str().unwrap();
                if email.starts_with("nobody") { json!({"email": email, "status": 200, "text": "{}"}) } else { json!({"email": email, "status": 200, "text": answer(email)}) }
            }).collect();
            Ok(json!({"results": results}))
        });
        let found = call(&SKILL, "lookup", &[json!(1), json!("ana@example.com")], &mut site).unwrap();
        assert_eq!(found, json!({"email": "ana@example.com", "fullName": "Ana Kim", "firstName": "Ana", "lastName": "Kim", "imageUrl": "https://lh3.googleusercontent.com/a/ana"}));
        assert_eq!(call(&SKILL, "lookup", &[json!(1), json!("nobody@example.com")], &mut site).unwrap(), Value::Null);
        let all = call(&SKILL, "lookupAll", &[json!(1), json!(["ana@example.com", "nobody@example.com"])], &mut site).unwrap();
        assert_eq!(all.as_array().unwrap().len(), 1, "a missing match is left out");
        assert!(site.sent().is_empty(), "nothing goes out with no page");
    }

    #[test]
    fn a_refusal_is_no_answer_that_no_one_has_the_address() {
        let mut site = FakeSite::new().page(ORIGIN, |_| Ok(json!({"results": [{"email": "a@b.c", "status": 401, "text": "{}"}]})));
        assert!(call(&SKILL, "lookup", &[json!(0), json!("a@b.c")], &mut site).unwrap_err().contains("refused the lookup for uid 0"));
        let mut site = FakeSite::new().page(ORIGIN, |_| Ok(json!({"failed": "Google is not signed in in Sid"})));
        assert!(call(&SKILL, "lookup", &[json!(0), json!("a@b.c")], &mut site).unwrap_err().contains("not signed in"));
    }
}
