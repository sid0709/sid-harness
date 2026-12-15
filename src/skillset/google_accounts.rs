//! google-accounts: the Google accounts signed in to the profile, as Google lists them for the browser's own account menu
//! (`ListAccounts`), with no page and the profile's cookies. Each account's place in the list is the `/u/N/` of its
//! addresses (`mail.google.com/mail/u/1/`), which every Google skill takes as `uid`.

use serde_json::{Value, json};

use super::{Ctx, Function, SiteSkill};

pub(super) static SKILL: SiteSkill = SiteSkill {
    name: "google-accounts",
    global: "googleAccounts",
    sites: &["https://accounts.google.com"],
    pages: &[],
    changes: None,
    functions: &[Function { name: "list", run: list }],
    prelude: r#"googleAccounts.print = async () => {
  const accounts = await googleAccounts.list();
  console.log(accounts.length
    ? accounts.map((a) => `uid ${a.accountId}: ${a.name} <${a.email}>${a.needsSignIn ? " (signed in before; Google asks to sign in again)" : ""}`).join("\n")
    : "No Google account is signed in to this profile: the person signs in to Google in Sid first.");
};"#,
};

/// The list as Google gives it to the browser.
const LIST: &str = "https://accounts.google.com/ListAccounts?gpsia=1&source=ChromiumBrowser&json=standard";

/// `googleAccounts.list()`: `[{accountId, name, email, profileImageUrl}]`, the default account first.
fn list(ctx: &mut Ctx<'_>, _args: &[Value]) -> Result<Value, String> {
    let reply = ctx.get(LIST)?.expect_ok("Google's list of accounts")?;
    Ok(Value::Array(parse(&reply.text)?))
}

/// The signed-in accounts of `ListAccounts`' answer, `["gaia.l.a.r", [["gaia.l.a", 1, name, email, photo, …, valid (9),
/// gaia id (10), …, signed out (14)], …]]` (the indexes Chromium reads it by), each with its place among the signed-in ones.
pub(super) fn parse(text: &str) -> Result<Vec<Value>, String> {
    let answer = super::ctx::parse_json(text)?;
    let listed = answer.get(1).and_then(Value::as_array).ok_or("Google's list of accounts is not in the shape it has")?;
    let mut accounts = Vec::new();
    for account in listed.iter().filter_map(Value::as_array) {
        let field = |at: usize| account.get(at).and_then(Value::as_str).unwrap_or_default().to_string();
        let flag = |at: usize, unset: i64| account.get(at).and_then(Value::as_i64).unwrap_or(unset);
        let email = field(3);
        if email.is_empty() || flag(14, 0) != 0 {
            continue;
        }
        let mut entry = json!({
            "accountId": accounts.len(),
            "name": field(2),
            "email": email,
            "profileImageUrl": field(4),
        });
        if flag(9, 1) == 0 {
            entry["needsSignIn"] = json!(true);
        }
        accounts.push(entry);
    }
    Ok(accounts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skillset::testing::{FakeSite, call};

    const ANSWER: &str = r#"["gaia.l.a.r",[["gaia.l.a",1,"Ana Kim","ana@example.com","https://lh3.example/ana.jpg",1,1,0,null,1,"111",null,null,null,0,1],["gaia.l.a",1,"Ana at Work","ana@work.example","https://lh3.example/work.jpg",1,1,1,null,0,"222",null,null,null,0,1],["gaia.l.a",1,"Old","old@example.com","",1,1,0,null,1,"333",null,null,null,1,1]]]"#;

    #[test]
    fn the_accounts_are_listed_with_their_place_and_a_signed_out_one_is_left_out() {
        let mut site = FakeSite::new().get("https://accounts.google.com/ListAccounts", 200, ANSWER);
        let listed = call(&SKILL, "list", &[], &mut site).unwrap();
        assert_eq!(
            listed,
            json!([
                {"accountId": 0, "name": "Ana Kim", "email": "ana@example.com", "profileImageUrl": "https://lh3.example/ana.jpg"},
                {"accountId": 1, "name": "Ana at Work", "email": "ana@work.example", "profileImageUrl": "https://lh3.example/work.jpg", "needsSignIn": true},
            ])
        );
        assert_eq!(site.sent().len(), 1);
        assert!(site.sent()[0].url.starts_with("https://accounts.google.com/ListAccounts?") && site.sent()[0].method == "GET");
    }

    #[test]
    fn no_account_is_an_empty_list_and_a_refusal_says_its_status() {
        let mut site = FakeSite::new().get("https://accounts.google.com/ListAccounts", 200, r#"["gaia.l.a.r",[]]"#);
        assert_eq!(call(&SKILL, "list", &[], &mut site).unwrap(), json!([]));
        let mut site = FakeSite::new().get("https://accounts.google.com/ListAccounts", 500, "oops");
        assert!(call(&SKILL, "list", &[], &mut site).unwrap_err().contains("HTTP 500"));
    }
}
