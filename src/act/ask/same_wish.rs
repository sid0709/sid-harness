//! What the person wrote while the run's next actions were planned: whether it asks for just those.

use super::*;
use crate::action::{Action, Commit, Kind};
use crate::run::Step;

/// How sure the decision model must be that a message asks for nothing but what is about to be done, for that to go out
/// all the same. Being wrong the other way costs a step.
pub const SAME_WISH_AT: f64 = 0.8;
pub(super) const ASK_SAME_WISH: &str = "same_wish";

impl Agent {
    /// Whether what the person wrote asks for just what `step` is about to do, so that it is not called off for the message.
    /// On 2026-12-23 a person who watched a run fail at a site's Google button wrote to try that button, in the second it
    /// had found the way to: the click was called off for it, and the run went back to the way that failed. What cannot be
    /// taken back waits for a look that has read the message, whatever it says. No when nothing can be asked.
    pub(crate) fn asks_for_just_that(&self, id: &str, text: &str, step: &Step) -> bool {
        if step.actions.is_empty() || step.actions.iter().any(cannot_go_unread) {
            return false;
        }
        let Some(session) = self.session(id) else { return false };
        let decider = {
            let s = session.lock().unwrap();
            self.decider_for(&s)
        };
        let Some(decider) = decider else { return false };
        let planned: String = step.actions.iter().map(|action| format!("- {}\n", in_words(action))).collect();
        let state = vec![Part::Text(format!("A helper works for a person in their browser. It says: {:?}. It is about to do this:\n{planned}", step.message))];
        let question = Question::yes_no(format!("Meanwhile the person wrote: {text:?}. Is what the helper is about to do just what this asks for, in whatever words? Answer no when any of the message stops it, corrects it, adds a wish, a detail or a condition to it, asks for something else, or asks a question."));
        let questions = BTreeMap::from([(ASK_SAME_WISH.to_string(), question)]);
        let same = decider.decide(Decision { state, questions, rule: "same_wish" }).ok().and_then(|verdicts| verdicts.yes(ASK_SAME_WISH)).is_some_and(|p| p >= SAME_WISH_AT);
        self.log_event(&session.lock().unwrap(), "message", json!({"goesOn": same}));
        same
    }
}

/// Whether an action waits for a look that has read the person's message: what cannot be taken back, and a script, which
/// may do anything. A tick or a sign-in in the person's name can be undone, and a sign-in is what a person cheers on.
fn cannot_go_unread(action: &Action) -> bool {
    matches!(action.kind, Kind::Eval { .. }) || !matches!(action.commit, Commit::None | Commit::Next | Commit::Attest)
}

/// An action as the question tells it, with the words of its control. A secret is not in it.
fn in_words(action: &Action) -> String {
    let what = crate::memory::describe(action);
    match (action.label.trim(), &action.target) {
        ("", Some(target)) => format!("{what}, on {}", target.describe()),
        ("", None) => what,
        (label, _) => format!("{what}, on {label:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::Profile;
    use crate::run::Config;
    use crate::task::Task;
    use crate::testing::{Asked, Replying, Sure};

    fn signing_in(commit: Commit) -> Step {
        let mut click = Action::new("s9a1", Kind::Click { x: 66.0, y: 34.0, modifiers: String::new() });
        click.label = "Sign in with Harbour".into();
        click.commit = commit;
        let typed = Action::new("s9a2", Kind::Type { text: "Rosewood 12".into(), secret: true, vault: None });
        Step { message: "I am signing in.".into(), actions: vec![click, typed], ..Step::default() }
    }

    fn agent(sure: f64) -> (Agent, String) {
        let agent = Agent::new(Config::default(), Replying::new("{}").0).with_decider(Sure::of(&[(ASK_SAME_WISH, sure)]));
        let id = agent.start(Task::new("read the timetable"), Profile::default());
        (agent, id)
    }

    #[test]
    fn what_is_planned_goes_on_only_for_a_message_that_surely_asks_for_just_that() {
        for (sure, goes_on) in [(0.95, true), (0.7, false), (0.0, false)] {
            let (agent, id) = agent(sure);
            assert_eq!(agent.asks_for_just_that(&id, "Try to sign in with Harbour", &signing_in(Commit::Attest)), goes_on, "{sure}");
        }
        let unasked = Agent::new(Config::default(), Replying::new("{}").0);
        let id = unasked.start(Task::new("read the timetable"), Profile::default());
        assert!(!unasked.asks_for_just_that(&id, "Go on", &signing_in(Commit::None)), "nothing says that it is the same");
    }

    #[test]
    fn what_cannot_be_taken_back_waits_for_a_look_that_has_read_the_message() {
        let (agent, id) = agent(1.0);
        for commit in [Commit::Send, Commit::Pay, Commit::Post, Commit::Delete, Commit::CreateAccount] {
            assert!(!agent.asks_for_just_that(&id, "Yes, do that", &signing_in(commit)), "{commit:?}");
        }
        assert!(!agent.asks_for_just_that(&id, "Yes, do that", &Step::default()), "nothing is planned");
    }

    #[test]
    fn the_question_tells_what_is_planned_and_no_secret() {
        let (decider, questions, states) = Asked::recording(&[(ASK_SAME_WISH, 1.0)]);
        let agent = Agent::new(Config::default(), Replying::new("{}").0).with_decider(decider);
        let id = agent.start(Task::new("read the timetable"), Profile::default());
        assert!(agent.asks_for_just_that(&id, "Try to sign in with Harbour", &signing_in(Commit::None)));
        assert!(questions.lock().unwrap().iter().any(|question| question.contains("Try to sign in with Harbour")));
        let (_, state) = states.lock().unwrap().last().cloned().unwrap();
        assert!(state.contains("click at 66,34, on \"Sign in with Harbour\"") && state.contains("I am signing in.") && !state.contains("Rosewood"), "{state}");
    }
}
