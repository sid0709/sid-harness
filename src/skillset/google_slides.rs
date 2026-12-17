//! google-slides (`googleSlides`): a Google Slides presentation read with the person's own login and no tab, through
//! Slides' own export of it as plain text, for the account the address names (`/u/N/`). The export gives each text box's
//! own line breaks as vertical tabs; they are given as new lines. Editing is the tab's: the skill gives the editor's
//! address, and its text says how to work it.

use serde_json::{Value, json};

use super::google_docs::{address, doc_of, refused};
use super::{App, Category, Ctx, Function, Group, SiteSkill};

pub(super) static SKILL: SiteSkill = SiteSkill {
    name: "google-slides",
    global: "googleSlides",
    sites: &["https://docs.google.com", "https://accounts.google.com"],
    pages: &["docs.google.com/presentation"],
    sign_in: "https://accounts.google.com/ServiceLogin?service=wise&continue=https://docs.google.com/presentation/",
    changes: None,
    functions: &[
        Function { name: "parseUrl", run: parse_url },
        Function { name: "getPresentationText", run: get_text },
        Function { name: "editUrl", run: edit_url },
    ],
    prelude: "",
    app: Some(App {
        title: "Google Slides",
        summary: "Read your presentations.",
        group: Group::Google,
        category: Category::Google,
        icon: "https://docs.google.com/presentation/",
        signed_in: super::google_accounts::COOKIES,
        account: Some(&super::google_accounts::ACCOUNT),
    }),
};

/// What Slides' addresses call a presentation (`docs.google.com/presentation/d/<id>`).
const KIND: &str = "presentation";

/// `googleSlides.parseUrl(url)`: `{presentationId, uid}`.
fn parse_url(_ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let doc = doc_of(args.first(), KIND)?;
    Ok(json!({"presentationId": doc.id, "uid": doc.uid}))
}

/// `googleSlides.getPresentationText(target)`: the text of every slide, as Slides exports it.
fn get_text(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let doc = doc_of(args.first(), KIND)?;
    let reply = ctx.get(&address(KIND, &doc, "export/txt"))?;
    if matches!(reply.status, 401 | 403 | 404) || (reply.ok() && (refused(&reply.text) || reply.text.trim_start().starts_with("<!DOCTYPE"))) {
        if let Some(signed_out) = super::google_accounts::signed_out(ctx, doc.uid) {
            return Err(ctx.signed_out(&format!("Google Slides did not give presentation {}: {signed_out}", doc.id)));
        }
        let account = doc.uid.map_or_else(|| "the default account".to_string(), |uid| format!("uid {uid}"));
        return Err(format!(
            "Google Slides did not give presentation {} to {account} (HTTP {}): it may be another account's (pass {{presentationId, uid}} with another uid from googleAccounts.list), or not shared with them.",
            doc.id, reply.status
        ));
    }
    let text = reply.expect_ok("Google Slides' export")?.text;
    Ok(Value::String(text.trim_start_matches('\u{feff}').replace('\u{000b}', "\n")))
}

/// `googleSlides.editUrl(target)`: the address of the editor, to open in a tab.
fn edit_url(_ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let doc = doc_of(args.first(), KIND)?;
    Ok(json!({"url": address(KIND, &doc, "edit")}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skillset::testing::{FakeSite, call};

    const ID: &str = "1AbCdEfGhIjKlMnOpQrStUvWxYz0123456789";

    #[test]
    fn a_presentation_is_named_by_its_address_with_its_account_or_by_its_id() {
        let mut site = FakeSite::new();
        let parsed = call(&SKILL, "parseUrl", &[json!(format!("https://docs.google.com/presentation/u/1/d/{ID}/edit#slide=id.p"))], &mut site).unwrap();
        assert_eq!(parsed, json!({"presentationId": ID, "uid": 1}));
        assert_eq!(call(&SKILL, "editUrl", &[json!({"presentationId": ID, "uid": 2})], &mut site).unwrap()["url"], format!("https://docs.google.com/presentation/u/2/d/{ID}/edit"));
        assert!(call(&SKILL, "parseUrl", &[json!(format!("https://docs.google.com/document/d/{ID}/edit"))], &mut site).is_err());
    }

    /// The export as Slides gives it (read from a public presentation on 2026-12-17): the text boxes of a slide a line each,
    /// a box's own line breaks as vertical tabs, a blank line between slides.
    #[test]
    fn the_text_is_slides_own_export_with_the_line_breaks_of_its_boxes() {
        let export = "\u{feff}Baby Album\nImage Sources:\u{000b}http://a.example/1\u{000b}\n\nBath time is so much fun!\n";
        let mut site = FakeSite::new().get(&format!("https://docs.google.com/presentation/u/1/d/{ID}/export/txt"), 200, export);
        let text = call(&SKILL, "getPresentationText", &[json!(format!("https://docs.google.com/presentation/u/1/d/{ID}/edit"))], &mut site).unwrap();
        assert_eq!(text, json!("Baby Album\nImage Sources:\nhttp://a.example/1\n\n\nBath time is so much fun!\n"));
        assert!(site.sent().iter().all(|call| call.method == "GET"));
    }

    #[test]
    fn a_presentation_the_account_cannot_open_says_to_try_another_account_or_asks_for_the_sign_in() {
        let heard = |error: &str| crate::skillset::sign_in::heard(error).map(|skill| skill.name);
        let list = "https://accounts.google.com/ListAccounts";
        let one = r#"["gaia.l.a.r",[["gaia.l.a",1,"Ana","ana@example.com","",1,1,0,null,1,"111"]]]"#;
        let mut site = FakeSite::new().get("https://docs.google.com/presentation/d/", 404, "Not found").on("POST", list, 200, one);
        let error = call(&SKILL, "getPresentationText", &[json!(ID)], &mut site).unwrap_err();
        assert!(heard(&error).is_none() && error.contains("another uid") && error.contains("HTTP 404"), "{error}");
        let mut site = FakeSite::new().get("https://docs.google.com/presentation/d/", 200, "<!DOCTYPE html><title>Sign-in</title>").on("POST", list, 200, r#"["gaia.l.a.r",[]]"#);
        let error = call(&SKILL, "getPresentationText", &[json!(ID)], &mut site).unwrap_err();
        assert_eq!(heard(&error), Some("google-slides"), "{error}");
    }
}
