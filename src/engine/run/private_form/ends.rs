//! What a run hears when the person is done with its secure form: what it always heard when they worked on the page, answered in private or did
//! not answer. No sentence here is new, and none says what they typed.

use super::*;
use crate::vault::host_of;

impl Agent {
    /// The run's open questions whose answers no model may read, as they were asked.
    pub(crate) fn private_questions(&self, id: &str) -> Vec<Question> {
        let Some(session) = self.session(id) else { return Vec::new() };
        let s = session.lock().unwrap();
        s.questions.iter().filter(|question| is_private(question) && question.answer.is_none()).cloned().collect()
    }

    /// No model may read the answer to this question from now on, if it is still open.
    pub(crate) fn turn_private(&self, id: &str, question: &str) {
        let Some(session) = self.session(id) else { return };
        let mut s = session.lock().unwrap();
        s.touch();
        if let Some(asked) = s.questions.iter_mut().find(|asked| asked.id == question && asked.answer.is_none() && !asked.about.is_empty()) {
            asked.private = true;
            self.save_state(&s);
        }
    }

    /// Whether the person types something private on the page and said nothing since. A step that waits for a call of a tool does not tell.
    pub(crate) fn page_is_theirs(&self, id: &str) -> bool {
        let Some(session) = self.session(id) else { return false };
        let s = session.lock().unwrap();
        s.inbox.is_empty() && s.awaiting.as_ref().is_some_and(Awaiting::by_hand)
    }

    /// What the person typed went into the page: for what the run handed the page over for when `questions` is empty, else for these. The run
    /// goes on from the page as it is now.
    pub(crate) fn form_given(&self, id: &str, questions: &[String]) -> Result<(), StepError> {
        let session = self.session(id).ok_or(StepError::NoSession)?;
        let mut s = session.lock().unwrap();
        s.touch();
        if questions.is_empty() {
            if let Some(waiting) = s.awaiting.take_if(|waiting| waiting.hand) {
                s.notes.push(handed_note(&waiting.stop));
            }
        } else {
            for (text, _) in close(&mut s, questions) {
                s.notes.push(handed_note(&StopInfo { reason: StopReason::MissingDetail, problem: text, action: String::new() }));
            }
            s.awaiting.take_if(|waiting| !waiting.hand && questions.contains(&waiting.question));
        }
        s.wait_over = false;
        s.forget_plan();
        self.save_state(&s);
        Ok(())
    }

    /// The person types the answer to these questions into the page themselves: the run waits for their hand, and nobody looks on.
    pub(crate) fn form_by_hand(&self, id: &str, questions: &[String]) -> Result<(), StepError> {
        let session = self.session(id).ok_or(StepError::NoSession)?;
        let mut s = session.lock().unwrap();
        s.touch();
        let asked: Vec<String> = close(&mut s, questions).into_iter().map(|(text, _)| text).collect();
        if asked.is_empty() {
            return Ok(());
        }
        let was = s.awaiting.take();
        let stop = StopInfo { reason: StopReason::MissingDetail, problem: asked.join(" "), action: String::new() };
        let (message, answer) = was.map_or_else(|| (stop.problem.clone(), None), |was| (was.message, was.answer));
        let url = observe::without_fragment(&s.page_url).to_string();
        s.awaiting = Some(Awaiting { private: true, ..Awaiting::hand(stop, message, answer, url, Typing::default()) });
        s.wait_over = false;
        s.forget_plan();
        self.save_state(&s);
        Ok(())
    }

    /// The person answered in private and no field of the page is known for it: the run types it by its key where a page of `url`'s site asks
    /// for it, and nowhere else. Gives the key the browser keeps their words under.
    pub(crate) fn key_for(&self, id: &str, url: &str, question: &str, label: &str) -> Result<String, StepError> {
        let session = self.session(id).ok_or(StepError::NoSession)?;
        let key = {
            let s = session.lock().unwrap();
            (1..).map(|number| format!("detail_{number}")).find(|key| s.profile.vault.field(key).is_none()).unwrap_or_default()
        };
        self.answer_private(id, question, &key, label)?;
        let mut s = session.lock().unwrap();
        if let Some(field) = s.profile.vault.fields.iter_mut().find(|field| field.key == key) {
            field.only_on = host_of(url);
        }
        Ok(key)
    }
}

/// Whether a question asks for a detail no model may read.
pub(super) fn is_private(question: &Question) -> bool {
    question.private && question.allows.is_none() && question.vault.is_none() && question.grants.is_empty() && !question.tool
}

/// Closes the questions as answered in private, and gives what each asked and what it is about.
fn close(s: &mut Session, questions: &[String]) -> Vec<(String, String)> {
    let mut closed = Vec::new();
    for question in s.questions.iter_mut().filter(|question| questions.contains(&question.id) && question.answer.is_none()) {
        let label = if question.about.trim().is_empty() { question.text.trim() } else { question.about.trim() };
        closed.push((question.text.clone(), label.to_owned()));
        question.answer = Some(format!("(given privately, as {label})"));
    }
    closed
}
