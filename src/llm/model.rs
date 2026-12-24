//! Talking to the driving model: the reply it must give, the JSON schema that shapes it, reading
//! it, and turning the actions it wrote into ones the browser can run.

mod checks;
mod actions;
mod entries;
mod meant;
mod schema;
pub(crate) mod wire;
pub(crate) use schema::reply_schema_with_browser;
pub use actions::is_action_kind;
pub use entries::RawEntry;
pub(crate) use entries::secrets;
pub use meant::{LabelResolver, NoResolver};
pub use checks::{check_actions, check_typing_into_unreadable, clean_check};
use actions::{commit_of, kind_of, place_on_screen};
pub use schema::{reply_schema, reply_schema_for, reply_schema_full, reply_schema_with};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::action::{Action, Commit, Kind, Point, Target};
use crate::anchor;
use crate::check::Check;
use crate::ledger::PRIVATE;
use crate::observe::Viewport;
use crate::page::{PageMap, PageNode};
use crate::run::{Status, StopInfo};

/// The name the reply schema is sent under.
pub const REPLY_SCHEMA_NAME: &str = "step";
/// The most characters the model's memo may hold.
pub const MAX_MEMO_CHARS: usize = crate::TEXT_CHARS;

// Limits on what one step may ask for.
const MAX_TYPE_CHARS: usize = crate::TEXT_CHARS;
const MAX_KEY_TOKENS: usize = 12;
/// The most points a drag's path may have: a long stroke is many close points.
const MAX_PATH_POINTS: usize = 400;
const MIN_WAIT_MS: u64 = 100;
const MAX_WAIT_MS: u64 = 30_000;
/// The longest address the model may go to.
const MAX_URL_CHARS: usize = crate::TEXT_CHARS;
/// The longest a search's query is: a search engine takes no more than a few words to heart.
const MAX_SEARCH_CHARS: usize = crate::TEXT_CHARS;
/// The most pages one read_pages opens out of sight.
pub const MAX_READ_PAGES: usize = 40;
const MAX_SCROLL_PAGES: f64 = 3.0;
const MAX_CHECK_CHARS: usize = crate::TEXT_CHARS;
const MAX_LABEL_CHARS: usize = crate::TEXT_CHARS;
/// The longest question for the CAPTCHA model: a sentence or two about what the picture shows.
const MAX_CAPTCHA_QUESTION_CHARS: usize = 1000;
const DEFAULT_WAIT_MS: u64 = 1000;
/// Said of `ledger::PRIVATE` written where the value it stands for is to be typed.
const NOT_KEPT: &str = "[private] only stands for a value your history does not keep: give the value itself";

/// What the model answers at each step.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reply {
    /// What the model sees on the screen, in a sentence or two: it reads before it decides.
    #[serde(default)]
    pub observation: String,
    /// The model's notes to itself for the rest of the run. `None` leaves the notes as they were.
    #[serde(default)]
    pub memo: Option<String>,
    pub status: Status,
    /// One line for the person: what the model is doing, or why it stopped.
    #[serde(default)]
    pub message: String,
    /// With "done": what on the screen shows the task done, in the model's words, for the
    /// checker to look for. `None` when the model gave none.
    #[serde(default)]
    pub proof: Option<String>,
    /// With "done" (or with a stop, for what was found so far): the answer to what the task
    /// asks, in words read from the page: the figure, the name, the count, the conclusion. For
    /// a task that asks for a state rather than a fact, what was done and what the page shows.
    #[serde(default)]
    pub answer: Option<String>,
    /// With a status that ends the run: the lines of the map (or the words on the screen) the
    /// answer, or the new state, was read from, quoted as they stand. The harness looks them up
    /// in the map: a figure the page does not hold is a figure the model made up.
    #[serde(default)]
    pub source: Option<Vec<RawSource>>,
    /// With a status that ends the run: what a run on this site should know next time, one to
    /// three lines: the address of the page that answered, a control that mattered, a trap.
    #[serde(default)]
    pub learned: Option<Vec<String>>,
    /// Why the run ends for the person, when it does.
    #[serde(default)]
    pub stop: Option<StopInfo>,
    /// A question for the person; `None` when there is none this step. A question for a detail of
    /// theirs that a form needs says what it is (`Asking::about`), and the run waits for the answer
    /// before it leaves the page; any other the run goes on without.
    #[serde(default)]
    pub question: Option<Asking>,
    /// The facts and choices the model took for the person on this step without being told, one
    /// line each; `None` when it took none.
    #[serde(default)]
    pub assumed: Option<Vec<String>>,
    /// Optional attribution for vault memories that actually informed this reply.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory_uses: Option<Vec<serde_json::Value>>,
    /// For a task with milestones: what became of the one in progress on this step; `None` when nothing did.
    #[serde(default)]
    pub milestone: Option<MilestoneReport>,
    /// The screens of a survey the model will not need to come back to; `None` when the look is
    /// not a survey.
    #[serde(default)]
    pub settled: Option<Vec<u32>>,
    /// Every question of the form as the model reads it on a survey, with where it is and whether
    /// it is answered; `None` when the look is not a survey.
    #[serde(default)]
    pub fields: Option<Vec<RawField>>,
    /// The actions as written; `check_actions` turns them into ones the browser can run.
    #[serde(default)]
    pub actions: Vec<RawAction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<crate::tools::ToolChoice>,
    /// Calls whose answers do not depend on each other, asked for together (`tools::MAX_TOOL_CALLS`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<crate::tools::ToolChoice>>,
}

/// A question for the person, as the model writes it (`Reply::question`). For a detail of theirs that a
/// form needs and that must not be made up (a number to reach them by, an identity or licence number):
/// what their details call it, which is the name the answer is kept under for later runs; the answers
/// the page offers, when it offers a list; and whether it is kept private, so that the model never reads
/// it. For a choice the run goes on without: the few answers worth offering, one of them recommended, and
/// why. A question written as a sentence alone is read too, and answers written as plain strings.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Asking {
    pub text: String,
    pub why: Option<String>,
    pub about: Option<String>,
    pub options: Option<Vec<crate::run::Choice>>,
    pub private: Option<bool>,
}

impl<'de> Deserialize<'de> for Asking {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Written {
            Sentence(String),
            Whole {
                #[serde(default)]
                text: String,
                #[serde(default)]
                why: Option<String>,
                #[serde(default)]
                about: Option<String>,
                #[serde(default)]
                options: Option<Vec<crate::run::Choice>>,
                #[serde(default)]
                private: Option<bool>,
            },
        }
        Ok(match Written::deserialize(deserializer)? {
            Written::Sentence(text) => Asking { text, ..Default::default() },
            Written::Whole { text, why, about, options, private } => Asking { text, why, about, options, private },
        })
    }
}

/// What became of the milestone in progress, as the model writes it (`Reply::milestone`): "done" or "failed", and one
/// sentence of what it found or did. A status the model wrote otherwise is read as nothing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MilestoneReport {
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub result: String,
}

impl MilestoneReport {
    /// Whether the milestone was reached: `Some(true)` for done, `Some(false)` for failed.
    pub fn reached(&self) -> Option<bool> {
        match self.status.trim() {
            "done" => Some(true),
            "failed" => Some(false),
            _ => None,
        }
    }
}

/// One line the answer was read from: the line's number on the map, when it has one, and its
/// words as the model quotes them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RawSource {
    #[serde(default)]
    pub node: Option<u32>,
    #[serde(default)]
    pub text: String,
}

/// One question of the form as the model reads it: its label, where it is on the survey, and its
/// state (`filled`, `empty`, `optional`, `needs_person`).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RawField {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub screen: Option<u32>,
    #[serde(default)]
    pub y: Option<f64>,
    #[serde(default)]
    pub state: String,
}

/// One action as the model wrote it: every field optional, checked before it becomes an
/// [`Action`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RawAction {
    #[serde(default)]
    pub kind: String,
    /// The survey screen the point is measured on, from 1.
    #[serde(default)]
    pub screen: Option<u32>,
    #[serde(default)]
    pub x: Option<f64>,
    #[serde(default)]
    pub y: Option<f64>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub secret: Option<bool>,
    /// The key of the vault entry to type instead of `text`.
    #[serde(default)]
    pub vault: Option<String>,
    /// The id of the saved answer to read, for a recall.
    #[serde(default)]
    pub key: Option<String>,
    /// What to ask the CAPTCHA model about the picture, for a captcha action.
    #[serde(default)]
    pub question: Option<String>,
    /// The name of the skill to read, for a skill, or of the picture to keep, for a capture.
    #[serde(default)]
    pub name: Option<String>,
    /// Whether a picture kept of the page holds the whole of it, for a capture.
    #[serde(default)]
    pub whole: Option<bool>,
    /// What a mail_code takes from the e-mail: "code" or "link".
    #[serde(default)]
    pub want: Option<String>,
    #[serde(default)]
    pub keys: Option<String>,
    #[serde(default)]
    pub dx: Option<f64>,
    #[serde(default)]
    pub dy: Option<f64>,
    #[serde(default)]
    pub ms: Option<u64>,
    #[serde(default)]
    pub resource: Option<String>,
    #[serde(default)]
    pub check: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
    /// For a click named by its label alone: the part of the page the control is in, as the map names
    /// the parts (`in "Work Experience 2"`).
    #[serde(default, rename = "in")]
    pub within: Option<String>,
    #[serde(default)]
    pub commit: Option<String>,
    /// Keys held during a click or a drag: "Shift", "Meta+Shift".
    #[serde(default)]
    pub modifiers: Option<String>,
    /// A drag's points, in order.
    #[serde(default)]
    pub path: Option<Vec<RawPoint>>,
    /// Where to go, for a navigate.
    #[serde(default)]
    pub url: Option<String>,
    /// The option to choose in a native dropdown, as its text.
    #[serde(default)]
    pub option: Option<String>,
    /// The node of the page map to act on, by its number, in DOM mode.
    #[serde(default, deserialize_with = "entries::number")]
    pub target: Option<u32>,
    /// The pages to read out of sight, for a read_pages.
    #[serde(default)]
    pub urls: Option<Vec<String>>,
    /// Columns to extract in parallel, with a leading ~ for derived columns.
    #[serde(default)]
    pub extract: Option<Vec<String>>,
    /// What a search asks the web search for.
    #[serde(default)]
    pub query: Option<String>,
    /// Where to scroll to, in page pixels from the top, in DOM mode.
    #[serde(default)]
    pub to: Option<f64>,
    /// The number of a tab of the run, for switch_tab, close_tab and park_tab.
    #[serde(default)]
    pub tab: Option<u32>,
    /// For a new_tab: true leaves the tab loading while the run stays where it is.
    #[serde(default)]
    pub background: Option<bool>,
    #[serde(default)]
    pub table: Option<Vec<Vec<String>>>,
    #[serde(default)]
    pub replace: Option<bool>,
    /// For a paste: the words now on the page that its text takes the place of.
    #[serde(default)]
    pub find: Option<String>,
    /// For a reload: true skips the cache.
    #[serde(default)]
    pub hard: Option<bool>,
    /// For a find: true moves to the next match.
    #[serde(default)]
    pub next: Option<bool>,
    /// For an eval: the https origin whose login the script uses.
    #[serde(default)]
    pub origin: Option<String>,
    /// For an eval: the script.
    #[serde(default)]
    pub source: Option<String>,
    /// For a fill: the controls, each with what it is to hold.
    #[serde(default, alias = "fields", alias = "values", alias = "items", deserialize_with = "entries::read", skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<RawEntry>,
    /// For a fill of one control, written without a list: what it is to hold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
}

/// A point of a drag's path as the model writes it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RawPoint {
    #[serde(default)]
    pub x: Option<f64>,
    #[serde(default)]
    pub y: Option<f64>,
}

/// Reads the model's answer. The answer may carry text before the JSON; it is skipped.
pub fn parse_reply(content: &str) -> Result<Reply, String> {
    parse_json(content)
}

/// Reads a JSON object of any shape from a model's answer, past any text before it.
pub fn parse_json<T: serde::de::DeserializeOwned>(content: &str) -> Result<T, String> {
    let content = content.trim();
    if content.is_empty() {
        return Err("the model sent an empty answer".to_string());
    }
    let content = match content.find('{') {
        Some(start) => &content[start..],
        None => return Err("the model's answer holds no JSON object".to_string()),
    };
    // The object, and nothing it is followed by: a model asked for JSON in words, not by a
    // schema, may close a code fence or add a citation after it.
    match serde_json::Deserializer::from_str(content).into_iter::<T>().next() {
        Some(Ok(value)) => Ok(value),
        Some(Err(e)) => Err(format!("the model's answer is not the requested JSON: {e}")),
        None => Err("the model's answer holds no JSON object".to_string()),
    }
}

/// The first JSON object of a model's answer, as the model wrote it, and nothing before or after it: what `parse_json`
/// reads and what the run acts on. A model may repeat the object, close a code fence, or add a stray tag after it; the
/// run takes the first object and the history must keep that and no more, or the model reads its own debris back as
/// the way it answers and writes more of it. An answer with no object that reads is given back as it is.
pub fn first_json_object(content: &str) -> &str {
    let content = content.trim();
    let Some(start) = content.find('{') else { return content };
    let object = &content[start..];
    let mut values = serde_json::Deserializer::from_str(object).into_iter::<serde::de::IgnoredAny>();
    match values.next() {
        Some(Ok(_)) => &object[..values.byte_offset()],
        _ => content,
    }
}

/// The model's notes once it wrote `memo`: what follows a "+" is added to them, any other text takes their place. Models wrote all of
/// them anew at every step, more than half of it word for word as it stood: a third of all they wrote (2,600 saved answers, 2026-12-24).
pub fn noted(notes: &str, memo: &str) -> String {
    let memo = memo.trim();
    let Some(new) = memo.strip_prefix('+') else { return clip_text(memo, MAX_MEMO_CHARS) };
    // A mark before each line is one as well; the "+" of a telephone number is not.
    let bare = |line: &'_ str| line.strip_prefix('+').filter(|rest| !rest.starts_with(|c: char| c.is_ascii_digit())).map_or(line, str::trim).to_string();
    let new: Vec<String> = new.lines().map(|line| bare(line.trim())).filter(|line| !line.is_empty()).collect();
    // A line that is told again, with more after it or without, stands once.
    let held = notes.lines().map(str::trim_end).filter(|held| !held.is_empty() && !new.iter().any(|line| line.contains(held.trim())));
    let all: Vec<&str> = held.chain(new.iter().map(String::as_str)).collect();
    clip_text(&all.join("\n"), MAX_MEMO_CHARS)
}

/// The first `max_chars` characters of the text.
pub fn clip_text(text: &str, max_chars: usize) -> String {
    match text.char_indices().nth(max_chars) {
        Some((end, _)) => text[..end].to_string(),
        None => text.to_string(),
    }
}

#[cfg(test)]
mod tests;
