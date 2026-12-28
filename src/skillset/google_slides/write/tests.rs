use super::*;
use crate::skillset::google_slides::SKILL;
use crate::skillset::testing::{FakeSite, call, call_with};

const ID: &str = "1AbCdEfGhIjKlMnOpQrStUvWxYz0123456789";
const VIEW: &str = "https://docs.google.com/presentation/";

/// Slides' page of `slides` for reading: each its id, its title, its points and its notes.
fn view(slides: &[(&str, &str, &[&str], &str)]) -> String {
    let slides: String = slides.iter().map(|(id, title, points, notes)| {
        let points: String = points.iter().map(|point| format!("<li style=\"font-size:18.0pt;\"><span>{point}</span></li>")).collect();
        format!("<div role=\"group\" class=\"slide\" title=\"Slide\"><h1 class=\"offscreen-header\">1 of 9</h1><section class=\"slide-content\" style=\"width:960px;background-image: url(https://docs.google.com/viewpage?pageid={id}&amp;rev=1);\"><div class=\"shape\" style=\"top:128px;\"><ul>{points}</ul></div><div class=\"shape\" style=\"top:37px;\"><p style=\"font-size:26.0pt;\">{title}</p></div></section><aside class=\"slide-notes\"><p style=\"font-size:11.0pt;\">{notes}</p></aside></div>")
    }).collect();
    format!("<body itemtype=\"http://schema.org/CreativeWork/PresentationObject\">{slides}</body>")
}

fn target() -> Value {
    json!(format!("https://docs.google.com/presentation/u/1/d/{ID}/edit#slide=id.p"))
}

#[test]
fn a_presentation_is_made_of_a_file_and_read_again() {
    let mut site = FakeSite::new()
        .page(ORIGIN, |_| Ok(json!({"status": 200, "text": json!({"id": ID}).to_string()})))
        .get(&format!("{VIEW}u/2/d/{ID}/htmlpresent"), 200, &view(&[("p1", "Launch plan", &[], ""), ("p2", "Goal", &["Ten customers"], "Say thanks.")]));
    let made = call(&SKILL, "create", &[json!("Plan"), json!("# Launch plan\n\n## Goal\n- Ten customers\nNotes: Say thanks."), json!({"uid": 2, "folder": "f1"})], &mut site).unwrap();
    assert_eq!((made["verified"].clone(), made["count"].clone(), made["url"].as_str().unwrap()), (json!(true), json!(2), format!("{VIEW}u/2/d/{ID}/edit").as_str()));
    assert_eq!(made["slides"][1], json!({"slide": 2, "title": "Goal", "text": "- Ten customers", "notes": "Say thanks."}));
    let [asked] = site.pages_run() else { panic!("one request makes it") };
    assert_eq!((asked.argument["singleDispatch"].clone(), asked.argument["file"]["type"].as_str(), asked.argument["uid"].clone()), (json!(true), Some(deck::KIND), json!(2)));
    let about: Value = serde_json::from_str(asked.argument["body"].as_str().unwrap()).unwrap();
    assert_eq!(about, json!({"title": "Plan", "mimeType": "application/vnd.google-apps.presentation", "parents": [{"id": "f1"}]}));

    // What it does not show is said, with a warning not to make it twice; that it cannot be read for the moment is no doubt.
    let mut site = FakeSite::new().page(ORIGIN, |_| Ok(json!({"status": 200, "text": json!({"id": ID}).to_string()}))).get(VIEW, 200, &view(&[("p1", "Goal", &[], "")]));
    let error = call(&SKILL, "create", &[json!("Plan"), json!("## Goal\n- Ten customers")], &mut site).unwrap_err();
    assert!(error.contains("does not show \"Ten customers\"") && error.contains("do not make it again"), "{error}");
    let mut site = FakeSite::new().page(ORIGIN, |_| Ok(json!({"status": 200, "text": json!({"id": ID}).to_string()}))).get(VIEW, 500, "");
    assert_eq!(call(&SKILL, "create", &[json!("Plan"), json!("## Goal")], &mut site).unwrap()["verified"], true);
    // Nothing is made without the person's leave, nor of slides that cannot be read.
    let (error, held) = call_with(&SKILL, "create", &[json!("Plan"), json!("## Goal")], &mut FakeSite::new(), false, false);
    assert!(error.is_err() && held);
    let (error, held) = call_with(&SKILL, "create", &[json!("Plan"), json!([{"title": "A", "image": "x"}])], &mut FakeSite::new(), false, false);
    assert!(!held && error.unwrap_err().contains("has no \"image\""));
}

/// Changes `three slides` as the editor would, and says what the editor was asked for and what came back.
fn changed(changes: Value, done: Value) -> (Value, Result<Value, String>) {
    let three = [("p1", "Plan", &[] as &[&str], ""), ("p2", "Goal", &["Ten customers", "Low cost"], "Say thanks."), ("p3", "End", &[], "")];
    let mut site = FakeSite::new().get(&format!("{VIEW}u/1/d/{ID}/htmlpresent"), 200, &view(&three)).page(ORIGIN, move |_| Ok(done.clone()));
    let answer = call(&SKILL, "edit", &[target(), changes], &mut site);
    (site.pages_run().first().map(|page| page.argument.clone()).unwrap_or(Value::Null), answer)
}

#[test]
fn changes_reach_the_editor_with_the_slides_by_name() {
    let done = json!({"changes": 6, "kept": true, "slides": ["p1", "p2", "p3"], "touched": [{"id": "p2", "texts": ["Goal", "Ten customers\nLow cost"]}]});
    let changes = json!([
        {"find": "Ten customers", "replace": "Twenty", "slide": 2},
        {"slide": "slide 2", "title": "Costs\n now", "points": ["Video: **$300**", ["see [it](https://example.com/a)"]], "notes": "One.\nTwo."},
        {"slide": 1, "append": "One more"},
        {"add": "## Risks\n1. Partners \u{1F642} *late*\n\n# Part two\nAfter it", "before": 1},
        {"remove": [3]},
        {"move": 3, "to": 1},
    ]);
    let (asked, answer) = changed(changes, done);
    assert_eq!((&asked["singleDispatch"], &asked["slides"]), (&json!(true), &json!(["p1", "p2", "p3"])));
    let edits = &asked["edits"];
    assert_eq!(edits[0], json!({"op": "replace", "find": "Ten customers", "words": "Twenty", "slide": "p2", "all": false}));
    assert_eq!(edits[1], json!({"op": "change", "slide": "p2", "title": {"words": "Costs now", "marks": [["", 0]]}, "notes": {"words": "One.\nTwo.", "marks": [["", 0], ["", 0]]}, "text": {"words": "Video: $300\nsee it", "marks": [["point", 0], ["point", 1]], "looks": [[7, 11, "bold"], [16, 18, "link", "https://example.com/a"]]}}));
    assert_eq!((&edits[2]["more"], &edits[2]["text"]["marks"]), (&json!(true), &json!([["same", 0]])), "a line with no mark goes on as those before it");
    assert_eq!((&edits[3]["after"], &edits[3]["slides"][0]["kind"], &edits[3]["slides"][1]["kind"]), (&json!(""), &json!("points"), &json!("opening")));
    assert_eq!(edits[3]["slides"][0]["text"]["looks"], json!([[12, 16, "italic"]]), "letters are counted as the page's script counts them");
    assert_eq!((&edits[4], &edits[5]), (&json!({"op": "remove", "slide": "p3"}), &json!({"op": "move", "slide": "p3", "to": 1})));
    let answer = answer.unwrap();
    assert_eq!((&answer["verified"], &answer["changes"], &answer["count"]), (&json!(true), &json!(6), &json!(3)));
    assert_eq!(answer["slides"], json!([{"slide": 2, "title": "Goal", "text": "- Ten customers\n- Low cost", "notes": "Say thanks."}]));
}

#[test]
fn a_change_that_cannot_be_right_is_refused_before_anything_is_asked() {
    for (changes, why) in [
        (json!([]), "say what to change"),
        (json!([{"find": "a"}]), "say what to put for the words"),
        (json!([{"find": "a", "replace": "a"}]), "and replace others"),
        (json!([{"slide": 2}]), "say what to change on slide 2"),
        (json!([{"slide": "last", "title": "x"}]), "slide must be the number of a slide"),
        (json!([{"slide": 9, "title": "x"}]), "there is no slide 9: the presentation has 3"),
        (json!([{"move": 2}]), "say to which number"),
        (json!([{"add": "## A\n| a |\n|---|\n| b |"}]), "a table cannot be put into a presentation that is there"),
        (json!([{"slide": 1, "text": "![cat](https://example.com/a.png)"}]), "a picture cannot be put in"),
    ] {
        let (asked, answer) = changed(changes, Value::Null);
        let error = answer.unwrap_err();
        assert!(asked.is_null() && error.contains(why), "{error}");
    }
    let mut site = FakeSite::new().get(VIEW, 200, &view(&[("p1", "Plan", &[], "")]));
    let (error, held) = call_with(&SKILL, "edit", &[target(), json!({"remove": 1})], &mut site, false, false);
    assert!(error.is_err() && held && site.pages_run().is_empty());
}

#[test]
fn what_was_not_saved_or_is_not_sure_is_not_called_done() {
    let touched = |words: &str| json!([{"id": "p2", "texts": [words]}]);
    // The server took it: that Slides shows it a moment late is no matter.
    let (_, answer) = changed(json!({"slide": 2, "title": "New"}), json!({"changes": 1, "kept": true, "slides": ["p1", "p2", "p3"], "touched": touched("New")}));
    assert_eq!(answer.unwrap()["slides"], json!([{"slide": 2, "text": "New"}]));
    // It did not say so, and the presentation does not show it.
    for (order, words, why) in [(json!(["p1", "p2", "p3"]), "New", "does not show \"New\""), (json!(["p2", "p1", "p3"]), "Goal", "not in the order")] {
        let (_, answer) = changed(json!({"slide": 2, "title": "New"}), json!({"changes": 1, "kept": false, "slides": order, "touched": touched(words)}));
        let error = answer.unwrap_err();
        assert!(error.contains("editor took the changes, but") && error.contains(why), "{error}");
    }
    // The editor's own words are passed on; of anything else it is said that it is not sure.
    let (_, answer) = changed(json!({"remove": 1}), json!({"failed": "Nothing was changed: this account may only read the presentation."}));
    assert_eq!(answer.unwrap_err(), "Nothing was changed: this account may only read the presentation.");
    let mut site = FakeSite::new().get(VIEW, 200, &view(&[("p1", "Plan", &[], "")])).page(ORIGIN, |_| Err("Chromium did not answer the page request.".into()));
    let error = call(&SKILL, "edit", &[target(), json!({"remove": 1})], &mut site).unwrap_err();
    assert!(error.starts_with("It is not sure whether the presentation was changed") && error.contains("Read it before anything else"), "{error}");
}
