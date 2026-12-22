//! What the person is told at the end: the outcome, what was inferred, what was not seen, and the
//! questions that piled up.
//!
//! A run's last line says how it went; the report says what to trust and what to finish. The
//! model lists, step by step, what it assumed for the person without being told; the run keeps
//! which parts of the page no look showed, which fields its to-do list still has open, and every
//! question it asked with the answer that came, if one did.

use serde::{Deserialize, Serialize};

use crate::map::Span;
use crate::ports::Usage;
use crate::run::{Agent, Question, Status, StepError, StopInfo};
use crate::session::Session;
use crate::todo::{FieldState, FieldStatus};

/// The most lines of assumptions a run keeps.
pub const MAX_ASSUMED: usize = 50;

/// The run's outcome for the person, with what they should know to trust it or finish it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub status: Status,
    /// The run's last line for the person.
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop: Option<StopInfo>,
    /// How many steps the model took, and what the models cost.
    pub steps: u32,
    pub usage: Usage,
    /// The facts and choices the model took for the person without being told, in its words.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub assumed: Vec<String>,
    /// The parts of the page the run ended on that no look showed (pixels from its top).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_seen: Vec<Span>,
    /// The fields of that page the to-do list still has open: empty, or the person's own to give.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left: Vec<FieldState>,
    /// The picks from a list that the run could not make and did not make good, one line each: a field
    /// that holds typed text and no choice is not done, and the model does not always say so.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unresolved: Vec<String>,
    /// The questions asked of the person, with the answers that came.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub questions: Vec<Question>,
    /// The model's own notes at the end.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub memo: String,
    /// What a run on this site should know next time, in the model's words, for the site's
    /// notes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub learned: Vec<String>,
    /// The lines the answer was read from, as the model quoted them and the page held them
    /// (`[node] words`); and the quotes the page did not hold, for the person to weigh.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unconfirmed: Vec<String>,
    /// What the request asks for, in its own words, that the check of a "done" could not confirm (`gate::hold_done`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_confirmed: Vec<String>,
    /// Set when no model could be asked to check that "done": it is the word of the model that did the work, and no more.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unchecked: bool,
    /// The pages, other than the one the run ended on, that the answer's lines were read from: with
    /// tabs, the tabs the run leaves open at its end (the addresses they were quoted from).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source_pages: Vec<String>,
    /// The ids of the saved answers the run read, for the ranking of answers by use.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recalled: Vec<String>,
    /// The names of the skills the run read (`skill.rs`), so that a run's trace says which ones it used.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub resource_events: Vec<crate::resource::ResourceEvent>,
    /// What the run learned of how to work a kind of control on the site (`recipes.rs`), to be
    /// merged into what the person's data folder keeps.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recipes: Vec<crate::recipes::Recipe>,
    /// The plans that carried a page on in this run, and those that did not hold (`plans.rs`), to be merged
    /// into what the person's data folder keeps.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plans: Vec<crate::plans::Plan>,
    /// How many turns of the history were folded away in all.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub folded: usize,
    /// The task's milestones as the run left them, with what was found at each (`milestones.rs`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub milestones: Vec<crate::milestones::Item>,
}

fn is_zero(n: &usize) -> bool {
    *n == 0
}

impl Session {
    /// The report as the run stands now.
    pub fn report(&self, status: Status, stop: Option<StopInfo>) -> Report {
        Report {
            status,
            message: if self.finished { self.stopped_for.clone() } else { self.message.clone() },
            stop,
            steps: self.step,
            usage: self.usage,
            assumed: self.assumed.clone(),
            not_seen: self.cover.gaps(),
            left: self.fields.iter().filter(|f| matches!(f.state, FieldStatus::Empty | FieldStatus::NeedsPerson)).cloned().collect(),
            unresolved: self.progress.unresolved(),
            questions: self.questions.clone(),
            memo: self.memo.clone(),
            learned: self.learned.clone(),
            source: self.source.clone(),
            unconfirmed: self.source_unconfirmed.clone(),
            not_confirmed: if status == Status::Done { self.not_confirmed.clone() } else { Vec::new() },
            unchecked: status == Status::Done && self.done_unchecked,
            source_pages: self.source_pages.clone(),
            recalled: self.recalled.clone(),
            skills: self.skills_read.clone(),
            resource_events: self.resource_events.clone(),
            recipes: self.recipes_learned.clone(),
            plans: self.plans_learned.clone(),
            folded: self.folds_total,
            milestones: self.milestones.items.clone(),
        }
    }
}

impl Agent {
    /// The report of a run as it stands: the whole picture at its end, or so far while it goes on.
    pub fn report(&self, id: &str) -> Result<Report, StepError> {
        let session = self.session(id).ok_or(StepError::NoSession)?;
        let s = session.lock().unwrap();
        let status = if s.finished { s.last_status } else { Status::Working };
        Ok(s.report(status, s.last_stop.clone()))
    }
}

#[cfg(test)]
mod tests {
    use crate::profile::Profile;
    use crate::run::{Agent, Config, Status};
    use crate::task::Task;
    use crate::testing::{Replying, look};

    #[test]
    fn the_end_report_carries_what_was_assumed_and_asked() {
        let reply = r#"{"status":"done","message":"Ordered.","answer":"A kettle was ordered with standard delivery.","learned":["The checkout asks for a gift note last"," ",""],"assumed":["Chose standard delivery"," Chose standard delivery ","Left the gift note empty"],"question":"Did you want a gift note?","actions":[]}"#;
        let (model, _) = Replying::new(reply);
        let agent = Agent::new(Config::default(), model);
        let id = agent.start(Task::new("buy a kettle"), Profile::default());
        let step = agent.step(&id, look(false, &[])).unwrap();
        let report = step.report.unwrap();
        assert_eq!(report.status, Status::Done);
        assert_eq!(report.message, "Ordered.");
        assert_eq!(report.steps, 1);
        // With no decision model wired in, every line is kept, trimmed: which lines say the same thing is the decision model's to
        // say, never a comparison of their words (`a_choice_worded_anew_takes_the_place_of_the_line_it_repeats_as_the_decision_model_says`).
        assert_eq!(report.assumed, vec!["Chose standard delivery", "Chose standard delivery", "Left the gift note empty"]);
        assert_eq!(report.questions.len(), 1);
        assert_eq!(report.learned, vec!["The checkout asks for a gift note last"]);
        assert_eq!(agent.report(&id).unwrap(), report);
    }

    /// A decision model that says a line repeats an earlier one, as told: `(line, earlier line)` pairs by their places in the order
    /// the lines were written.
    struct Groups(Vec<(usize, usize)>);

    impl crate::ports::Decider for Groups {
        fn decide(&self, decision: crate::ports::Decision) -> Result<crate::ports::Verdicts, crate::ports::Error> {
            use crate::ports::Answer;
            let answers = decision
                .questions
                .keys()
                .filter_map(|key| {
                    // Only the questions about the lines are its to answer; the run's other decisions (the requirements, say) are left unanswered.
                    let line: usize = key.strip_prefix("same")?.parse().unwrap();
                    let earlier = self.0.iter().find(|(at, _)| *at == line).map(|(_, k)| format!("i{k}")).unwrap_or_else(|| "new".to_string());
                    Some((key.clone(), Answer { choice: Some(earlier.clone()), probabilities: std::collections::BTreeMap::from([(earlier, 0.95)]), ..Default::default() }))
                })
                .collect();
            Ok(crate::ports::Verdicts { answers, ..Default::default() })
        }
        fn name(&self) -> &str {
            "groups"
        }
    }

    #[test]
    fn a_choice_worded_anew_takes_the_place_of_the_line_it_repeats_as_the_decision_model_says() {
        // Lines of the recorded run, in the order the model wrote them over its steps.
        let reply = r#"{"status":"done","message":"Sent.","answer":"Sent.","assumed":[
            "Primary phone type: Cellular, inferred from the supplied mobile number.",
            "Recruiter SMS: No, to avoid opting into promotional text messages.",
            "Primary number type set to Cellular based on the provided phone number.",
            "SMS opt-in set to No to avoid unsolicited recruiter texts.",
            "Restrictive covenant: No, based on the provided work history.",
            "Restrictive covenant: No; no restrictive covenant is described.",
            "Board service: No; no board role is listed.",
            "Government employment: No; the work history lists private employers only."
        ],"actions":[]}"#;
        let (model, _) = Replying::new(reply);
        // Lines 2, 3 and 5 say again what lines 0, 1 and 4 said.
        let agent = Agent::new(Config::default(), model).with_decider(Box::new(Groups(vec![(2, 0), (3, 1), (5, 4)])));
        let id = agent.start(Task::new("apply"), Profile::default());
        let report = agent.step(&id, look(false, &[])).unwrap().report.unwrap();
        assert_eq!(
            report.assumed,
            vec![
                "Primary number type set to Cellular based on the provided phone number.",
                "SMS opt-in set to No to avoid unsolicited recruiter texts.",
                "Restrictive covenant: No; no restrictive covenant is described.",
                "Board service: No; no board role is listed.",
                "Government employment: No; the work history lists private employers only.",
            ]
        );
        // With no decision model wired in, every line is kept.
        let (model, _) = Replying::new(reply);
        let agent = Agent::new(Config::default(), model);
        let id = agent.start(Task::new("apply"), Profile::default());
        assert_eq!(agent.step(&id, look(false, &[])).unwrap().report.unwrap().assumed.len(), 8);
    }
}
