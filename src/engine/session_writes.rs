//! The person's leave for the requests that can change something which an eval sends to a site (`repl`): asked once for each site
//! in a task, at the first script held for want of it, and given to the evals planned after a yes. It is kept as a connected tool's
//! leave is (`tools::ToolGrant`), under the id `session:<origin>`, so the person is asked it the way they already know: "Allow for this
//! task" or "Don't allow". A built-in skill's changes (`skillset`: a message posted, a page written) are asked for the same way, once
//! for each skill, under the id `skill:<name>`.

use crate::action::{Action, Kind};
use crate::observe::ActionResult;
use crate::repl::{NEEDS_LEAVE, held_skill};
use crate::run::Question;
use crate::session::Session;
use crate::task::Autonomy;
use crate::tools::ToolGrant;

const PREFIX: &str = "session:";

/// The id of the leave for the requests that can change something which evals send to `origin`.
pub(crate) fn grant(origin: &str) -> String {
    format!("{PREFIX}{origin}")
}

/// The origin of such a leave; none for a connected tool's.
pub(crate) fn origin_of_grant(id: &str) -> Option<&str> {
    id.strip_prefix(PREFIX)
}

/// What the model is told once the person has answered for `origin`.
pub(crate) fn answered_note(origin: &str, yes: bool) -> String {
    if yes {
        format!("The person allowed requests that change things on {origin} in this task: run the script that was held again.")
    } else {
        format!("The person did not allow requests that change things on {origin} in this task. Do not make that change another way; say in your answer what was left undone for that reason.")
    }
}

impl Session {
    /// Gives each eval of the plan the leave the person gave for its origin in this task, and takes it from any the model wrote. In auto
    /// mode the person handed every decision to the run and is asked nothing, so its scripts have the leave, as its other actions that
    /// cannot be taken back go ahead (`Task::allowance`): a run in auto mode held its script for a question nobody answered, and ended
    /// without the page it was to read.
    /// Each eval is given the skills its script calls that the person turned on (`skillset::used_in`), and those of them whose changes
    /// the person allowed in this task.
    pub(crate) fn mark_session_writes(&self, planned: &mut [Action]) {
        let auto = self.task.autonomy == Autonomy::Auto;
        for action in planned {
            if let Kind::Eval { origin, source, write, skills, allowed } = &mut action.kind {
                *write = !origin.is_empty() && (auto || self.tool_grants.get(&grant(origin)) == Some(&ToolGrant::Allowed));
                *skills = crate::skillset::used_in(source).into_iter().filter(|name| self.task.skill(name).is_some()).map(str::to_string).collect();
                *allowed = skills
                    .iter()
                    .filter(|name| auto || self.tool_grants.get(&crate::skillset::grant(name)) == Some(&ToolGrant::Allowed))
                    .cloned()
                    .collect();
            }
        }
    }

    /// Asks the person, once for each site, about the requests a held eval was to send there (`repl::NEEDS_LEAVE`), and tells the
    /// model what became of them.
    pub(crate) fn ask_session_writes(&mut self, results: &[ActionResult]) {
        for result in results.iter().filter(|result| !result.ok) {
            if let Some(name) = held_skill(&result.error) {
                self.ask_skill_changes(name);
                continue;
            }
            if result.error != NEEDS_LEAVE {
                continue;
            }
            let Some(Kind::Eval { origin, .. }) = self.by_id.get(&result.id).map(|action| action.kind.clone()) else {
                continue;
            };
            let id = grant(&origin);
            let note = match self.tool_grants.get(&id) {
                Some(ToolGrant::Allowed) => answered_note(&origin, true),
                Some(ToolGrant::Denied) => answered_note(&origin, false),
                Some(ToolGrant::Asked) => format!("The person is still asked whether the run may send requests that change things to {origin}. Do what does not need them meanwhile; you are told when they answer."),
                None => {
                    self.tool_grants.insert(id.clone(), ToolGrant::Asked);
                    let question = Question {
                        id: format!("q{}", self.questions.len() + 1),
                        text: format!("Sid will send requests that can change things to {origin} with your login, from a script and without opening the site (some sites read this way too). Allow this for this task?"),
                        grants: vec![id],
                        ..Question::default()
                    };
                    self.questions.push(question.clone());
                    self.asked_now.push(question);
                    format!("The script was held before its first request that can change things on {origin}: the person is asked whether the run may send such requests there in this task. Do what does not need them meanwhile; you are told when they answer, and then run the script again.")
                }
            };
            self.notes.push(note);
        }
    }

    /// Asks the person, once for the task, whether the skill `name` may change things, and tells the model what became of it.
    fn ask_skill_changes(&mut self, name: &str) {
        let id = crate::skillset::grant(name);
        let note = match self.tool_grants.get(&id) {
            Some(ToolGrant::Allowed) => crate::skillset::answered_note(name, true),
            Some(ToolGrant::Denied) => crate::skillset::answered_note(name, false),
            Some(ToolGrant::Asked) => format!("The person is still asked whether the {name} skill may change things. Do what does not need it meanwhile; you are told when they answer."),
            None => {
                self.tool_grants.insert(id.clone(), ToolGrant::Asked);
                let question = Question {
                    id: format!("q{}", self.questions.len() + 1),
                    text: crate::skillset::leave_question(name),
                    grants: vec![id],
                    ..Question::default()
                };
                self.questions.push(question.clone());
                self.asked_now.push(question);
                format!("The script was held before the {name} skill changed something: the person is asked whether it may in this task. Do what does not need it meanwhile; you are told when they answer, and then run the script again.")
            }
        };
        self.notes.push(note);
    }
}

#[cfg(test)]
mod tests;
