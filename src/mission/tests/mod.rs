//! Tests of the mission: the changes applied to a snapshot (`reduce.rs`) and what the person's intents come to
//! (`intend.rs`), with a scripted mission and a vault that keeps nothing for real.

mod agenda;
mod board;
mod form;
mod host;
mod intend;
mod reduce;
mod round;
mod store;
mod suggested;
mod told;

use super::{Change, DetailReply, KeptDetail, KeptFact, MissionEvent, MissionSnapshot, MissionVault};
use crate::run::{Choice, Question};

/// An empty folder of the test's own under the system's temporary folder.
fn scratch(name: &str) -> std::path::PathBuf {
    let folder = std::env::temp_dir().join(format!("sid-mission-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

/// A mission driven by numbered changes, one second apart.
struct Script {
    mission: MissionSnapshot,
    seq: u64,
    at_ms: u64,
}

impl Script {
    fn new() -> Self {
        Self { mission: MissionSnapshot::default(), seq: 0, at_ms: 1_000_000 }
    }

    fn change(&mut self, change: Change) -> &mut Self {
        self.seq += 1;
        self.at_ms += 1_000;
        assert!(self.mission.apply(&MissionEvent { seq: self.seq, at_ms: self.at_ms, change }));
        self
    }

    fn changes(&mut self, changes: Vec<Change>) -> &mut Self {
        for change in changes {
            self.change(change);
        }
        self
    }

    fn begun(&mut self, goal: &str) -> &mut Self {
        self.change(Change::Begun { goal: goal.into() })
    }

    fn asked(&mut self, question: Question) -> &mut Self {
        self.change(Change::Asked { question })
    }
}

fn plain(id: &str, text: &str) -> Question {
    Question { id: id.into(), text: text.into(), ..Question::default() }
}

fn detail(id: &str, about: &str, private: bool) -> Question {
    Question { id: id.into(), text: format!("What is your {about}?"), about: about.into(), private, ..Question::default() }
}

/// A question whose answer is private whatever the person ticks.
fn secret(id: &str, about: &str) -> Question {
    Question { secret: true, ..detail(id, about, true) }
}

/// A choice the run goes on without, with its answers and the one it recommends.
fn choice(id: &str) -> Question {
    Question {
        id: id.into(),
        text: "Which slot should I book?".into(),
        options: vec![
            Choice { label: "Tue 9:30".into(), detail: "The first morning slot".into(), recommended: true },
            Choice::new("Thu 10:00"),
        ],
        why: "Tuesday is the earliest morning slot.".into(),
        ..Question::default()
    }
}

/// A question for leave to type a vault detail: it needs a decision.
fn decision(id: &str) -> Question {
    Question { id: id.into(), text: "May I type your card number?".into(), vault: Some("card".into()), ..Question::default() }
}

fn tool_call(id: &str) -> Question {
    Question { id: id.into(), text: "May I add the event to your calendar?".into(), tool: true, ..Question::default() }
}

/// Private, with no name in the vault.
fn private(id: &str) -> Question {
    Question { id: id.into(), text: "What is the code on the card?".into(), private: true, ..Question::default() }
}

/// A vault that answers at once: it keeps nothing for real, but says what it would have kept.
#[derive(Default)]
struct FakeVault {
    kept: Vec<(String, String)>,
    refuse: Option<String>,
    /// The person's Memory Vault keeps what lasts by itself (`MissionVault::keeps_memories`).
    keeps: bool,
}

impl MissionVault for FakeVault {
    fn answer_detail(
        &mut self,
        about: &str,
        _question: &str,
        text: &str,
        private: bool,
    ) -> Result<Option<KeptDetail>, String> {
        if let Some(note) = &self.refuse {
            return Err(note.clone());
        }
        let reply = if private {
            DetailReply::Private { key: "detail-1".into(), label: about.into(), value: text.into() }
        } else {
            DetailReply::Text { text: text.into() }
        };
        Ok(Some(KeptDetail {
            card: format!("{about}: kept"),
            said: format!("{about}: {}", if private { "given privately" } else { text }),
            reply,
            follow_up: if private { format!("My {about} was given privately.") } else { format!("My {about} is {text}.") },
        }))
    }

    fn answer_fact(&mut self, question: &str, yes: bool) -> KeptFact {
        KeptFact { saved: "Kept in your answers".into(), message: format!("{question} {}", if yes { "Yes." } else { "No." }) }
    }

    fn keep_answer(&mut self, title: &str, text: &str) {
        self.kept.push((title.into(), text.into()));
    }

    fn keeps_memories(&self) -> bool {
        self.keeps
    }
}
