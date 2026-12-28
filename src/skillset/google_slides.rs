//! google-slides (`googleSlides`): a Google Slides presentation with the person's own login and no tab: its text through Slides' own
//! export of it, its slides one by one through the page Slides gives of it for reading (`google_slides/read.rs`), for the account the
//! address names (`/u/N/`); made of Markdown, and changed in Slides' own editor on a page out of sight (`google_slides/write.rs`).

mod read;
mod write;

use serde_json::{Value, json};

use super::google_docs::{address, doc_of};
use super::{App, Category, Ctx, Function, Group, SiteSkill};

pub(super) static SKILL: SiteSkill = SiteSkill {
    name: "google-slides",
    global: "googleSlides",
    sites: &["https://docs.google.com", "https://drive.google.com", "https://accounts.google.com"],
    pages: &["docs.google.com/presentation"],
    sign_in: "https://accounts.google.com/ServiceLogin?service=wise&continue=https://docs.google.com/presentation/",
    changes: Some("make presentations and change the slides of yours"),
    functions: &[
        Function { name: "parseUrl", run: parse_url },
        Function { name: "getSlides", run: get_slides },
        Function { name: "getPresentationText", run: get_text },
        Function { name: "create", run: write::create },
        Function { name: "edit", run: write::edit },
        Function { name: "editUrl", run: edit_url },
    ],
    prelude: "",
    app: Some(App {
        title: "Google Slides",
        summary: "Read, make and change your presentations.",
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

/// `googleSlides.getSlides(target)`: every slide with its number, its title, its other text and the speaker's notes.
fn get_slides(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let doc = doc_of(args.first(), KIND)?;
    let pages = read::saved(ctx, &doc)?;
    Ok(json!(pages.iter().enumerate().map(|(at, page)| page.told(at + 1)).collect::<Vec<_>>()))
}

/// `googleSlides.getPresentationText(target)`: the text of every slide, as Slides exports it. The export gives each text box's own
/// line breaks as vertical tabs; they are given as new lines.
fn get_text(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let doc = doc_of(args.first(), KIND)?;
    let text = read::given(ctx, &doc, "export/txt")?;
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

    /// Slides' page for those who read a presentation as text (made of one of mine on 2026-12-28, its styles cut short).
    const VIEW: &str = r##"<!DOCTYPE html><html><head><script>var a = "<div class='slide'>";</script></head><body itemscope itemtype="http://schema.org/CreativeWork/PresentationObject"><div role="group" class="slide" title="Slide 1"><h1 class="offscreen-header">1 of 3</h1><section class="slide-content" aria-label="Slide 1" style="width:960px; height:540px;background-image: url(https://docs.google.com/presentation/u/0/d/x/viewpage?pageid=p1&amp;rev=1&amp;showText=0);"><div class="shape" title="" style="width:798px; height:97px; top:301px; left:81px"><p style="color:#C7D2E3;font-size:20.0pt;">What we do &amp; who does it</p></div><div class="shape" title="" style="width:798px; height:164px; top:119px; left:81px"><p style="font-size:40.0pt;">Launch<br>plan</p></div></section></div><div role="group" class="slide" title="Slide 2"><h1 class="offscreen-header">2 of 3</h1><section class="slide-content" style="background-image: url(https://docs.google.com/viewpage?pageid=g1a_0_5&amp;rev=1);"><div class="shape" style="top:128px;"><ul class="l-0"><li value="1" style="font-size:20.0pt;"><span>Launch on </span><span style="font-weight:700;">March 1</span></li><ul class="l-1"><li value="1" style="font-size:18.0pt;"><span>with ten</span></li></ul><li style="font-size:20.0pt;"><span></span></li></ul><ol><li style="font-size:20.0pt;">Read</li></ol><p style="font-size:20.0pt;">A line</p></div></section><aside aria-label="Slide 2" class="slide-notes" title="Speaker notes"><p style="font-size:11.0pt;">Say thanks.</p><p>Then the date.</p></aside></div><div role="group" class="slide" title="Slide 3"><section class="slide-content" style="background-image: url(x?pageid=p3&amp;rev=1);"><table cellpadding="0"><tr><td><div><p style="font-size:16.0pt;">Who<span></span></p></div></td><td><div><p>Task</p></div></td></tr><tr><td><p>Ana</p></td><td><p>Price</p><p>list</p></td></tr></table><div class="shape" style="top:37px;"><p style="font-size:26.0pt;">Who does what</p></div></section></div></body></html>"##;

    #[test]
    fn slides_are_read_one_by_one_with_their_titles_their_points_and_their_notes() {
        let mut site = FakeSite::new().get(&format!("https://docs.google.com/presentation/u/1/d/{ID}/htmlpresent"), 200, VIEW);
        let slides = call(&SKILL, "getSlides", &[json!({"presentationId": ID, "uid": 1})], &mut site).unwrap();
        assert_eq!(slides, json!([
            {"slide": 1, "title": "Launch plan", "text": "What we do & who does it"},
            {"slide": 2, "title": "", "text": "- Launch on March 1\n  - with ten\n1. Read\nA line", "notes": "Say thanks.\nThen the date."},
            {"slide": 3, "title": "Who does what", "text": "| Who | Task |\n| Ana | Price list |"},
        ]));
        assert_eq!(read::pages(VIEW).iter().map(|page| page.id.as_str()).collect::<Vec<_>>(), ["p1", "g1a_0_5", "p3"]);
        let mut site = FakeSite::new().get("https://docs.google.com/presentation/", 200, r#"<!DOCTYPE html><body itemtype="http://schema.org/CreativeWork/PresentationObject"></body>"#);
        assert!(call(&SKILL, "getSlides", &[json!(ID)], &mut site).unwrap_err().contains("getPresentationText"));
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
        let error = call(&SKILL, "getSlides", &[json!(ID)], &mut site).unwrap_err();
        assert_eq!(heard(&error), Some("google-slides"), "{error}");
    }
}
