//! google-accounts: the Google accounts signed in to the profile, as Google lists them for the browser's own account menu
//! (`ListAccounts`), with no page and the profile's cookies. The request is the one Chromium sends for it: a POST with
//! Google's own origin, the answer in binary (`GaiaAuthFetcher::StartListAccounts`, `ParseBinaryListAccountsData`). Each
//! account's place in the list is the `/u/N/` of its addresses (`mail.google.com/mail/u/1/`), which every Google skill
//! takes as `uid`.

use serde_json::{Value, json};

use super::wire::{self, Field};
use super::{Account, Ctx, Function, SiteSkill};

pub(super) static SKILL: SiteSkill = SiteSkill {
    name: "google-accounts",
    global: "googleAccounts",
    sites: &["https://accounts.google.com"],
    pages: &[],
    sign_in: "https://accounts.google.com/",
    changes: None,
    functions: &[Function { name: "list", run: list }],
    prelude: r#"googleAccounts.print = async () => {
  let accounts;
  try {
    accounts = await googleAccounts.list();
  } catch (error) {
    const said = String((error && error.message) || error);
    console.log(`Google's list of accounts could not be read: ${said}${said.includes("uid 0") ? "" : " The Google skills still take uid 0, the account Google opens first."}`);
    return;
  }
  console.log(accounts.length
    ? accounts.map((a) => `uid ${a.accountId}: ${a.name} <${a.email}>${a.needsSignIn ? " (signed in before; Google asks to sign in again)" : ""}`).join("\n")
    : "No Google account is signed in to this profile: the person signs in to Google in Sid first.");
};"#,
    app: None,
};

/// The cookies Google keeps on all its addresses while an account is signed in: any one shows Sid holds a login, for
/// every Google app (`app.rs`).
pub(super) const COOKIES: &[(&str, &str)] =
    &[("https://accounts.google.com/", "SAPISID"), ("https://accounts.google.com/", "__Secure-1PSID"), ("https://accounts.google.com/", "SID")];

/// The call that names the Google accounts signed in, shared by every Google app (`app.rs`).
pub(super) static ACCOUNT: Account = Account { skill: &SKILL, run: names };

/// The addresses of the accounts signed in, the default first; an account Google wants signed in again is left out.
fn names(ctx: &mut Ctx<'_>) -> Result<Vec<String>, String> {
    let reply = ctx.request("POST", LIST, HEADERS, " ".into())?.expect_ok("Google's list of accounts")?;
    Ok(entries(listed(&reply.text)?)
        .into_iter()
        .filter(|account| account.get("needsSignIn") != Some(&json!(true)))
        .filter_map(|account| account["email"].as_str().map(str::to_owned))
        .collect())
}

/// The list as Chromium asks for it (`gaia_urls.cc`: `kListAccountsSuffix` with its source): the answer in binary.
const LIST: &str = "https://accounts.google.com/ListAccounts?gpsia=1&source=ChromiumBrowser&json=standard&laf=b64bin";

/// What Chromium sends with it (`GaiaAuthFetcher::StartListAccounts`): a form's body of one space, which makes it a POST,
/// and Google's own origin.
const HEADERS: &[(&str, &str)] = &[("Content-Type", "application/x-www-form-urlencoded"), ("Origin", "https://www.google.com")];

/// `googleAccounts.list()`: `[{accountId, name, email, profileImageUrl}]`, the default account first.
pub(super) fn list(ctx: &mut Ctx<'_>, _args: &[Value]) -> Result<Value, String> {
    let reply = ctx
        .request("POST", LIST, HEADERS, " ".into())?
        .expect_ok("Google's list of accounts")
        .map_err(|error| format!("{error} The Google skills still take uid 0, the account Google opens first."))?;
    Ok(Value::Array(entries(listed(&reply.text)?)))
}

/// Whether Google shows Sid signed out for the account `uid` (the default one when none), when one of Google's apps refused
/// what was asked of it as that account: none of the profile's accounts is signed in, or that one wants its sign-in again.
/// What showed it, for the words the run hears (`sign_in.rs`). None when Google lists the account signed in, or the list
/// could not be read: then the refusal is another account's document, or one not shared, and stands as it was.
pub(super) fn signed_out(ctx: &mut Ctx<'_>, uid: Option<u64>) -> Option<String> {
    let reply = ctx.request("POST", LIST, HEADERS, " ".into()).ok()?;
    if !reply.ok() {
        return None;
    }
    let accounts = entries(listed(&reply.text).ok()?);
    let uid = uid.unwrap_or(0);
    match accounts.get(usize::try_from(uid).ok()?) {
        None if accounts.is_empty() => Some("Google lists no account signed in to Sid".to_string()),
        Some(account) if account.get("needsSignIn") == Some(&json!(true)) => Some(format!("Google wants account uid {uid} signed in again")),
        _ => None,
    }
}

/// One account as Google lists it.
#[derive(Default)]
struct Listed {
    name: String,
    email: String,
    photo: String,
    id: String,
    valid: bool,
    signed_out: bool,
}

/// The accounts of the answer, in its order (the first is the default): in binary, as asked for, or the JSON of the form
/// Google gave before.
fn listed(text: &str) -> Result<Vec<Listed>, String> {
    if text.trim_start().starts_with('[') { from_json(text) } else { from_binary(text) }
}

/// The signed-in accounts, each with its place among them. One with no address or id is left out, as Chromium leaves it
/// out (`ParseBinaryListAccountsData`); so is one signed out, which no `/u/N/` opens.
fn entries(listed: Vec<Listed>) -> Vec<Value> {
    let mut accounts = Vec::new();
    for account in listed.into_iter().filter(|account| !account.email.is_empty() && !account.id.is_empty() && !account.signed_out) {
        let mut entry = json!({
            "accountId": accounts.len(),
            "name": account.name,
            "email": account.email,
            "profileImageUrl": account.photo,
        });
        if !account.valid {
            entry["needsSignIn"] = json!(true);
        }
        accounts.push(entry);
    }
    accounts
}

/// `ListAccountsResponse` in base64 (`list_accounts_response.proto`): the accounts in field 1, each with its name (2),
/// address (3), photo (4), whether its session holds (9, so when it is not there), its id (10) and whether it was signed
/// out (14).
fn from_binary(text: &str) -> Result<Vec<Listed>, String> {
    let bytes = wire::base64(text)?;
    let mut listed = Vec::new();
    for (number, field) in wire::fields(&bytes)? {
        let (1, Field::Bytes(account)) = (number, field) else { continue };
        let mut entry = Listed { valid: true, ..Listed::default() };
        for (number, field) in wire::fields(account)? {
            let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
            match (number, field) {
                (2, Field::Bytes(bytes)) => entry.name = text(bytes),
                (3, Field::Bytes(bytes)) => entry.email = text(bytes),
                (4, Field::Bytes(bytes)) => entry.photo = text(bytes),
                (9, Field::Number(flag)) => entry.valid = flag != 0,
                (10, Field::Bytes(bytes)) => entry.id = text(bytes),
                (14, Field::Number(flag)) => entry.signed_out = flag != 0,
                _ => {}
            }
        }
        listed.push(entry);
    }
    Ok(listed)
}

/// The answer in the JSON Google gave before, `["gaia.l.a.r", [["gaia.l.a", 1, name, email, photo, …, valid (9), id (10),
/// …, signed out (14)], …]]` (the indexes Chromium read it by).
fn from_json(text: &str) -> Result<Vec<Listed>, String> {
    let answer = super::ctx::parse_json(text)?;
    let listed = answer.get(1).and_then(Value::as_array).ok_or("Google's list of accounts is not in the shape it has")?;
    Ok(listed
        .iter()
        .filter_map(Value::as_array)
        .map(|account| {
            let field = |at: usize| account.get(at).and_then(Value::as_str).unwrap_or_default().to_string();
            let flag = |at: usize, unset: i64| account.get(at).and_then(Value::as_i64).unwrap_or(unset);
            Listed { name: field(2), email: field(3), photo: field(4), id: field(10), valid: flag(9, 1) != 0, signed_out: flag(14, 0) != 0 }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skillset::testing::{FakeSite, call};
    use crate::skillset::wire::write;
    use base64::Engine;

    /// An account as Google writes it in binary.
    fn account(name: &str, email: &str, id: &str, valid: Option<bool>, signed_out: bool) -> Vec<u8> {
        let mut account = Vec::new();
        write::bytes(2, name.as_bytes(), &mut account);
        write::bytes(3, email.as_bytes(), &mut account);
        write::bytes(4, format!("https://lh3.example/{id}.jpg").as_bytes(), &mut account);
        write::number(5, 7, &mut account);
        if let Some(valid) = valid {
            write::number(9, u64::from(valid), &mut account);
        }
        write::bytes(10, id.as_bytes(), &mut account);
        if signed_out {
            write::number(14, 1, &mut account);
        }
        account
    }

    fn binary(accounts: &[Vec<u8>]) -> String {
        let mut answer = Vec::new();
        for account in accounts {
            write::bytes(1, account, &mut answer);
        }
        base64::engine::general_purpose::STANDARD.encode(answer)
    }

    const JSON: &str = r#"["gaia.l.a.r",[["gaia.l.a",1,"Ana Kim","ana@example.com","https://lh3.example/111.jpg",1,1,0,null,1,"111",null,null,null,0,1],["gaia.l.a",1,"Ana at Work","ana@work.example","https://lh3.example/222.jpg",1,1,1,null,0,"222",null,null,null,0,1],["gaia.l.a",1,"Old","old@example.com","",1,1,0,null,1,"333",null,null,null,1,1]]]"#;

    fn expected() -> Value {
        json!([
            {"accountId": 0, "name": "Ana Kim", "email": "ana@example.com", "profileImageUrl": "https://lh3.example/111.jpg"},
            {"accountId": 1, "name": "Ana at Work", "email": "ana@work.example", "profileImageUrl": "https://lh3.example/222.jpg", "needsSignIn": true},
        ])
    }

    #[test]
    fn the_accounts_are_asked_for_as_chromium_asks_and_read_from_the_binary_answer() {
        let answer = binary(&[
            account("Ana Kim", "ana@example.com", "111", None, false),
            account("Ana at Work", "ana@work.example", "222", Some(false), false),
            account("Old", "old@example.com", "333", Some(true), true),
            account("No id", "noid@example.com", "", Some(true), false),
        ]);
        let mut site = FakeSite::new().on("POST", "https://accounts.google.com/ListAccounts", 200, &answer);
        assert_eq!(call(&SKILL, "list", &[], &mut site).unwrap(), expected());
        let sent = &site.sent()[0];
        assert_eq!((sent.method.as_str(), sent.body.as_str()), ("POST", " "));
        assert!(sent.url.ends_with("json=standard&laf=b64bin"), "{}", sent.url);
        assert!(sent.headers.iter().any(|(name, value)| name == "Origin" && value == "https://www.google.com"));
    }

    #[test]
    fn the_json_google_gave_before_is_still_read() {
        let mut site = FakeSite::new().on("POST", "https://accounts.google.com/ListAccounts", 200, JSON);
        assert_eq!(call(&SKILL, "list", &[], &mut site).unwrap(), expected());
    }

    #[test]
    fn no_account_is_an_empty_list_and_a_refusal_says_its_status_and_that_uid_0_still_works() {
        let mut site = FakeSite::new().on("POST", "https://accounts.google.com/ListAccounts", 200, "");
        assert_eq!(call(&SKILL, "list", &[], &mut site).unwrap(), json!([]));
        let mut site = FakeSite::new().on("POST", "https://accounts.google.com/ListAccounts", 400, "Error 400 (Bad Request)!!1");
        let error = call(&SKILL, "list", &[], &mut site).unwrap_err();
        assert!(error.contains("HTTP 400") && error.contains("uid 0"), "{error}");
    }
}
