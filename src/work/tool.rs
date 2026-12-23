//! The `files` tool: what a run does with the files of the chat. One tool with a few plain operations, none made for a
//! kind of task: read, find, write, change, turn into another kind, ask a model that sees and hears, unpack, list. A call
//! that cannot be done answers with why and what can be, as any answer: the tool itself is well, and is not withdrawn.

use serde_json::Value;

use super::{Origin, Shape, WorkFile, Workspace, convert, kind, lent::few, media, read, text, workshop::Workshop, zip::Zip};
use crate::{ports::Model, resource::ResourceKind, tools::Tool};

pub const TOOL_ID: &str = "files";

/// How much of a file's words are given at a time when no more are asked for. The answer says how long the whole is and how
/// to read on, and `all` gives it at once.
const PART: usize = 16_000;
/// How much is shown of what a new document says when it is read back: what tells whether it came out as it was meant.
const READ_BACK: usize = 4_000;
/// What is said with an answer on how an office file looks.
const ROUGH: &str = "\n[A file of this kind is drawn only roughly here: widths, tabs and the ends of pages are other in its own program. \
    To check the layout of one you made, ask about a PDF made from the same page.]";
/// How many places of the words looked for are told, and how much around each.
const PLACES: usize = 30;
const AROUND: usize = 120;

/// The tool as the model is told of it, by what the platform does.
pub fn tool(shop: &dyn Workshop, eyes: bool) -> Tool {
    let offers = shop.offers();
    let mut does = String::from(
        "work with the files of this chat, the ones FILES lists: what the person gave, what you made, what a page saved. A file is known by its name. \
         Arguments: \"do\" with one of these.\n\
         \x20 read: file. The words of a document, table, page or program; of an archive, what is in it. A long one comes in parts: from (the character to start at), or all: true. source: true gives a web page as it is written.\n\
         \x20 find: words, and file (none: in every file). Where they stand, to read from there.\n\
         \x20 write: file, text, note (what it is, one line). add: true puts the text at the end of the file it has.\n\
         \x20 change: file, old, new. Puts new in the place of old, which must stand there once; every: true for every place.\n",
    );
    does.push_str(&format!("  convert: file, to (the new name, whose end says the kind). {}\n", convert::ways(shop)));
    if eyes {
        does.push_str("  ask: file, question. Someone who sees and hears answers from a picture, a scan, a recording, a video, or the look of a document's page (page: which one).\n");
    }
    does.push_str("  unpack: file (a zip archive). list: every file.\n");
    does.push_str("  A document for a person: write it as a web page with its style in it (or as Markdown), convert it, and read what the answer says it holds");
    does.push_str(if eyes && offers.draws { "; ask how it looks before it goes to anyone. " } else { ". " });
    does.push_str("Put in it what you were told and found, and nothing you made up. Give a page a file by its name, with an upload action.");
    Tool { id: TOOL_ID.into(), title: "Files".into(), description: does, kind: ResourceKind::Skill, reaches: Vec::new() }
}

/// The files of a chat and what works on them, for the calls of the tool.
pub struct Files<'a> {
    pub workspace: &'a Workspace,
    pub shop: &'a dyn Workshop,
    /// The model that sees and hears; none when the run has none.
    pub eyes: Option<&'a dyn Model>,
}

/// Whether a call changes the files, so that what was read before may read otherwise now.
pub fn changes(arguments: &Value) -> bool {
    matches!(wanted(arguments).as_str(), "write" | "change" | "convert" | "unpack")
}

fn wanted(arguments: &Value) -> String {
    said(arguments, &["do", "operation", "op", "action"]).unwrap_or_default().trim().to_lowercase()
}

/// The first of these fields that holds words. A model writes a number or a yes as words now and then, and the other way.
pub(super) fn said(arguments: &Value, names: &[&str]) -> Option<String> {
    names.iter().find_map(|name| match arguments.get(name)? {
        Value::String(words) => Some(words.clone()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    })
}

fn number(arguments: &Value, name: &str) -> Option<usize> {
    said(arguments, &[name])?.trim().parse::<f64>().ok().filter(|number| *number >= 0.).map(|number| number as usize)
}

fn yes(arguments: &Value, name: &str) -> bool {
    match arguments.get(name) {
        Some(Value::Bool(yes)) => *yes,
        Some(Value::String(words)) => matches!(words.trim().to_lowercase().as_str(), "true" | "yes" | "1"),
        _ => false,
    }
}

impl Files<'_> {
    /// Carries out one call. What could not be done comes back as an answer that says why.
    pub fn call(&self, arguments: &Value) -> String {
        self.done(arguments).unwrap_or_else(|why| format!("Not done: {why}"))
    }

    fn done(&self, arguments: &Value) -> Result<String, String> {
        match wanted(arguments).as_str() {
            "read" => self.read(arguments),
            "find" => self.find(arguments),
            "write" => self.write(arguments),
            "change" => self.change(arguments),
            "convert" => self.convert(arguments),
            "ask" => self.ask(arguments),
            "unpack" => self.unpack(arguments),
            "list" => Ok(self.list()),
            other => Err(format!("{other:?} is nothing this tool does. \"do\" is one of read, find, write, change, convert, ask, unpack, list.")),
        }
    }

    /// The file a call names.
    fn file(&self, arguments: &Value) -> Result<WorkFile, String> {
        let name = said(arguments, &["file", "name", "path"]).unwrap_or_default();
        self.workspace.find(&name).ok_or_else(|| {
            let names: Vec<String> = self.workspace.files().into_iter().map(|file| file.name).collect();
            let there = if names.is_empty() { "There are no files yet.".into() } else { format!("The files: {}.", names.join(", ")) };
            if name.trim().is_empty() { format!("Say which file. {there}") } else { format!("There is no one file {name:?}. {there}") }
        })
    }

    fn list(&self) -> String {
        let lines: Vec<String> = self.workspace.files().iter().map(WorkFile::line).collect();
        if lines.is_empty() { "There are no files yet.".into() } else { lines.join("\n") }
    }

    fn read(&self, arguments: &Value) -> Result<String, String> {
        let file = self.file(arguments)?;
        let path = self.workspace.folder().join(&file.name);
        let what = kind::of(&path)?;
        let document = if what.shape == Shape::Page && yes(arguments, "source") {
            let bytes = std::fs::read(&path).map_err(|error| error.to_string())?;
            super::Document { words: text::decode(&bytes), pages: 0 }
        } else {
            match read::words(self.shop, &path) {
                Ok(document) if !document.words.trim().is_empty() => document,
                // A picture, a recording, or a document that is a scan: someone who sees and hears writes down what it says.
                other if media::takes(what) && self.eyes.is_some() => {
                    let words = self.asked(&file, media::WRITE_DOWN, None)?;
                    super::Document { words, pages: other.map(|document| document.pages).unwrap_or(0) }
                }
                other => other?,
            }
        };
        let whole = document.words.chars().count();
        let pages = match document.pages {
            0 => String::new(),
            1 => ", 1 page".into(),
            pages => format!(", {pages} pages"),
        };
        let head = format!("{} ({}{pages}, {whole} characters)", file.name, what.called);
        if whole == 0 {
            return Ok(format!("{head} holds no words."));
        }
        let from = number(arguments, "from").unwrap_or(0);
        if from >= whole {
            return Err(format!("{head} ends before character {from}."));
        }
        let take = if yes(arguments, "all") { whole } else { number(arguments, "characters").unwrap_or(PART).max(1) };
        let end = (from + take).min(whole);
        let part: String = document.words.chars().skip(from).take(end - from).collect();
        Ok(match (from, end == whole) {
            (0, true) => format!("{head}:\n{part}"),
            (_, true) => format!("{head}, from character {from} to its end:\n{part}"),
            (_, false) => format!("{head}, characters {from} to {end}:\n{part}\n[It goes on: read on with from: {end}, or give all: true.]"),
        })
    }

    fn find(&self, arguments: &Value) -> Result<String, String> {
        let sought = said(arguments, &["words", "text", "find"]).unwrap_or_default();
        let sought = sought.trim();
        if sought.is_empty() {
            return Err("Say which words to find.".into());
        }
        let files = if said(arguments, &["file", "name"]).is_some_and(|name| !name.trim().is_empty()) { vec![self.file(arguments)?] } else { self.workspace.files() };
        let (mut told, mut found, mut wordless) = (Vec::new(), 0, Vec::new());
        for file in files {
            let Some(document) = read::words(self.shop, &self.workspace.folder().join(&file.name)).ok().filter(|document| !document.words.trim().is_empty()) else {
                wordless.push(file.name);
                continue;
            };
            for (at, around) in places(&document.words, sought) {
                found += 1;
                if told.len() < PLACES {
                    told.push(format!("{} at character {at}: {around}", file.name));
                }
            }
        }
        let more = if found > told.len() { format!("\nThese are the first {} of {found} places.", told.len()) } else { String::new() };
        // What was not looked into may hold them all the same: a picture, a scan, a recording.
        let unread = if wordless.is_empty() { String::new() } else { format!("\nThese hold no words that can be searched: {}. Read them, or ask about them.", few(&wordless)) };
        Ok(if told.is_empty() { format!("{sought:?} stands nowhere in them.{unread}") } else { format!("{}{more}{unread}", told.join("\n")) })
    }

    fn write(&self, arguments: &Value) -> Result<String, String> {
        let name = said(arguments, &["file", "name", "path"]).unwrap_or_default();
        let words = said(arguments, &["text", "content"]).ok_or("Give the text to write.")?;
        let note = said(arguments, &["note", "about"]).unwrap_or_default();
        let old = yes(arguments, "add").then(|| self.workspace.find(&name)).flatten();
        let end = kind::extension(&name);
        if !is_words_name(&end) {
            return Err(format!("Words are no {end} file. Write them as .html, .md or .csv, and convert that to {name}."));
        }
        let file = match old {
            Some(old) => self.workspace.write(&old.name, format!("{}{words}", self.kept_words(&old)?).as_bytes(), Origin::Made, &note)?,
            None => self.workspace.write(&name, words.as_bytes(), Origin::Made, &note)?,
        };
        Ok(format!("Written: {}.{}", file.line(), self.out_of_place(&file)))
    }

    /// What is wrong with the rows of a table that was just written: a value with a comma in it that is in no quotes makes two of itself
    /// and moves the ones after it. A run mended the document it made from such a table four times, and not the table (2026-12-23).
    fn out_of_place(&self, file: &WorkFile) -> String {
        if !matches!(kind::extension(&file.name).as_str(), "csv" | "tsv") {
            return String::new();
        }
        let rows = self.workspace.rows(file).unwrap_or_default();
        let columns = rows.first().map_or(0, Vec::len);
        let wrong: Vec<String> = rows.iter().enumerate().filter(|(_, row)| columns > 1 && row.len() != columns && !(row.len() == 1 && row[0].is_empty())).map(|(at, row)| format!("row {} has {} values", at + 1, row.len())).collect();
        let Some(first) = wrong.first() else { return String::new() };
        let more = if wrong.len() > 1 { format!(" ({} rows in all)", wrong.len()) } else { String::new() };
        format!("\nBut its rows do not fit its {columns} columns: {first}{more}. A value with a comma in it stands in double quotes: \"Seoul, Korea\". Mend the table before anything is made from it.")
    }

    /// What a file holds that is kept as words. A document or a picture written over with words would be neither.
    fn kept_words(&self, file: &WorkFile) -> Result<String, String> {
        let path = self.workspace.folder().join(&file.name);
        let what = kind::of(&path)?;
        if !matches!(what.shape, Shape::Words | Shape::Page) {
            return Err(format!("{} is a {}, which words are not put into: change what it was made from, and convert that again.", file.name, what.called));
        }
        std::fs::read(&path).map(|bytes| text::decode(&bytes)).map_err(|error| error.to_string())
    }

    fn change(&self, arguments: &Value) -> Result<String, String> {
        let file = self.file(arguments)?;
        let (old, new) = (said(arguments, &["old"]).unwrap_or_default(), said(arguments, &["new"]).ok_or("Give the words to put there, as new (empty takes the old ones out).")?);
        let words = self.kept_words(&file)?;
        let places = if old.is_empty() { 0 } else { words.matches(&old).count() };
        if places == 0 {
            return Err(format!("{old:?} does not stand in {} as it is written there: read it, a web page with source: true.", file.name));
        }
        if places > 1 && !yes(arguments, "every") {
            return Err(format!("{old:?} stands in {} {places} times: give more of the words around the one you mean, or every: true.", file.name));
        }
        let file = self.workspace.write(&file.name, words.replace(&old, &new).as_bytes(), Origin::Made, "")?;
        Ok(format!("Changed in {places} place{}: {}.", if places == 1 { "" } else { "s" }, file.line()) + &self.out_of_place(&file))
    }

    fn convert(&self, arguments: &Value) -> Result<String, String> {
        let file = self.file(arguments)?;
        let to = said(arguments, &["to", "as"]).unwrap_or_default();
        let made = convert::convert(self.workspace, self.shop, &file, &to, number(arguments, "page").unwrap_or(1).max(1))?;
        let mut answer = format!("Made: {}.", made.line());
        // What it says when it is opened, as whoever gets it will read it: words that came out in the wrong order, or not at
        // all, are seen here and nowhere else.
        if let Ok(document) = read::words(self.shop, &self.workspace.folder().join(&made.name)) {
            let whole = document.words.chars().count();
            let pages = match document.pages {
                0 => String::new(),
                1 => " It has 1 page.".into(),
                pages => format!(" It has {pages} pages."),
            };
            let shown: String = document.words.chars().take(READ_BACK).collect();
            let rest = if whole > READ_BACK { format!("\n[The first {READ_BACK} of {whole} characters.]") } else { String::new() };
            answer.push_str(&if whole == 0 { format!("{pages} It holds no words.") } else { format!("{pages} Read back, it says:\n{shown}{rest}") });
        }
        Ok(answer)
    }

    fn ask(&self, arguments: &Value) -> Result<String, String> {
        let file = self.file(arguments)?;
        let question = said(arguments, &["question", "text"]).filter(|question| !question.trim().is_empty()).unwrap_or_else(|| media::WRITE_DOWN.into());
        let answer = self.asked(&file, &question, number(arguments, "page"))?;
        // How an office file is laid out is the work of its own program: what is drawn of it here is near that and no more.
        let is_rough = matches!(kind::of(&self.workspace.folder().join(&file.name))?.shape, Shape::Office(_));
        Ok(format!("Of {}: {answer}{}", file.name, if is_rough { ROUGH } else { "" }))
    }

    /// The answer of the model that sees and hears to a question about a file.
    fn asked(&self, file: &WorkFile, question: &str, page: Option<usize>) -> Result<String, String> {
        let eyes = self.eyes.ok_or("There is no model here that sees or hears.")?;
        media::ask(eyes, self.workspace, self.shop, file, question, page)
    }

    fn unpack(&self, arguments: &Value) -> Result<String, String> {
        let file = self.file(arguments)?;
        let bytes = std::fs::read(self.workspace.folder().join(&file.name)).map_err(|error| error.to_string())?;
        let zip = Zip::open(&bytes)?;
        let folder = file.name.rsplit_once('.').map_or(file.name.as_str(), |(stem, _)| stem);
        let (mut out, mut left) = (Vec::new(), Vec::new());
        for name in zip.names() {
            match zip.read(name).and_then(|bytes| self.workspace.write(&format!("{folder}/{name}"), &bytes, Origin::Made, &format!("from {}", file.name))) {
                Ok(file) => out.push(file.line()),
                Err(why) => left.push(format!("{name}: {why}")),
            }
        }
        let left = if left.is_empty() { String::new() } else { format!("\nNot unpacked:\n{}", left.join("\n")) };
        Ok(format!("Unpacked:\n{}{left}", out.join("\n")))
    }
}

/// Whether a file of this name is kept as words.
fn is_words_name(end: &str) -> bool {
    !matches!(end, "pdf" | "docx" | "doc" | "xlsx" | "xls" | "pptx" | "ppt" | "odt" | "ods" | "odp" | "rtf" | "epub" | "zip" | "png" | "jpg" | "jpeg" | "gif" | "webp" | "mp3" | "mp4" | "wav" | "m4a" | "mov")
}

/// Where words stand in a text, capitals and small letters alike: the character each place starts at, and what is around it.
fn places(text: &str, sought: &str) -> Vec<(usize, String)> {
    let small = |sign: char| sign.to_lowercase().next().unwrap_or(sign);
    let signs: Vec<char> = text.chars().collect();
    let low: Vec<char> = signs.iter().copied().map(small).collect();
    let sought: Vec<char> = sought.chars().map(small).collect();
    let mut found = Vec::new();
    let mut at = 0;
    while at + sought.len() <= low.len() {
        if low[at..at + sought.len()] == sought[..] {
            let around: String = signs[at.saturating_sub(AROUND)..(at + sought.len() + AROUND).min(signs.len())].iter().collect();
            found.push((at, around.split_whitespace().collect::<Vec<_>>().join(" ")));
            at += sought.len();
        } else {
            at += 1;
        }
    }
    found
}

#[cfg(test)]
mod tests;
