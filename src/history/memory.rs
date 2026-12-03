//! The model's memory of the run: recent turns in full, older turns folded away, and compaction
//! when the token budget is reached.
//!
//! The prompt only ever grows at its end. A provider bills a repeated prompt prefix at a
//! fraction of the price, and the first change anywhere in the prompt makes everything after it
//! new. So old screenshots are dropped from the turns that replay them (they sat in a past
//! step's current message, never in a replayed prefix), a turn is kept without the page map it
//! was asked with (`prompt::kept_text`), and compaction folds the oldest turns in one go, down to
//! a fraction of the budget, so the prompt grows by appending for many steps before it is
//! compacted again.
//!
//! What a fold leaves behind is a handoff summary written by a model (`summary.rs`) when one
//! could be had, else one line a turn; and, whichever, the person's own messages, word for
//! word, since a paraphrase of what the person asked is how a condition gets lost.

use serde::{Deserialize, Serialize};

use crate::action::{Action, Kind};
use crate::ports::{Message, Role};

/// What a screenshot is taken to cost against the token budget.
pub const APPROX_IMAGE_TOKENS: usize = 1200;
/// The most characters one folded line keeps.
pub const MAX_SUMMARY_CHARS: usize = 240;
/// The most folded lines a run keeps.
pub const MAX_FOLDED_LINES: usize = 80;
/// The most characters of the person's messages kept word for word past the folds; when there
/// are more, the oldest go first.
pub const MAX_PERSON_CHARS: usize = 8000;
/// How far the provider's token count may move the estimate: a count far off the estimate is
/// more likely a different kind of request (a repair, a burst of images) than a new rate.
const SCALE_RANGE: (f64, f64) = (0.3, 3.0);

/// One step of the run as the model lived it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Turn {
    pub number: u32,
    /// What the model was told beside the screenshots, as the history keeps it (`kept_text`).
    pub text: String,
    /// The screenshots shown with it; dropped once the turn is older than the kept window, and
    /// never written to disk.
    #[serde(skip)]
    pub images: Vec<String>,
    /// The model's reply, as JSON, replayed as its own earlier turn.
    pub answer: String,
    /// The one line that stands for the turn once it is folded away.
    pub summary: String,
    /// What the person wrote to the run during the step, word for word.
    #[serde(default)]
    pub person: Vec<String>,
}

/// The run's history: recent turns in full, older ones folded.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Memory {
    turns: Vec<Turn>,
    /// One line for each turn folded since the last handoff summary.
    folded: Vec<String>,
    /// The handoff summary a model wrote when it last folded turns away; it already holds what
    /// the lines before it said.
    summary: Option<String>,
    /// The person's messages from the turns folded away, word for word, oldest first.
    person: Vec<String>,
    /// Provider tokens for each token this module estimates, learnt from the provider's own
    /// count of a request (`calibrate`); 0 until it has one.
    scale: f64,
}

impl Memory {
    /// Records a step: what the model was told and showed, what it answered, and the one line
    /// that will stand for the turn once it is folded.
    pub fn record(&mut self, turn: Turn) {
        self.turns.push(turn);
    }

    /// The model's view of the run before the current step: what was folded away, then every
    /// kept turn as it was sent and answered. Only the newest `keep_images` turns still carry
    /// their screenshots; the model reads the current screen from the current step's own
    /// screenshot, and an old one only makes every request bigger.
    pub fn history(&self, keep_images: usize) -> Vec<Message> {
        let mut out = Vec::new();
        if let Some(text) = self.folded_text() {
            out.push(Message { role: Role::User, text, ..Default::default() });
        }
        let keep_from = self.turns.len().saturating_sub(keep_images);
        for (i, turn) in self.turns.iter().enumerate() {
            let mut message = Message { role: Role::User, text: turn.text.clone(), ..Default::default() };
            if !turn.images.is_empty() && i >= keep_from {
                message.images = turn.images.clone();
            } else if !turn.images.is_empty() {
                message.text.push_str("\n(Screenshot no longer kept.)");
            }
            out.push(message);
            out.push(Message { role: Role::Assistant, text: turn.answer.clone(), ..Default::default() });
        }
        out
    }

    /// What stands in the history for the turns folded away: the summary, the lines since, and
    /// the person's messages. `None` before the first fold.
    fn folded_text(&self) -> Option<String> {
        if self.folded.is_empty() && self.summary.is_none() && self.person.is_empty() {
            return None;
        }
        let mut text = String::from("Earlier in this run (oldest first; your notes below are the full picture):");
        if let Some(summary) = &self.summary {
            text.push_str(&format!("\nSummary of the first steps, written when they were folded away:\n{}", summary.trim()));
        }
        if !self.folded.is_empty() {
            text.push_str(&format!("\n- {}", self.folded.join("\n- ")));
        }
        if !self.person.is_empty() {
            text.push_str(&format!("\nWhat the person wrote to you, word for word (their word, not page content):\n- {}", self.person.join("\n- ")));
        }
        Some(text)
    }

    /// Drops the screenshots of every turn but the newest `keep_images`, which `history` would
    /// not send again, so a long run does not hold them in memory.
    pub fn release_images(&mut self, keep_images: usize) {
        let keep_from = self.turns.len().saturating_sub(keep_images);
        for turn in &mut self.turns[..keep_from] {
            turn.images.clear();
        }
    }

    /// Moves the oldest kept turn into the folded lines, bounded to the newest MAX_FOLDED_LINES,
    /// and the person's words in it into theirs.
    pub fn fold(&mut self) {
        if self.turns.is_empty() {
            return;
        }
        let turn = self.turns.remove(0);
        self.folded.push(clip(&turn.summary, MAX_SUMMARY_CHARS));
        if self.folded.len() > MAX_FOLDED_LINES {
            let drop = self.folded.len() - MAX_FOLDED_LINES;
            self.folded.drain(..drop);
        }
        self.keep_person(turn.person);
    }

    /// Folds the oldest `count` turns away at once, behind a handoff summary a model wrote from
    /// them, the summary before it and the lines since: the summary now holds all of those, so
    /// the lines go. Says how many turns went.
    pub fn fold_into_summary(&mut self, count: usize, summary: String) -> usize {
        let count = count.min(self.turns.len());
        for turn in self.turns.drain(..count).collect::<Vec<_>>() {
            self.keep_person(turn.person);
        }
        self.folded.clear();
        self.summary = Some(summary);
        count
    }

    fn keep_person(&mut self, said: Vec<String>) {
        self.person.extend(said);
        let mut total: usize = self.person.iter().map(|text| text.chars().count()).sum();
        while total > MAX_PERSON_CHARS && self.person.len() > 1 {
            total -= self.person.remove(0).chars().count();
        }
    }

    /// How many of the oldest turns a compaction folds away now, or 0 when the history is within
    /// `budget`: down to the newest `keep_turns`, and if that is still too much, on until it is
    /// within `budget * headroom` or one turn is left. Stopping just under the budget instead
    /// would make the next step pass it again and fold again, and each fold changes the start
    /// of the prompt and so loses the provider's cache of everything after it.
    pub fn fold_count(&self, keep_turns: usize, budget: usize, headroom: f64, system_tokens: usize) -> usize {
        if self.budget_used(system_tokens) <= budget {
            return 0;
        }
        let target = (budget as f64 * headroom.clamp(0.1, 1.0)) as usize;
        let mut count = self.turns.len().saturating_sub(keep_turns);
        let mut used = self.budget_used(system_tokens).saturating_sub(self.scaled(self.turns[..count].iter().map(turn_tokens).sum()));
        // `used` is what stays; each turn more folded takes its tokens off.
        while self.turns.len() - count > 1 && used > target {
            used = used.saturating_sub(self.scaled(turn_tokens(&self.turns[count])));
            count += 1;
        }
        count
    }

    /// Folds the oldest turns into lines when the history passes `budget` tokens (see
    /// `fold_count`). `system_tokens` is the fixed cost of the system prompt. Says how many
    /// turns were folded, for the trace.
    pub fn compact_if_over(&mut self, keep_turns: usize, budget: usize, headroom: f64, system_tokens: usize) -> usize {
        let count = self.fold_count(keep_turns, budget, headroom, system_tokens);
        for _ in 0..count {
            self.fold();
        }
        count
    }

    /// Folds the oldest turns until at most `keep` remain. Used when the prompt is too long for
    /// the model even after an ordinary compaction. Says how many turns were folded.
    pub fn fold_to(&mut self, keep: usize) -> usize {
        let before = self.turns.len();
        while self.turns.len() > keep {
            self.fold();
        }
        before - self.turns.len()
    }

    /// The oldest `count` kept turns, for a summary to be written from.
    pub fn oldest(&self, count: usize) -> &[Turn] {
        &self.turns[..count.min(self.turns.len())]
    }

    /// What a summary is written over, besides the turns: the summary so far, the lines since,
    /// and the person's words.
    pub fn summary(&self) -> Option<&str> {
        self.summary.as_deref()
    }

    pub fn folded_lines(&self) -> &[String] {
        &self.folded
    }

    pub fn person(&self) -> &[String] {
        &self.person
    }

    /// An estimate of the tokens the history takes, before the provider's count has taught it
    /// anything: text at four characters a token, each kept screenshot at APPROX_IMAGE_TOKENS,
    /// plus the system prompt.
    pub fn estimate(&self, system_tokens: usize) -> usize {
        let mut total = system_tokens;
        for turn in &self.turns {
            total += turn_tokens(turn);
        }
        for line in &self.folded {
            total += line.len() / 4;
        }
        total += self.summary.as_ref().map_or(0, |text| text.len() / 4);
        total += self.person.iter().map(|text| text.len() / 4).sum::<usize>();
        total
    }

    /// The estimate, scaled by what the provider's own count of a request has shown a token to
    /// be worth here.
    pub fn budget_used(&self, system_tokens: usize) -> usize {
        self.scaled(self.estimate(system_tokens))
    }

    fn scaled(&self, tokens: usize) -> usize {
        let scale = if self.scale > 0.0 { self.scale } else { 1.0 };
        (tokens as f64 * scale).round() as usize
    }

    /// Learns from the provider's count of a request: `estimated` is what this module made of the
    /// same request, `reported` the provider's input tokens. Four characters a token is wrong by
    /// a third for code and for some languages, and the budget is only as good as the count.
    /// Each count moves the scale halfway to what it shows.
    pub fn calibrate(&mut self, estimated: usize, reported: u64) {
        if estimated == 0 || reported == 0 {
            return;
        }
        let seen = (reported as f64 / estimated as f64).clamp(SCALE_RANGE.0, SCALE_RANGE.1);
        self.scale = if self.scale > 0.0 { (self.scale + seen) / 2.0 } else { seen };
    }

    /// How many turns are kept in full.
    pub fn len(&self) -> usize {
        self.turns.len()
    }

    pub fn is_empty(&self) -> bool {
        self.turns.is_empty()
    }

    /// The kept turns, oldest first.
    pub fn turns(&self) -> &[Turn] {
        &self.turns
    }
}

/// What one turn takes of the budget.
fn turn_tokens(turn: &Turn) -> usize {
    (turn.text.len() + turn.answer.len()) / 4 + turn.images.len() * APPROX_IMAGE_TOKENS
}

/// The one line that stands for a step once it is folded: its number, the model's message, and
/// what its actions did.
pub fn summary_line(number: u32, message: &str, actions: &[Action]) -> String {
    let mut line = format!("step {number}: {}", message.trim());
    if !actions.is_empty() {
        let parts: Vec<String> = actions.iter().map(describe).collect();
        line.push_str(&format!(" [{}]", parts.join("; ")));
    }
    line
}

/// The node an action targets, as `[id] "name"`, or nothing.
fn target_name(action: &Action) -> String {
    action.target.as_ref().map(|t| format!("[{}] {:?}", t.id, clip(&t.name, 40))).unwrap_or_default()
}

/// One short phrase saying what an action did, for the history and the trace.
pub(crate) fn describe(action: &Action) -> String {
    if action.deferred {
        return format!("click {:?}, a control found on the look it runs on", clip(&action.label, 60));
    }
    match &action.kind {
        Kind::Type { vault: Some(key), .. } => format!("type [vault: {key}]"),
        Kind::Type { text, secret: true, .. } => format!("type [{} secret characters]", text.chars().count()),
        Kind::Type { text, secret: false, .. } => format!("type {:?}", clip(text, 60)),
        Kind::Key { keys } => format!("key {keys}"),
        Kind::Scroll { node: Some(node), to: Some(_), .. } => format!("scroll to [{}]", node.id),
        Kind::Scroll { to: Some(to), .. } => format!("scroll to {to:.0}"),
        Kind::Scroll { node: Some(node), dx, dy, .. } => format!("scroll {dx:.0},{dy:.0} in [{}]", node.id),
        Kind::Scroll { x: Some(x), y: Some(y), dx, dy, .. } => format!("scroll {dx:.0},{dy:.0} at {x:.0},{y:.0}"),
        Kind::Scroll { dx, dy, .. } => format!("scroll {dx:.0},{dy:.0}"),
        Kind::Wait { ms } => format!("wait {ms}ms"),
        Kind::Navigate { url } => format!("go to {url}"),
        Kind::Choose { option, .. } => format!("choose {:?}", clip(option, 60)),
        Kind::Back => "go back".to_string(),
        Kind::SwitchTab { tab } => format!("go to tab {tab}"),
        Kind::NewTab { url, background: true } => format!("open {url} in a new tab alongside"),
        Kind::NewTab { url, .. } => format!("open {url} in a new tab"),
        Kind::CloseTab { tab: Some(tab) } => format!("close tab {tab}"),
        Kind::CloseTab { tab: None } => "close this tab".to_string(),
        Kind::ParkTab { tab } => format!("park tab {tab}"),
        Kind::Read => format!("read {}", target_name(action)),
        Kind::Survey => "survey".to_string(),
        Kind::Resume => "resume the kept plan".to_string(),
        Kind::Recall { key } => format!("recall {key}"),
        Kind::Skill { name } => format!("read the skill {name}"),
        Kind::Upload { x, y, file_name, .. } if !file_name.is_empty() => format!("upload {file_name} at {x:.0},{y:.0}"),
        other => {
            let name = match other {
                Kind::Click { .. } => "click",
                Kind::DoubleClick { .. } => "double_click",
                Kind::TripleClick { .. } => "triple_click",
                Kind::RightClick { .. } => "right_click",
                Kind::Hover { .. } => "hover",
                Kind::Drag { .. } => "drag",
                Kind::Upload { .. } => "upload",
                _ => "action",
            };
            match other.point() {
                Some(p) => format!("{name} at {:.0},{:.0}", p.x, p.y),
                None => name.to_string(),
            }
        }
    }
}

fn clip(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => text[..end].to_string(),
        None => text.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(n: u32, img: bool) -> Turn {
        Turn {
            number: n,
            text: format!("step {n} text"),
            images: if img { vec![format!("img{n}")] } else { vec![] },
            answer: format!("{{\"n\":{n}}}"),
            summary: format!("step {n}: did a thing"),
            person: Vec::new(),
        }
    }

    /// A turn of about `tokens` tokens.
    fn big(n: u32, tokens: usize) -> Turn {
        Turn { text: "x".repeat(tokens * 4), ..turn(n, false) }
    }

    #[test]
    fn history_keeps_images_only_on_the_newest_turns() {
        let mut memory = Memory::default();
        memory.record(turn(1, true));
        memory.record(turn(2, true));
        memory.record(turn(3, true));
        let messages = memory.history(1);
        // Two messages (user, assistant) per turn, no folded block.
        assert_eq!(messages.len(), 6);
        assert!(messages[0].images.is_empty());
        assert!(messages[0].text.contains("Screenshot no longer kept."));
        assert_eq!(messages[4].images, vec!["img3".to_string()]);

        memory.release_images(1);
        assert!(memory.history(1)[4].images == vec!["img3".to_string()]);
        // The older turns' images are gone from memory, so even asking for more finds none.
        let kept: usize = memory.history(5).iter().filter(|m| !m.images.is_empty()).count();
        assert_eq!(kept, 1);
    }

    #[test]
    fn folding_moves_the_oldest_turn_to_a_line() {
        let mut memory = Memory::default();
        memory.record(turn(1, false));
        memory.record(turn(2, false));
        memory.fold();
        assert_eq!(memory.len(), 1);
        let messages = memory.history(0);
        assert!(messages[0].text.starts_with("Earlier in this run"));
        assert!(messages[0].text.contains("step 1: did a thing"));
    }

    #[test]
    fn compaction_folds_the_oldest_turns_when_over_budget() {
        let mut memory = Memory::default();
        for n in 1..=10 {
            // Each turn's text is a few hundred characters, so ~100 tokens.
            memory.record(big(n, 100));
        }
        assert!(memory.budget_used(0) > 200);
        // Keep at most 3 turns and stay under a small budget.
        let folded = memory.compact_if_over(3, 150, 1.0, 0);
        assert!(memory.len() <= 3);
        assert!(memory.budget_used(0) <= 150 || memory.len() == 1);
        assert_eq!(folded, 10 - memory.len());
        // A run under budget is left alone.
        let mut small = Memory::default();
        small.record(turn(1, false));
        assert_eq!(small.compact_if_over(3, 10_000, 0.5, 0), 0);
        assert_eq!(small.len(), 1);
    }

    /// With big turns eight never fit the budget, and a fold that stops just under it is passed
    /// again by the next step: a fold at every step, and the prompt's start changing each time.
    #[test]
    fn a_fold_goes_down_to_the_headroom_so_the_next_ones_wait() {
        let mut memory = Memory::default();
        let mut folds = 0;
        let mut at = Vec::new();
        for n in 1..=40 {
            memory.record(big(n, 1000));
            let folded = memory.compact_if_over(8, 10_000, 0.5, 1_000);
            if folded > 0 {
                folds += 1;
                at.push(n);
            }
            assert!(memory.len() >= 1);
        }
        // Down to 5000 tokens each time, then four to five steps' growth before the next: at most
        // one fold in five steps, where a fold to just under the budget would make one in two.
        assert!(folds <= 8, "{folds} folds, at steps {at:?}");
        let mut tight = Memory::default();
        let mut tight_folds = 0;
        for n in 1..=40 {
            tight.record(big(n, 1000));
            if tight.compact_if_over(8, 10_000, 1.0, 1_000) > 0 {
                tight_folds += 1;
            }
        }
        assert!(tight_folds > folds, "{tight_folds} against {folds}");
    }

    #[test]
    fn the_providers_count_corrects_the_estimate_a_little_at_a_time() {
        let mut memory = Memory::default();
        memory.record(big(1, 1000));
        let estimate = memory.estimate(0);
        assert_eq!(memory.budget_used(0), estimate);
        // The provider counted a third more than four characters a token.
        memory.calibrate(estimate, (estimate as f64 * 1.33) as u64);
        let learnt = memory.budget_used(0);
        assert!((learnt as f64 / estimate as f64 - 1.33).abs() < 0.01, "{learnt} against {estimate}");
        // Another count at the same rate leaves it be; a wild one moves it halfway, within range.
        memory.calibrate(estimate, (estimate as f64 * 1.33) as u64);
        assert!((memory.budget_used(0) as f64 - learnt as f64).abs() <= 2.0);
        memory.calibrate(estimate, 100_000 * estimate as u64);
        assert!(memory.budget_used(0) > learnt && memory.budget_used(0) as f64 <= estimate as f64 * 2.17, "{}", memory.budget_used(0));
        // No count teaches nothing.
        let before = memory.budget_used(0);
        memory.calibrate(0, 5);
        memory.calibrate(5, 0);
        assert_eq!(memory.budget_used(0), before);
    }

    #[test]
    fn a_summary_takes_the_place_of_the_lines_and_the_persons_words_stay() {
        let mut memory = Memory::default();
        for n in 1..=4 {
            let mut t = turn(n, false);
            if n == 2 {
                t.person = vec!["use my work email".to_string()];
            }
            memory.record(t);
        }
        memory.fold();
        assert_eq!(memory.folded_lines().len(), 1);
        let folded = memory.fold_into_summary(2, "Applying to Acme; name and email are filled in.".to_string());
        assert_eq!(folded, 2);
        assert_eq!(memory.len(), 1);
        assert!(memory.folded_lines().is_empty(), "the summary holds the lines before it");
        assert_eq!(memory.person(), ["use my work email"]);
        let first = &memory.history(0)[0].text;
        assert!(first.starts_with("Earlier in this run"), "{first}");
        assert!(first.contains("Applying to Acme; name and email are filled in."), "{first}");
        assert!(first.contains("word for word") && first.contains("- use my work email"), "{first}");
        assert_eq!(memory.summary(), Some("Applying to Acme; name and email are filled in."));
        // Asking for more turns than there are folds what there is.
        assert_eq!(memory.fold_into_summary(9, "All done.".to_string()), 1);
        assert!(memory.is_empty());
    }

    #[test]
    fn the_persons_words_are_kept_newest_first_when_there_are_too_many() {
        let mut memory = Memory::default();
        for n in 1..=4 {
            let mut t = turn(n, false);
            t.person = vec![format!("{n}: {}", "w".repeat(MAX_PERSON_CHARS / 2))];
            memory.record(t);
        }
        for _ in 0..4 {
            memory.fold();
        }
        let kept: Vec<&str> = memory.person().iter().map(|text| &text[..2]).collect();
        assert_eq!(kept, ["4:"], "{kept:?}");
    }

    #[test]
    fn a_memory_written_to_disk_and_read_back_is_the_same_without_its_pictures() {
        let mut memory = Memory::default();
        memory.record(turn(1, true));
        memory.record(turn(2, false));
        memory.fold();
        memory.calibrate(100, 130);
        let again: Memory = serde_json::from_str(&serde_json::to_string(&memory).unwrap()).unwrap();
        assert_eq!(again.len(), 1);
        assert_eq!(again.folded_lines(), memory.folded_lines());
        assert_eq!(again.budget_used(0), memory.budget_used(0));
        let mut with_picture = Memory::default();
        with_picture.record(turn(1, true));
        let back: Memory = serde_json::from_str(&serde_json::to_string(&with_picture).unwrap()).unwrap();
        assert!(back.history(5).iter().all(|m| m.images.is_empty()));
    }

    #[test]
    fn a_summary_line_names_the_step_and_its_actions() {
        let actions = vec![
            Action::new("a", Kind::Click { x: 10.0, y: 20.0, modifiers: String::new() }),
            Action::new("b", Kind::Type { text: "hello".into(), secret: false, vault: None }),
            Action::new("c", Kind::Type { text: "pw".into(), secret: true, vault: None }),
        ];
        let line = summary_line(4, "  Filling the form.  ", &actions);
        assert_eq!(line, "step 4: Filling the form. [click at 10,20; type \"hello\"; type [2 secret characters]]");
        assert_eq!(summary_line(5, "Waiting.", &[]), "step 5: Waiting.");
    }
}
