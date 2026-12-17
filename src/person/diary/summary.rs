//! The summary of a day of the diary: one model call, from that day's orders alone, in the person's language. The
//! model is told only the orders, so it can say only what was asked; what it writes is cleaned as the orders are.

use std::path::Path;

use serde_json::json;

use super::{Day, Summary, keep_summary, load};
use crate::model::{clip_text, parse_json};
use crate::ports::{Error, ErrorKind, Message, Model, ModelRequest, Role};
use crate::secrets::Secrets;

/// What the summary is asked for.
pub const PROMPT: &str = include_str!("summary.md");
/// The name its reply schema is sent under.
pub const SCHEMA_NAME: &str = "diary_day";
/// The most lines a summary keeps.
pub const SUMMARY_LINES: usize = 8;
/// The most characters of one line of a summary.
const LINE_CHARS: usize = 300;

/// What the model is given of a day: its date, and its orders with the time each was given, oldest first.
pub fn material(day: &Day) -> String {
    let mut out = format!("The orders of {}:\n", day.day);
    for order in &day.orders {
        let text = order.text.lines().map(str::trim).filter(|line| !line.is_empty()).collect::<Vec<_>>().join(" / ");
        out.push_str(&format!("- {} {}\n", order.time, text));
    }
    out
}

/// The system prompt: the rules, with the person's language named, or, with none named, the orders' own.
fn prompt(language: &str) -> String {
    let language = match language.trim() {
        "" => "Write in the language the orders are written in.".to_string(),
        named => format!("Write in {named}."),
    };
    PROMPT.replace("{lines}", &SUMMARY_LINES.to_string()).replace("{language}", &language)
}

fn schema() -> serde_json::Value {
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["summary"],
        "properties": {"summary": {"type": "string"}},
    })
}

/// Has `model` write the summary of `day`, in `language` (a language's name, or empty for the orders' own). Its lines
/// are cleaned as orders are, and kept to `SUMMARY_LINES`.
pub fn write(model: &dyn Model, day: &Day, language: &str) -> Result<String, Error> {
    let messages = vec![
        Message { role: Role::System, text: prompt(language), cache: true, ..Default::default() },
        Message { role: Role::User, text: material(day), ..Default::default() },
    ];
    let response = model.complete(ModelRequest { messages, schema_name: SCHEMA_NAME.to_string(), schema: schema() })?;
    #[derive(serde::Deserialize)]
    struct Reply {
        summary: String,
    }
    let reply: Reply = parse_json(&response.content)
        .map_err(|why| Error::new(ErrorKind::Server, format!("the diary's summary could not be read: {why}")))?;
    let none = Secrets::default();
    let lines: Vec<String> = reply
        .summary
        .lines()
        .map(|line| clip_text(super::clean(line, &none).trim(), LINE_CHARS))
        .filter(|line| !line.is_empty())
        .take(SUMMARY_LINES)
        .collect();
    if lines.is_empty() {
        return Err(Error::new(ErrorKind::Server, "the model wrote an empty summary of the day"));
    }
    Ok(lines.join("\n"))
}

/// Writes and keeps the summary of every day of the diary in `folder` that is due on `today` (`Diary::due`), one model
/// call a day. The days summarized; at the first failure, what failed (the days after it wait for the next chance).
pub fn summarize_due(
    folder: &Path,
    model: &dyn Model,
    language: &str,
    today: &str,
    with_today: bool,
    now_ms: u64,
) -> Result<Vec<String>, String> {
    let diary = load(folder);
    let mut done = Vec::new();
    for name in diary.due(today, with_today) {
        let Some(day) = diary.day(&name) else { continue };
        let text = write(model, day, language).map_err(|why| format!("the summary of {name}: {}", why.message))?;
        let summary = Summary { text, orders: day.orders.len(), made_ms: now_ms };
        if keep_summary(folder, &name, summary)? {
            done.push(name);
        }
    }
    Ok(done)
}
