//! google-docs (`googleDocs`): a Google Doc with the person's own login and no tab: read through Docs' own export of it (as plain
//! text or as HTML), for the account the address names (`/u/N/`), made of Markdown, and changed in Docs' own editor on a page out of
//! sight (`google_docs/write.rs`).

mod looks;
mod write;

use serde_json::{Value, json};

use super::{App, Category, Ctx, Function, Group, Reply, SiteSkill};

pub(super) static SKILL: SiteSkill = SiteSkill {
    name: "google-docs",
    global: "googleDocs",
    sites: &["https://docs.google.com", "https://drive.google.com", "https://accounts.google.com"],
    pages: &["docs.google.com/document"],
    sign_in: "https://accounts.google.com/ServiceLogin?service=writely",
    changes: Some("make documents and change the text of yours"),
    functions: &[
        Function { name: "parseUrl", run: parse_url },
        Function { name: "getDocumentText", run: get_text },
        Function { name: "getDocumentHTML", run: get_html },
        Function { name: "create", run: write::create },
        Function { name: "edit", run: write::edit },
        Function { name: "editUrl", run: edit_url },
    ],
    prelude: "",
    app: Some(App {
        title: "Google Docs",
        summary: "Read, make and change your documents.",
        group: Group::Google,
        category: Category::Google,
        icon: "https://docs.google.com/document/",
        signed_in: super::google_accounts::COOKIES,
        account: Some(&super::google_accounts::ACCOUNT),
    }),
};

/// A document: its id, and the account it is read as when the address names one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Doc {
    pub(super) id: String,
    pub(super) uid: Option<u64>,
}

/// The id and the account of `/document/(u/N/)d/<id>/…` in a Docs address, or of `{docId, uid}`, or a bare id; or of a file as a search
/// of the drive gave it, which holds its address.
pub(super) fn doc_of(target: Option<&Value>, kind: &str) -> Result<Doc, String> {
    let valid = |id: &str| id.len() >= 20 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    match target {
        Some(Value::Object(fields)) => {
            let id = ["docId", "spreadsheetId", "presentationId", "fileId"].iter().find_map(|key| fields.get(*key)).and_then(Value::as_str);
            let uid = fields.get("uid").and_then(|uid| uid.as_u64().or_else(|| uid.as_str().and_then(|n| n.parse().ok())));
            if let (None, Some(url)) = (id, fields.get("url").filter(|url| url.is_string())) {
                let doc = doc_of(Some(url), kind)?;
                return Ok(Doc { uid: uid.or(doc.uid), ..doc });
            }
            let id = id.unwrap_or_default();
            if !valid(id) {
                return Err(format!("{id:?} is not a document's id"));
            }
            Ok(Doc { id: id.to_string(), uid })
        }
        Some(Value::String(text)) => {
            let text = text.trim();
            if valid(text) {
                return Ok(Doc { id: text.to_string(), uid: None });
            }
            let url = url::Url::parse(text).map_err(|_| format!("{text:?} is not a Google {kind} address or id"))?;
            let parts: Vec<&str> = url.path_segments().map(|s| s.collect()).unwrap_or_default();
            let at = parts.iter().position(|part| *part == "d").filter(|_| parts.first() == Some(&kind)).ok_or_else(|| format!("{text} is not a Google {kind} address (docs.google.com/{kind}/d/…)"))?;
            let id = parts.get(at + 1).copied().filter(|id| valid(id)).ok_or_else(|| format!("{text} names no {kind}"))?;
            let uid = parts.iter().position(|part| *part == "u").and_then(|u| parts.get(u + 1)).and_then(|n| n.parse().ok());
            Ok(Doc { id: id.to_string(), uid })
        }
        _ => Err(format!("pass the {kind}'s address, or {{docId, uid}}")),
    }
}

/// The address of `rest` (`export?format=txt`, `edit`) for a document of `kind`, as the account the target names.
pub(super) fn address(kind: &str, doc: &Doc, rest: &str) -> String {
    match doc.uid {
        Some(uid) => format!("https://docs.google.com/{kind}/u/{uid}/d/{}/{rest}", doc.id),
        None => format!("https://docs.google.com/{kind}/d/{}/{rest}", doc.id),
    }
}

/// Whether an answer is Google's page that asks for a sign-in or for access, in place of what was asked for.
pub(super) fn refused(text: &str) -> bool {
    let start: String = text.chars().take(4000).collect::<String>().to_ascii_lowercase();
    start.contains("accounts.google.com/servicelogin") || start.contains("<title>google docs: sign-in") || start.contains("you need access") || start.contains("af-error-container")
}

/// The waits before an export is asked for again, in milliseconds: Google gives a document only so many in a few seconds (HTTP 429).
const PATIENCE: [u64; 3] = [0, 2500, 6000];
const TOO_MANY: u16 = 429;

/// Docs' export of the document a script names.
fn export(ctx: &mut Ctx<'_>, target: Option<&Value>, format: &str) -> Result<String, String> {
    exported(ctx, &doc_of(target, "document")?, format, None, &PATIENCE)
}

/// Docs' export of a document, or of one of its tabs, refused in words the run can act on. It is asked for once for each of `waits`,
/// while Google says that it was asked too often.
fn exported(ctx: &mut Ctx<'_>, doc: &Doc, format: &str, tab: Option<&str>, waits: &[u64]) -> Result<String, String> {
    let tab = tab.map(|tab| format!("&tab={}", super::text::encode(tab))).unwrap_or_default();
    let address = address("document", doc, &format!("export?format={format}{tab}"));
    let mut reply = Reply { status: TOO_MANY, ..Reply::default() };
    for wait in waits {
        std::thread::sleep(std::time::Duration::from_millis(if cfg!(test) { 0 } else { *wait }));
        reply = ctx.get(&address)?;
        if reply.status != TOO_MANY {
            break;
        }
    }
    if reply.status == TOO_MANY {
        return Err(format!("{BUSY} (HTTP {TOO_MANY}): wait some seconds and read it again, once"));
    }
    let account = doc.uid.map_or_else(|| "the default account".to_string(), |uid| format!("uid {uid}"));
    if matches!(reply.status, 401 | 403 | 404) || (reply.ok() && refused(&reply.text)) || (format != "html" && reply.text.trim_start().starts_with("<!DOCTYPE")) {
        if let Some(signed_out) = super::google_accounts::signed_out(ctx, doc.uid) {
            return Err(ctx.signed_out(&format!("Google Docs did not give document {}: {signed_out}", doc.id)));
        }
        return Err(format!(
            "Google Docs did not give document {} to {account} (HTTP {}): it may be another account's (pass {{docId, uid}} with another uid from googleAccounts.list), or not shared with them.",
            doc.id, reply.status
        ));
    }
    Ok(reply.expect_ok("Google Docs' export")?.text.trim_start_matches('\u{feff}').to_string())
}

/// How the refusal of an export that was asked for too often begins.
const BUSY: &str = "Google gave no export of the document, since it was asked for too many in a short time";

/// `googleDocs.parseUrl(url)`: `{docId, uid}`.
fn parse_url(_ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let doc = doc_of(args.first(), "document")?;
    Ok(json!({"docId": doc.id, "uid": doc.uid}))
}

/// `googleDocs.getDocumentText(target)`: the whole document as plain text.
fn get_text(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    export(ctx, args.first(), "txt").map(Value::String)
}

/// `googleDocs.getDocumentHTML(target)`: the whole document as the HTML Docs exports.
fn get_html(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    export(ctx, args.first(), "html").map(Value::String)
}

/// `googleDocs.editUrl(target)`: the address of the editor, to open in a tab.
fn edit_url(_ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let doc = doc_of(args.first(), "document")?;
    Ok(json!({"url": address("document", &doc, "edit")}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skillset::testing::{FakeSite, call};

    const ID: &str = "1AbCdEfGhIjKlMnOpQrStUvWxYz0123456789";

    #[test]
    fn a_document_is_named_by_its_address_with_its_account_or_by_its_id() {
        let mut site = FakeSite::new();
        let parsed = call(&SKILL, "parseUrl", &[json!(format!("https://docs.google.com/document/u/1/d/{ID}/edit#heading=h.x"))], &mut site).unwrap();
        assert_eq!(parsed, json!({"docId": ID, "uid": 1}));
        assert_eq!(doc_of(Some(&json!(ID)), "document").unwrap(), Doc { id: ID.into(), uid: None });
        assert_eq!(doc_of(Some(&json!({"docId": ID, "uid": "2"})), "document").unwrap().uid, Some(2));
        assert!(doc_of(Some(&json!(format!("https://docs.google.com/spreadsheets/d/{ID}/edit"))), "document").is_err());
        assert_eq!(call(&SKILL, "editUrl", &[json!({"docId": ID, "uid": 3})], &mut site).unwrap()["url"], format!("https://docs.google.com/document/u/3/d/{ID}/edit"));
    }

    #[test]
    fn the_text_and_the_html_are_docs_own_export_for_the_account() {
        let mut site = FakeSite::new()
            .get(&format!("https://docs.google.com/document/u/1/d/{ID}/export?format=txt"), 200, "\u{feff}Title\n\nBody text.")
            .get(&format!("https://docs.google.com/document/d/{ID}/export?format=html"), 200, "<html><body><p>Body</p></body></html>");
        assert_eq!(call(&SKILL, "getDocumentText", &[json!(format!("https://docs.google.com/document/u/1/d/{ID}/edit"))], &mut site).unwrap(), json!("Title\n\nBody text."));
        assert_eq!(call(&SKILL, "getDocumentHTML", &[json!(ID)], &mut site).unwrap(), json!("<html><body><p>Body</p></body></html>"));
        assert!(site.sent().iter().all(|call| call.method == "GET" && call.headers.is_empty()));
    }

    #[test]
    fn a_document_the_account_cannot_open_says_to_try_another_account() {
        let mut site = FakeSite::new().get("https://docs.google.com/document/d/", 200, "<!DOCTYPE html><html><head><title>Google Docs: Sign-in</title>");
        let error = call(&SKILL, "getDocumentText", &[json!(ID)], &mut site).unwrap_err();
        assert!(error.contains("another uid") && error.contains("the default account"), "{error}");
        let mut site = FakeSite::new().get("https://docs.google.com/document/u/2/", 404, "Not found");
        assert!(call(&SKILL, "getDocumentHTML", &[json!({"docId": ID, "uid": 2})], &mut site).unwrap_err().contains("uid 2 (HTTP 404)"));
    }

    #[test]
    fn a_read_that_google_puts_off_is_asked_for_again() {
        let mut asked = 0;
        let mut site = FakeSite::new().with(move |request| {
            asked += 1;
            request.url.contains("/export").then(|| crate::repl::FetchReply { status: if asked < 3 { 429 } else { 200 }, text: "Body".into(), cut: false })
        });
        assert_eq!(call(&SKILL, "getDocumentText", &[json!(ID)], &mut site).unwrap(), json!("Body"));
        assert_eq!(site.sent().len(), 3);
        let mut site = FakeSite::new().get("https://docs.google.com/document/d/", 429, "<!DOCTYPE html>");
        let error = call(&SKILL, "getDocumentText", &[json!(ID)], &mut site).unwrap_err();
        assert!(error.contains("too many in a short time") && !error.contains("another uid"), "{error}");
    }

    const SIGN_IN_PAGE: &str = "<!DOCTYPE html><html><head><title>Google Docs: Sign-in</title>";
    const LIST: &str = "https://accounts.google.com/ListAccounts";

    /// Google's refusal is read against its list of accounts: no account signed in is the person's sign-in to make, which the
    /// run asks for; with a login it is another account's document, or one not shared.
    #[test]
    fn a_refusal_with_no_google_login_asks_for_the_sign_in_and_one_with_a_login_says_to_try_another_account() {
        let heard = |error: &str| crate::skillset::sign_in::heard(error).map(|skill| skill.name);
        let mut site = FakeSite::new().get("https://docs.google.com/document/d/", 200, SIGN_IN_PAGE).on("POST", LIST, 200, "");
        let error = call(&SKILL, "getDocumentText", &[json!(ID)], &mut site).unwrap_err();
        assert_eq!(heard(&error), Some("google-docs"), "{error}");
        assert!(error.contains("Google lists no account signed in"), "{error}");
        let one = r#"["gaia.l.a.r",[["gaia.l.a",1,"Ana","ana@example.com","",1,1,0,null,1,"111",null,null,null,0,1]]]"#;
        let mut site = FakeSite::new().get("https://docs.google.com/document/d/", 200, SIGN_IN_PAGE).on("POST", LIST, 200, one);
        let error = call(&SKILL, "getDocumentText", &[json!(ID)], &mut site).unwrap_err();
        assert!(heard(&error).is_none() && error.contains("another uid"), "{error}");
        let tired = r#"["gaia.l.a.r",[["gaia.l.a",1,"Ana","ana@example.com","",1,1,0,null,1,"111",null,null,null,0,1],["gaia.l.a",1,"Work","ana@work.example","",1,1,0,null,0,"222",null,null,null,0,1]]]"#;
        let mut site = FakeSite::new().get("https://docs.google.com/document/u/1/", 403, "").on("POST", LIST, 200, tired);
        let error = call(&SKILL, "getDocumentText", &[json!({"docId": ID, "uid": 1})], &mut site).unwrap_err();
        assert!(heard(&error).is_some() && error.contains("uid 1 signed in again"), "{error}");
        let mut site = FakeSite::new().get("https://docs.google.com/document/d/", 403, "").on("POST", LIST, 400, "Error 400");
        let error = call(&SKILL, "getDocumentText", &[json!(ID)], &mut site).unwrap_err();
        assert!(heard(&error).is_none() && error.contains("another uid"), "a list Google would not give leaves the refusal as it was: {error}");
    }
}
