//! Google Slides made and changed with no tab. A new presentation is a PowerPoint file (`work::deck`) that Drive's own service makes
//! one of Google's of. One that is there is changed in Slides' own editor, on a page out of sight (`editor.js`): it is never replaced
//! by a file, which would lose what the person has in it. Both are the person's to allow (`Ctx::change`), and neither is said to be
//! done before the presentation, read afresh, shows it.

use std::sync::Mutex;
use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use super::super::Ctx;
use super::super::google_docs::{Doc, address, doc_of};
use super::super::google_drive::WEB_KEY;
use super::super::google_service::{Ask, File, Service};
use super::super::sign_in::heard;
use super::super::text::{number_arg, text_arg};
use super::KIND;
use super::read::{Page, saved};
use crate::work::deck::{self, Line, Mark, Slide};

const ORIGIN: &str = "https://docs.google.com";
/// The two scripts as one function of one argument: what makes the changes is given what reads Slides' record.
const EDITOR: &str = concat!("async (argument) => (\n", include_str!("editor.js"), "\n)(argument, (\n", include_str!("record.js"), "\n)())");
/// The waits before the looks at the saved presentation, in milliseconds.
const LOOKS: [u64; 5] = [100, 1000, 2000, 4000, 6000];
/// The longest presentation a script is given whole after it was made, in characters.
const WHOLE: usize = 8000;

/// Drive's service as it takes a new file, asked from a page of Slides' with Drive's key.
static SERVICE: Service = Service {
    origin: ORIGIN,
    base: "https://clients6.google.com/upload/drive/v2internal",
    key: WEB_KEY,
    app: "https://drive.google.com/drive/u/{uid}/my-drive",
    found: Mutex::new(None),
};

/// `googleSlides.create(title, slides, uid)`: a new presentation; the slides as Markdown or as a list (`deck::SHAPES`). The last
/// argument may be `{uid, folder}`, the folder by its id.
pub(super) fn create(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let title = text_arg(args.first(), "the presentation's title")?;
    let slides = deck::slides(args.get(1))?;
    let (uid, folder) = match args.get(2) {
        Some(Value::Object(options)) => (options.get("uid"), options.get("folder").and_then(Value::as_str)),
        uid => (uid, None),
    };
    let uid = number_arg(uid, "uid", 0)?;
    ctx.change()?;
    let mut about = json!({"title": title, "mimeType": "application/vnd.google-apps.presentation"});
    if let Some(folder) = folder {
        about["parents"] = json!([{"id": folder}]);
    }
    let ask = Ask { uid, method: "POST", path: "/files?uploadType=multipart&convert=true&supportsAllDrives=true&fields=id", body: Some(("application/json; charset=UTF-8", about.to_string())), own_zone: None };
    let file = File { kind: deck::KIND, bytes: &deck::written(title, &slides) };
    let reply = SERVICE.ask_with(ctx, &ask, Some(&file)).map_err(|why| match heard(&why) {
        Some(_) => why,
        None => format!("It is not sure that the presentation was made: {why} Look with googleDrive.search before you make it again."),
    })?;
    if !reply.ok() {
        return Err(SERVICE.refusal(ctx, uid, "Google did not make the presentation", &reply));
    }
    let made = reply.json()?;
    let doc = Doc { id: made["id"].as_str().ok_or("Google made the presentation and did not say which it is: look with googleDrive.recent")?.to_string(), uid: Some(uid) };
    let url = address(KIND, &doc, "edit");
    let mut answer = json!({"verified": true, "presentationId": doc.id, "title": title, "url": url, "count": slides.len()});
    let shows = |pages: &[Page]| match slides.iter().zip(pages).flat_map(|(slide, page)| slide.shown().into_iter().filter(|line| !page.shows(line))).next() {
        Some(line) => Err(format!("it does not show \"{}\"", line.chars().take(80).collect::<String>())),
        None if pages.len() != slides.len() => Err(format!("it has {} slides and not {}", pages.len(), slides.len())),
        None => Ok(()),
    };
    match looked(ctx, &doc, &LOOKS[..3], shows) {
        Ok(pages) => answer["slides"] = whole(&pages),
        // Google made it and named it: that it cannot be read for the moment is no reason to doubt that it is there.
        Err((false, _)) => answer["slides"] = json!("Google made the presentation of these slides. It could not be read back for the moment."),
        Err((true, why)) => return Err(format!("The presentation was made ({url}), but {why}. Read it with googleSlides.getSlides and put right what is missing with googleSlides.edit: do not make it again.")),
    }
    Ok(answer)
}

const SHAPES: &str = "A change is {find: \"words there\", replace: \"words\", slide: 2, all: true for every place}, {slide: 2, title: \"…\", points: [\"…\"] or text: \"…\", notes: \"…\"}, {slide: 2, append: [\"one more point\"]}, {add: \"## Title\\n- point\", after: 2}, {remove: 3} or {move: 5, to: 2}. A slide is named by the number it has before the call.";

/// A change, with its slides by their numbers.
enum Change {
    Replace { find: String, words: String, slide: Option<usize>, all: bool },
    Write { slide: usize, edit: Value },
    Add { slides: Vec<Value>, after: Option<usize> },
    Remove(usize),
    Move { slide: usize, to: usize },
}

/// `googleSlides.edit(presentation, changes)`: the changes one after the other, all of them or none (`SHAPES`).
pub(super) fn edit(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let doc = doc_of(args.first(), KIND)?;
    let given: Vec<&Value> = match args.get(1) {
        Some(Value::Array(all)) => all.iter().collect(),
        Some(one @ Value::Object(_)) => vec![one],
        _ => Vec::new(),
    };
    // What is wrong in the call is said before the person is asked for anything.
    let changes = given.into_iter().map(asked).collect::<Result<Vec<_>, _>>()?.into_iter().flatten().collect::<Vec<_>>();
    if changes.is_empty() {
        return Err(format!("say what to change. {SHAPES}"));
    }
    let before = saved(ctx, &doc)?;
    let ids: Vec<&str> = before.iter().map(|page| page.id.as_str()).collect();
    let edits = changes.iter().map(|change| named(change, &ids)).collect::<Result<Vec<Value>, String>>()?;
    ctx.change()?;
    let url = address(KIND, &doc, "edit");
    let argument = json!({"singleDispatch": true, "slides": ids, "edits": edits});
    let done = ctx.in_page(ORIGIN, &url[ORIGIN.len()..], EDITOR, argument).map_err(|why| match why.starts_with("Nothing was changed") || why.starts_with("The presentation may") || heard(&why).is_some() {
        true => why,
        false => format!("It is not sure whether the presentation was changed: {why} Read it before anything else."),
    })?;

    // What the editor holds now: the slides in their order, and the words of those it changed.
    let order: Vec<&str> = done["slides"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let touched: Vec<(&str, Vec<&str>)> = done["touched"].as_array().into_iter().flatten().filter_map(|slide| Some((slide["id"].as_str()?, slide["texts"].as_array()?.iter().filter_map(Value::as_str).collect()))).collect();
    let shows = |pages: &[Page]| {
        if pages.iter().map(|page| page.id.as_str()).ne(order.iter().copied()) {
            return Err("its slides are not in the order they should be".to_string());
        }
        let missing = touched.iter().find_map(|(id, texts)| {
            let page = pages.iter().find(|page| page.id == *id)?;
            texts.iter().flat_map(|text| text.lines()).find(|line| !page.shows(line))
        });
        missing.map_or(Ok(()), |line| Err(format!("it does not show \"{}\"", line.chars().take(80).collect::<String>())))
    };
    // Slides' server took the changes, or the presentation read afresh shows them.
    let kept = done["kept"] == true;
    let slides = match looked(ctx, &doc, if kept { &LOOKS[..2] } else { &LOOKS }, shows) {
        Ok(pages) => pages.iter().enumerate().filter(|(_, page)| touched.iter().any(|(id, _)| *id == page.id)).map(|(at, page)| page.told(at + 1)).collect(),
        Err(_) if kept => touched.iter().map(|(id, texts)| json!({"slide": order.iter().position(|one| one == id).map(|at| at + 1), "text": texts.join("\n")})).collect::<Vec<_>>(),
        Err((_, why)) => return Err(format!("Slides' editor took the changes, but {why}. Read the presentation before you change it again.")),
    };
    Ok(json!({"verified": true, "url": url, "changes": done["changes"], "count": order.len(), "slides": slides}))
}

/// The presentation as it is saved, when `shows` finds in it what it should have, looked at after each of `waits`; else whether it
/// could be read, and what is wrong with it.
fn looked(ctx: &mut Ctx<'_>, doc: &Doc, waits: &[u64], shows: impl Fn(&[Page]) -> Result<(), String>) -> Result<Vec<Page>, (bool, String)> {
    let mut why = (false, String::new());
    for wait in waits {
        thread::sleep(Duration::from_millis(if cfg!(test) { 0 } else { *wait }));
        why = match saved(ctx, doc) {
            Ok(pages) => match shows(&pages) {
                Ok(()) => return Ok(pages),
                Err(wrong) => (true, wrong),
            },
            Err(error) => (why.0, format!("it could not be read again: {error}")),
        };
    }
    Err(why)
}

/// The slides for the script, so that it need not read them again: with all they say, unless they are many.
fn whole(pages: &[Page]) -> Value {
    let told: Vec<Value> = pages.iter().enumerate().map(|(at, page)| page.told(at + 1)).collect();
    if told.iter().map(|slide| slide.to_string().chars().count()).sum::<usize>() <= WHOLE {
        return json!(told);
    }
    json!(pages.iter().enumerate().map(|(at, page)| json!({"slide": at + 1, "title": page.title})).collect::<Vec<_>>())
}

/// A change as it was given, or several of one kind, read and checked as far as it can be without the presentation.
fn asked(change: &Value) -> Result<Vec<Change>, String> {
    let has = |key: &str| change.get(key).filter(|value| !value.is_null());
    let number = |key: &str| has(key).map(|value| slide_number(value).ok_or_else(|| format!("{key} must be the number of a slide. {SHAPES}"))).transpose();
    let words = |key: &str| has(key).map(|value| value.as_str().map(|words| words.replace("\r\n", "\n")).ok_or_else(|| format!("{key} must be text. {SHAPES}"))).transpose();
    if let Some(gone) = has("remove") {
        let all = gone.as_array().map_or_else(|| vec![gone], |all| all.iter().collect());
        return all.into_iter().map(|one| slide_number(one).map(Change::Remove).ok_or_else(|| format!("remove must be the number of a slide. {SHAPES}"))).collect();
    }
    if let Some(slide) = number("move")? {
        return Ok(vec![Change::Move { slide, to: number("to")?.filter(|to| *to > 0).ok_or_else(|| format!("say to which number the slide goes. {SHAPES}"))? }]);
    }
    if let Some(slides) = has("add") {
        let slides = deck::slides(Some(slides))?;
        if slides.iter().any(|slide| !slide.table.is_empty()) {
            return Err("a table cannot be put into a presentation that is there: add the slide without it, and say that the table is still to be made in the editor (Insert > Table). A new presentation (googleSlides.create) may have one.".into());
        }
        let after = match (number("after")?, number("before")?.or(number("at")?)) {
            (Some(after), _) => Some(after),
            (None, before) => before.map(|before| before.saturating_sub(1)),
        };
        return Ok(vec![Change::Add { slides: slides.iter().map(fresh).collect(), after }]);
    }
    if let Some(find) = words("find")? {
        let words = words("replace")?.ok_or_else(|| format!("say what to put for the words. {SHAPES}"))?;
        if find.trim().is_empty() || find == words {
            return Err(format!("find must be words that stand in the presentation, and replace others. {SHAPES}"));
        }
        return Ok(vec![Change::Replace { find, words, slide: number("slide")?, all: change["all"] == true }]);
    }
    let slide = number("slide")?.ok_or_else(|| format!("say what to change. {SHAPES}"))?;
    let mut edit = json!({"op": "change"});
    if let Some(title) = words("title")? {
        edit["title"] = one(&title.split_whitespace().collect::<Vec<_>>().join(" "));
    }
    if let Some(notes) = words("notes")? {
        edit["notes"] = one(&notes);
    }
    let own: serde_json::Map<String, Value> = ["points", "text", "subtitle"].into_iter().filter_map(|key| Some((key.to_string(), has(key)?.clone()))).collect();
    if let Some(more) = has("append") {
        let more = match more {
            Value::Array(_) => json!({"points": more}),
            more => json!({"text": more}),
        };
        edit["more"] = json!(true);
        edit["text"] = text(&lines(more)?, "same");
    } else if own.values().any(|value| *value == "" || *value == json!([])) {
        edit["text"] = one("");
    } else if !own.is_empty() {
        edit["text"] = text(&lines(Value::Object(own))?, "");
    }
    if ["title", "notes", "text"].iter().all(|key| edit.get(*key).is_none()) {
        return Err(format!("say what to change on slide {slide}. {SHAPES}"));
    }
    Ok(vec![Change::Write { slide, edit }])
}

/// A slide's number, as a number or as text ("3", "slide 3").
fn slide_number(value: &Value) -> Option<usize> {
    let text = |text: &str| text.trim().trim_start_matches(|c: char| !c.is_ascii_digit()).parse().ok();
    value.as_u64().map(|number| number as usize).or_else(|| value.as_str().and_then(text))
}

/// The lines of `given`, the fields of a slide that is there, as a new slide would have them.
fn lines(mut given: Value) -> Result<Vec<Line>, String> {
    // A title that is not used: a slide of nothing but blanks is refused as one that holds nothing.
    given["title"] = json!("-");
    Ok(deck::slides(Some(&json!([given])))?.remove(0).lines)
}

/// Lines as the editor's script takes them: the words, the mark and the level of each, and where words are bold, italic or a link, in
/// the script's own way of counting letters. `plain`: how a line with no mark is marked.
fn text(lines: &[Line], plain: &str) -> Value {
    let (mut words, mut marks, mut looks, mut at) = (String::new(), Vec::new(), Vec::new(), 0);
    for (n, line) in lines.iter().enumerate() {
        if n > 0 {
            words.push('\n');
            at += 1;
        }
        marks.push(match line.mark {
            Mark::Plain => json!([plain, 0]),
            Mark::Point => json!(["point", line.level]),
            Mark::Number => json!(["number", line.level]),
        });
        for run in &line.runs {
            let end = at + run.text.encode_utf16().count();
            words.push_str(&run.text);
            for (on, style) in [(run.bold, "bold"), (run.italic, "italic")] {
                if on {
                    looks.push(json!([at, end, style]));
                }
            }
            if let Some(address) = &run.link {
                looks.push(json!([at, end, "link", address]));
            }
            at = end;
        }
    }
    json!({"words": words, "marks": marks, "looks": looks})
}

/// Words with no marks, whose looks are those of the place they stand in.
fn one(words: &str) -> Value {
    json!({"words": words, "marks": words.split('\n').map(|_| json!(["", 0])).collect::<Vec<_>>()})
}

/// A new slide as the editor's script takes it.
fn fresh(slide: &Slide) -> Value {
    let kind = if slide.opening { "opening" } else if slide.lines.is_empty() { "alone" } else { "points" };
    json!({"kind": kind, "title": one(&slide.title), "text": text(&slide.lines, ""), "notes": one(&slide.notes)})
}

/// A change as the editor's script takes it: the slides by what Slides calls them, which stays when their numbers do not.
fn named(change: &Change, ids: &[&str]) -> Result<Value, String> {
    let id = |number: usize| number.checked_sub(1).and_then(|at| ids.get(at)).copied().ok_or_else(|| format!("there is no slide {number}: the presentation has {}. Read it with googleSlides.getSlides.", ids.len()));
    Ok(match change {
        Change::Replace { find, words, slide, all } => json!({"op": "replace", "find": find, "words": words, "slide": slide.map(id).transpose()?, "all": all}),
        Change::Write { slide, edit } => {
            let mut edit = edit.clone();
            edit["slide"] = json!(id(*slide)?);
            edit
        }
        Change::Add { slides, after } => {
            let mut edit = json!({"op": "add", "slides": slides});
            if let Some(after) = after.filter(|after| *after < ids.len()) {
                edit["after"] = json!(if after == 0 { "" } else { id(after)? });
            }
            edit
        }
        Change::Remove(slide) => json!({"op": "remove", "slide": id(*slide)?}),
        Change::Move { slide, to } => json!({"op": "move", "slide": id(*slide)?, "to": to}),
    })
}

#[cfg(test)]
mod tests;
