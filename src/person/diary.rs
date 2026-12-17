//! The person's diary (the app's docs/diary-memory-keys.md §4): the orders they gave the agent, in their own words,
//! and a summary of each day that a model writes (`summary`). Only orders are kept: what the person typed to begin a
//! task or sent to a run at work (`mission::intend` says which, `Effects::order`), never the agent's words, a page, an
//! answer to the agent's question or a button. What looks like a secret is taken out before anything is kept
//! (`learn::redact`, and the values a platform hands in `Secrets`).
//!
//! The diary is one file in the profile's folder (`diary.json`), read, changed and written under the lock beside it
//! (`kept`), so that two windows of one profile never write over each other's orders.

mod summary;
#[cfg(test)]
mod tests;

pub use summary::{PROMPT as SUMMARY_PROMPT, SCHEMA_NAME, SUMMARY_LINES, material, summarize_due, write as write_summary};

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::model::clip_text;
use crate::secrets::Secrets;

/// The diary's file in the profile's folder.
pub const FILE: &str = "diary.json";
/// The most characters of one order kept.
pub const ORDER_CHARS: usize = 4_000;
/// The most orders one day keeps: a day that has them keeps its first ones.
pub const DAY_ORDERS: usize = 1_000;

/// Where an order was given.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum View {
    /// The agent panel beside the page.
    #[default]
    Panel,
    FullAgent,
    Phone,
}

/// One order, as the person gave it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Order {
    /// When, in milliseconds since 1970.
    pub at_ms: u64,
    /// The time of day on the person's clock: `09:41`.
    pub time: String,
    #[serde(default)]
    pub view: View,
    /// The mission it was given in, for a view that opens it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub mission: String,
    /// The person's words, with what looks like a secret taken out.
    pub text: String,
}

/// What a model wrote of a day.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Summary {
    pub text: String,
    /// How many of the day's orders it was written from: the first ones.
    pub orders: usize,
    pub made_ms: u64,
}

/// One day of the diary.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Day {
    /// `2026-12-17`, on the person's clock.
    pub day: String,
    #[serde(default)]
    pub orders: Vec<Order>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<Summary>,
}

impl Day {
    /// Whether the day has orders its summary was not written from.
    pub fn stale(&self) -> bool {
        self.summary.as_ref().map_or(0, |summary| summary.orders) < self.orders.len()
    }
}

/// The diary as its file holds it: the days, oldest first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Diary {
    #[serde(default)]
    pub days: Vec<Day>,
}

/// An order for the diary to keep, as a platform hands it.
#[derive(Clone, Copy, Debug)]
pub struct NewOrder<'a> {
    /// The person's words, as the intent carried them (`Effects::order`).
    pub text: &'a str,
    pub view: View,
    pub mission: &'a str,
    /// When it was given, on the person's clock (`tools::clock::local_now`): its day is the person's.
    pub at: OffsetDateTime,
}

impl Diary {
    pub fn day(&self, day: &str) -> Option<&Day> {
        self.days.iter().find(|known| known.day == day)
    }

    /// The days whose summary is due on `today`: every earlier day with orders its summary was not written from, and
    /// today as well when `with_today` (the person opened the diary).
    pub fn due(&self, today: &str, with_today: bool) -> Vec<String> {
        self.days
            .iter()
            .filter(|day| day.stale() && (day.day.as_str() < today || (with_today && day.day == today)))
            .map(|day| day.day.clone())
            .collect()
    }

    /// Adds `order` on `day`, keeping the days in order. False when the day already holds `DAY_ORDERS`.
    fn add(&mut self, day: String, order: Order) -> bool {
        let at = match self.days.binary_search_by(|known| known.day.as_str().cmp(&day)) {
            Ok(at) => at,
            Err(at) => {
                self.days.insert(at, Day { day, orders: Vec::new(), summary: None });
                at
            }
        };
        if self.days[at].orders.len() >= DAY_ORDERS {
            return false;
        }
        self.days[at].orders.push(order);
        true
    }
}

/// The diary's file in `folder`.
pub fn path(folder: &Path) -> PathBuf {
    folder.join(FILE)
}

/// The diary kept in `folder`. A missing file is an empty diary, and so is one that cannot be read, which says so.
pub fn load(folder: &Path) -> Diary {
    let file = path(folder);
    let Ok(text) = std::fs::read_to_string(&file) else {
        return Diary::default();
    };
    serde_json::from_str(&text).unwrap_or_else(|why| {
        eprintln!("The diary {} could not be read, and is taken as empty: {why}", file.display());
        Diary::default()
    })
}

/// Writes the diary whole, through a temporary file beside it.
fn save(folder: &Path, diary: &Diary) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|e| format!("make {}: {e}", folder.display()))?;
    let file = path(folder);
    let text = serde_json::to_string_pretty(diary).map_err(|e| format!("encode the diary: {e}"))?;
    let temporary = crate::kept::temporary(&file);
    std::fs::write(&temporary, text).map_err(|e| format!("write {}: {e}", temporary.display()))?;
    std::fs::rename(&temporary, &file).map_err(|e| format!("replace {}: {e}", file.display()))
}

/// The person's words as the diary keeps them: trimmed and clipped, with every value `secrets` holds and whatever
/// looks like a card or identity number or a key taken out.
pub fn clean(text: &str, secrets: &Secrets) -> String {
    let text = crate::learn::redact(&secrets.scrub_text(text.trim()));
    clip_text(text.trim(), ORDER_CHARS)
}

/// Keeps an order in the diary in `folder`, under the lock beside its file. The order as kept; none when its words
/// are empty once cleaned, or its day is full.
pub fn record(folder: &Path, order: NewOrder<'_>, secrets: &Secrets) -> Result<Option<Order>, String> {
    let text = clean(order.text, secrets);
    if text.is_empty() {
        return Ok(None);
    }
    let kept = Order {
        at_ms: millis(order.at),
        time: format!("{:02}:{:02}", order.at.hour(), order.at.minute()),
        view: order.view,
        mission: order.mission.trim().to_string(),
        text,
    };
    let _held = crate::kept::lock(&path(folder)).ok();
    let mut diary = load(folder);
    if !diary.add(day_of(order.at), kept.clone()) {
        return Ok(None);
    }
    save(folder, &diary)?;
    Ok(Some(kept))
}

/// Takes a day out of the diary in `folder`, with its orders and its summary.
pub fn delete_day(folder: &Path, day: &str) -> Result<(), String> {
    let _held = crate::kept::lock(&path(folder)).ok();
    let mut diary = load(folder);
    let before = diary.days.len();
    diary.days.retain(|known| known.day != day);
    if diary.days.len() == before {
        return Ok(());
    }
    save(folder, &diary)
}

/// Keeps the summary of `day` in the diary in `folder`. False when the day is no longer there (it was deleted while
/// the summary was written), and then nothing is kept.
pub fn keep_summary(folder: &Path, day: &str, summary: Summary) -> Result<bool, String> {
    let _held = crate::kept::lock(&path(folder)).ok();
    let mut diary = load(folder);
    let Some(known) = diary.days.iter_mut().find(|known| known.day == day) else {
        return Ok(false);
    };
    known.summary = Some(Summary { orders: summary.orders.min(known.orders.len()), ..summary });
    save(folder, &diary)?;
    Ok(true)
}

/// The day of a moment on the person's clock: `2026-12-17`.
pub fn day_of(at: OffsetDateTime) -> String {
    format!("{:04}-{:02}-{:02}", at.year(), u8::from(at.month()), at.day())
}

/// A moment in milliseconds since 1970.
pub fn millis(at: OffsetDateTime) -> u64 {
    u64::try_from(at.unix_timestamp_nanos() / 1_000_000).unwrap_or(0)
}
