//! The vault of a platform that keeps nothing (a phone, so far): an answer for a detail goes to the run and is not
//! kept, a Yes or No goes on with the task, and an offered answer is let go. The words are a vault's (`answers`), as in
//! a window of Sid's desktop with no vault (`sidebar/mission.rs` in the app).

use super::{DetailReply, KeptDetail, KeptFact, MissionVault};
use crate::answers::{Answered, Reply, answer_unkept, fact_message};

/// Keeps nothing.
pub struct Unkept;

/// What became of an answer, as a mission tells it.
pub(crate) fn detail_of(answered: Answered) -> KeptDetail {
    let Answered { card, said, reply, follow_up } = answered;
    let reply = match reply {
        Reply::Text(text) => DetailReply::Text { text },
        Reply::Private { key, label, value } => DetailReply::Private { key, label, value },
    };
    KeptDetail { card, said, reply, follow_up }
}

impl MissionVault for Unkept {
    fn answer_detail(&mut self, about: &str, question: &str, text: &str, private: bool) -> Result<Option<KeptDetail>, String> {
        match answer_unkept(about, question, text, private) {
            Ok(answered) => Ok(answered.map(detail_of)),
            Err(note) => Err(note.to_owned()),
        }
    }

    fn answer_fact(&mut self, question: &str, yes: bool) -> KeptFact {
        KeptFact { saved: String::new(), message: fact_message(question, yes) }
    }

    fn keep_answer(&mut self, _title: &str, _text: &str) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::answers::NOT_PRIVATE;

    #[test]
    fn nothing_is_kept_and_the_run_is_told_the_answer() {
        let kept = Unkept.answer_detail("Email", "What is your email?", "ada@example.com", false).unwrap().unwrap();
        assert_eq!(kept.reply, DetailReply::Text { text: "ada@example.com".into() });
        assert_eq!(kept.card, "Sent to the run. It could not be kept in your vault.");
        assert_eq!(Unkept.answer_detail("Email", "What is your email?", "x", true), Err(NOT_PRIVATE.to_owned()));
        assert_eq!(Unkept.answer_fact("Do you need a visa?", true).saved, "");
    }
}
