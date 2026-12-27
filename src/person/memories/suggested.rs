//! What the writer found in the person's words, waiting for their yes (the app's docs/agent-asks.md §6): the writer's
//! changes are tried on a copy of the Memory Vault under its guards, and what holds is suggested, not made. Only what the
//! person asked for in so many words is done at once (`asked`). A suggestion waits thirty days, in the Memory Vault's file.
//! With a yes it is made, under the same guards as before; what the person wrote in its place goes through the checks of a
//! memory written in Settings and is theirs. With a no nothing stays of it but a hash (`declined`), and the same sentence
//! is not suggested again.

mod asked;
mod declined;
#[cfg(test)]
mod tests;

use std::path::Path;

use serde::{Deserialize, Deserializer, Serialize};

use self::declined::Key;
use super::writer::{self, How, Remembered, Said};
use super::{By, Keeping, Kind, Memories, Refusal, SOURCE_CHARS, Source, change, load, new_id, normalized};
use crate::learn::REDACTED;
use crate::model::clip_text;
use crate::ports::{Decider, Model};

/// How long a suggestion waits for the person.
pub const DAYS: u64 = 30;
/// The most suggestions that wait; the oldest go first.
const MAX_WAITING: usize = 100;
/// The most hashes of what was turned down that are kept; the oldest go first.
const MAX_DECLINED: usize = 1_000;
/// After how many times "Not now" in a row the person is offered to stop being asked.
const TURNED_DOWN: u32 = 3;

/// What a suggestion would do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    /// Keep something new.
    #[default]
    Add,
    /// Change the words of a memory.
    Update,
    /// Forget a memory.
    Remove,
}

/// One change that waits for the person's yes, as the file holds it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Suggestion {
    /// `s-` and eight hex digits.
    pub id: String,
    pub op: Op,
    /// The memory it changes or forgets; empty for a new one.
    #[serde(default)]
    pub of: String,
    #[serde(default)]
    pub kind: Kind,
    /// The sentence as it would be kept, or the one to forget.
    pub text: String,
    /// The one site it is about; empty when it holds everywhere.
    #[serde(default)]
    pub site: String,
    /// The person's words it comes from, cut short.
    #[serde(default)]
    pub words: String,
    /// The mission it was said in.
    #[serde(default)]
    pub chat: String,
    #[serde(default)]
    pub at_ms: u64,
}

/// A suggestion beside the words that its memory has now (empty for a new one).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Waiting {
    pub suggestion: Suggestion,
    pub old: String,
}

/// The run whose words are read: what was said in it, in which mission, and when.
#[derive(Clone, Copy, Debug)]
pub struct Run<'a> {
    pub said: &'a [Said],
    pub chat: &'a str,
    pub today: &'a str,
    pub now_ms: u64,
}

/// What a run came to when the person is asked first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Weighed {
    /// What they asked for in so many words, done.
    pub done: Vec<Remembered>,
    pub suggested: Vec<Waiting>,
    /// Something was left out because it looks like a secret: that belongs in the Key Vault.
    pub secret: bool,
    /// Something was left out because the Memory Vault holds as many memories as it can.
    pub full: bool,
    /// They turned suggestions down so many times in a row that they are offered to stop them.
    pub stop: bool,
}

/// The person's word on a suggestion.
enum Word<'a> {
    /// A yes, with the words they wrote in its place when they changed it.
    Yes { theirs: Option<&'a str> },
    /// A no, with the key its sentence is hashed with.
    No { key: Option<&'a Key> },
}

/// Why the person's word on a suggestion came to nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotKept {
    /// It waits no more: it was answered in another window, it is too old, or its memory is gone or was edited since.
    Gone,
    /// The Memory Vault does not take the words, and the suggestion still waits.
    Refused(Refusal),
    /// The file could not be changed.
    File(String),
}

impl NotKept {
    /// What the person is told, in words that a platform puts into their language: those of the same refusals in Settings.
    pub fn note(&self) -> &'static str {
        match self {
            NotKept::Refused(Refusal::Secret) => "That looks like a password, a code or a card or account number. Keep it in the Key Vault instead.",
            NotKept::Refused(Refusal::Same(_)) => "The Memory Vault already holds that.",
            NotKept::Refused(Refusal::Full) => "The Memory Vault is full. Delete a memory first.",
            NotKept::Refused(Refusal::Empty) => "Write what to remember.",
            NotKept::Gone | NotKept::Refused(Refusal::Unknown | Refusal::Pinned) => "That is no longer waiting for your answer.",
            NotKept::File(_) => "The Memory Vault could not be changed.",
        }
    }
}

impl Suggestion {
    /// A change the writer's guards let through on the copy `tried` of `memories`.
    fn of(change: Remembered, memories: &Memories, tried: &Memories, run: &Run<'_>) -> Suggestion {
        let site = tried.get(&change.id).map(|memory| memory.site.clone()).unwrap_or_default();
        let words = clip_text(writer::own_words(run.said).trim(), SOURCE_CHARS);
        let (op, of, text) = match change.how {
            How::Added => (Op::Add, String::new(), change.text),
            How::Updated => (Op::Update, change.id, change.text),
            How::Removed => (Op::Remove, change.id.clone(), memories.get(&change.id).map_or(change.text, |memory| memory.text.clone())),
        };
        Suggestion { id: String::new(), op, of, kind: change.kind, text, site, words, chat: run.chat.to_string(), at_ms: run.now_ms }
    }

    /// Whether the memories still leave room for it: nothing says the same yet, and what it changes is there and is not one
    /// that the person wrote or edited.
    fn holds(&self, memories: &Memories) -> bool {
        (self.op == Op::Add || self.reaches(memories)) && (self.op == Op::Remove || memories.same(&self.text, None).is_none())
    }

    fn reaches(&self, memories: &Memories) -> bool {
        memories.get(&self.of).is_some_and(|memory| !memory.pinned)
    }

    fn is_old(&self, now_ms: u64) -> bool {
        now_ms.saturating_sub(self.at_ms) >= DAYS * 24 * 60 * 60 * 1_000
    }

    /// Whether `other` would do the same.
    fn is_same(&self, other: &Suggestion) -> bool {
        self.op == other.op && self.of == other.of && normalized(&self.text) == normalized(&other.text)
    }

    /// Does it: as it was suggested, which the writer may change again later, or with the words the person wrote in its
    /// place, which are theirs.
    fn make(&self, memories: &mut Memories, theirs: Option<&str>, today: &str, now_ms: u64) -> Result<Remembered, Refusal> {
        let (text, by) = match theirs.filter(|text| text.trim() != self.text) {
            Some(text) => (text, By::Person),
            None => (self.text.as_str(), By::Ai),
        };
        match self.op {
            Op::Add => {
                let source = Source { by, day: today.to_string(), words: self.words.clone() };
                let id = memories.add(self.kind, text, &self.site, source, now_ms)?;
                Ok(writer::as_kept(memories, How::Added, id))
            }
            Op::Update => {
                memories.update(&self.of, Some(self.kind), text, by, today, now_ms)?;
                Ok(writer::as_kept(memories, How::Updated, self.of.clone()))
            }
            Op::Remove => {
                let gone = memories.remove(&self.of, By::Ai)?;
                Ok(Remembered { how: How::Removed, id: gone.id, kind: gone.kind, text: gone.text })
            }
        }
    }
}

impl Memories {
    /// What waits for the person's yes at `now_ms`, the newest first.
    pub fn waiting(&self, now_ms: u64) -> Vec<Waiting> {
        let mut waiting: Vec<Waiting> =
            self.suggested.iter().filter(|one| !one.is_old(now_ms) && one.holds(self)).map(|one| self.beside(one)).collect();
        waiting.sort_by_key(|one| std::cmp::Reverse(one.suggestion.at_ms));
        waiting
    }

    /// A suggestion beside the words its memory has now.
    fn beside(&self, suggestion: &Suggestion) -> Waiting {
        let old = self.get(&suggestion.of).map(|memory| memory.text.clone()).unwrap_or_default();
        Waiting { suggestion: suggestion.clone(), old }
    }

    /// Lets go of what waited too long, and of what came to nothing meanwhile.
    fn tidy(&mut self, now_ms: u64) {
        let waiting = std::mem::take(&mut self.suggested);
        self.suggested = waiting.into_iter().filter(|one| !one.is_old(now_ms) && one.holds(self)).collect();
    }

    /// Has `new` wait: its id. What waits already waits on, with the words and the chat it was last said in; and of two
    /// changes to one memory the later one waits, since it is the person's last word on it.
    fn suggest(&mut self, new: Suggestion) -> String {
        if let Some(same) = self.suggested.iter_mut().find(|one| one.is_same(&new)) {
            *same = Suggestion { id: same.id.clone(), ..new };
            return same.id.clone();
        }
        if new.op != Op::Add {
            self.suggested.retain(|one| one.of != new.of);
        }
        let id = new_id("s-", |id| self.suggested.iter().any(|one| one.id == id));
        self.suggested.push(Suggestion { id: id.clone(), ..new });
        while self.suggested.len() > MAX_WAITING {
            self.suggested.remove(0);
        }
        id
    }

    /// Lets go of a suggestion the person turned down, keeping only the hash of its sentence. A window with several counts
    /// once, with the last of them.
    fn turn_down(&mut self, suggestion: &Suggestion, key: Option<&Key>) {
        self.suggested.retain(|one| one.id != suggestion.id);
        if let Some(hash) = key.map(|key| key.hash(suggestion.op, &suggestion.text)) {
            self.declined.retain(|one| *one != hash);
            self.declined.push(hash);
            let past = self.declined.len().saturating_sub(MAX_DECLINED);
            self.declined.drain(..past);
        }
        if !self.suggested.iter().any(|one| one.chat == suggestion.chat && one.at_ms == suggestion.at_ms) {
            self.turned_down = self.turned_down.saturating_add(1);
        }
    }

    /// Carries out the person's word on the suggestion `id`: the suggestion as it was.
    fn answer(&mut self, id: &str, word: Word<'_>, today: &str, now_ms: u64) -> Result<Suggestion, NotKept> {
        let found = self.suggested.iter().find(|one| one.id == id.trim() && !one.is_old(now_ms)).cloned();
        let suggestion = found.ok_or(NotKept::Gone)?;
        match word {
            Word::Yes { .. } if suggestion.op != Op::Add && !suggestion.reaches(self) => {
                self.suggested.retain(|one| one.id != suggestion.id);
                return Err(NotKept::Gone);
            }
            Word::Yes { theirs } => {
                suggestion.make(self, theirs, today, now_ms).map_err(NotKept::Refused)?;
                self.suggested.retain(|one| one.id != suggestion.id);
                self.turned_down = 0;
            }
            Word::No { key } => self.turn_down(&suggestion, key),
        }
        self.settle();
        self.tidy(now_ms);
        Ok(suggestion)
    }
}

/// Has `model` find what a run leaves to remember, and suggests it. What the person asked for in so many words is done at
/// once, which `decider` judges, and only when there is something to suggest. Both are asked outside the lock, and what
/// they say is carried out on the file as it is then.
pub fn weigh(folder: &Path, model: &dyn Model, decider: &dyn Decider, run: &Run<'_>) -> Result<Weighed, String> {
    let memories = load(folder);
    let proposed = writer::ask(model, &memories.memories, run.said, run.today).map_err(|why| why.message)?;
    if proposed.is_empty() {
        return Ok(Weighed::default());
    }
    let mut tried = memories.clone();
    let outcome = writer::apply(&mut tried, proposed, &writer::own_words(run.said), run.today, run.now_ms);
    let mut weighed = Weighed { secret: outcome.secret_left_out, full: outcome.full, ..Weighed::default() };
    let mut found: Vec<Waiting> =
        outcome.changes.into_iter().map(|change| memories.beside(&Suggestion::of(change, &memories, &tried, run))).collect();
    // What the person said is read with its secrets taken out: a sentence with such a gap was made from one.
    let before = found.len();
    found.retain(|one| one.suggestion.op == Op::Remove || !one.suggestion.text.contains(REDACTED));
    weighed.secret |= found.len() < before;
    found.retain(|one| one.suggestion.holds(&memories));
    if found.is_empty() {
        return Ok(weighed);
    }
    let asked = asked::asked_for(decider, run.said, &found);
    change(folder, |memories| carry_out(memories, folder, found, &asked, run, &mut weighed))?;
    Ok(weighed)
}

/// Does what the person asked for, and has the rest wait, on the Memory Vault as it is now.
fn carry_out(memories: &mut Memories, folder: &Path, found: Vec<Waiting>, asked: &[bool], run: &Run<'_>, weighed: &mut Weighed) {
    // They may have chosen to keep nothing new while the models were asked.
    if memories.keeping() == Keeping::Off {
        *weighed = Weighed::default();
        return;
    }
    let key = Key::kept(folder);
    let mut waiting = Vec::new();
    for (Waiting { suggestion, .. }, asked) in found.into_iter().zip(asked) {
        let hash = key.as_ref().map(|key| key.hash(suggestion.op, &suggestion.text));
        let declined = hash.is_some_and(|hash| {
            // Who asks for it now has changed their mind.
            if *asked {
                memories.declined.retain(|one| *one != hash);
            }
            memories.declined.contains(&hash)
        });
        if *asked {
            match suggestion.make(memories, None, run.today, run.now_ms) {
                Ok(done) => weighed.done.push(done),
                Err(Refusal::Full) => weighed.full = true,
                Err(_) => {}
            }
        } else if !declined && suggestion.holds(memories) {
            waiting.push(memories.suggest(suggestion));
        }
    }
    memories.settle();
    memories.tidy(run.now_ms);
    let still = memories.suggested.iter().filter(|one| waiting.contains(&one.id));
    weighed.suggested = still.map(|one| memories.beside(one)).collect();
    weighed.stop = !weighed.suggested.is_empty() && memories.turned_down >= TURNED_DOWN;
}

/// The person's word on the suggestion `id`, in whichever view: with a yes (`keep`) it is made, with their own words when
/// they changed it (`text`). The suggestion that was answered.
pub fn answer(folder: &Path, id: &str, keep: bool, text: Option<&str>, today: &str, now_ms: u64) -> Result<Suggestion, NotKept> {
    let answered = change(folder, |memories| {
        if keep {
            return memories.answer(id, Word::Yes { theirs: text }, today, now_ms);
        }
        memories.answer(id, Word::No { key: key_of(folder).as_ref() }, today, now_ms)
    });
    answered.map_err(NotKept::File)?
}

/// The person wants no more suggestions: nothing new is kept from now on, and those of the window they said it in
/// (`shown`) are turned down.
pub fn stop(folder: &Path, shown: &[String], now_ms: u64) -> Result<(), String> {
    change(folder, |memories| {
        let key = key_of(folder);
        for id in shown {
            // One that waits no more needs no answer.
            let _ = memories.answer(id, Word::No { key: key.as_ref() }, "", now_ms);
        }
        memories.set_keeping(Keeping::Off);
    })
}

/// Lets go of what waited too long, when something did.
pub fn let_go(folder: &Path, now_ms: u64) -> Result<(), String> {
    if load(folder).suggested.iter().any(|one| one.is_old(now_ms)) {
        change(folder, |memories| memories.tidy(now_ms))?;
    }
    Ok(())
}

/// The key to hash what is turned down with. Without one it is turned down all the same, and may be suggested again.
fn key_of(folder: &Path) -> Option<Key> {
    Key::made(folder).map_err(|error| eprintln!("What was turned down for the Memory Vault could not be marked: {error}")).ok()
}

/// The suggestions of a file; one that this Sid cannot read is left out, and costs no memory.
pub(super) fn readable<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<Suggestion>, D::Error> {
    let found = Vec::<serde_json::Value>::deserialize(from)?;
    Ok(found.into_iter().filter_map(|one| serde_json::from_value(one).ok()).collect())
}
