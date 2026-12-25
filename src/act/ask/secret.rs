//! Whether a question for the person asks for something no AI company should be given.

use super::*;
use crate::run::Question as Asked;

/// How sure the decision model must be for an answer to be kept from every model. Wrong the one way, the run types what it could have
/// read; wrong the other way, the card still says who reads the answer.
pub const SECRET_AT: f64 = 0.7;
pub(super) const ASK_SECRET: &str = "secret";

impl Agent {
    /// Makes a question private for good when it asks for something no AI company should be given, whatever the model that asks it says of
    /// it: the answer is then typed by its key and read by no model, and the person's card offers nothing else. Judged by what is asked
    /// for, in any language, and for every question with words for its answer; the page's own list of answers holds no secret. It only ever
    /// makes a question private. When nothing can be asked it stays as the model that asks it has it. In a run where nobody is there to
    /// answer (a schedule, a benchmark) nothing is asked: no answer comes that could be sent.
    pub(crate) fn judge_secret(&self, s: &mut Session, question: &mut Asked, obs: &crate::observe::Observation) {
        if !self.config.answer_waits || !question.options.is_empty() && !question.private {
            return;
        }
        let what = if question.about.is_empty() { String::new() } else { format!(" (their {})", question.about) };
        let why = if question.why.is_empty() { String::new() } else { format!(" It says why: {:?}.", question.why) };
        let state = vec![Part::Text(format!(
            "A helper that an AI company runs works for a person in their browser, on the page {:?}. It is about to ask them: {:?}{what}.{why} What they answer is sent to that company.",
            obs.title.trim(),
            question.text
        ))];
        let asks = "Does it ask for something of theirs that no such company should be given: what lets one into an account or pays from it (a password, a PIN, a code that was sent to them, a key or a token, the number of a card or a bank account), or the number that a state, a licence or an insurance knows them by? Their name, address, birthday, phone number and e-mail address are none of it, nor is a size, a choice or a wish.";
        let questions = BTreeMap::from([(ASK_SECRET.to_string(), Question::yes_no(asks))]);
        let Ok(verdicts) = self.decide_surely(s, Decision { state, questions, rule: "secret" }, "whether a question asks for something no AI company should be given") else { return };
        if verdicts.yes(ASK_SECRET).is_some_and(|p| p >= SECRET_AT) {
            question.secret = true;
            question.private = true;
            // What is kept private is kept under a name, and the page waits for it, as for every detail of theirs.
            if question.about.is_empty() {
                question.about = crate::model::clip_text(&question.text, crate::run::MAX_ABOUT_CHARS);
                question.page = crate::observe::without_fragment(&obs.url).to_string();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::observe::Observation;
    use crate::profile::Profile;
    use crate::run::{Choice, Config};
    use crate::task::Task;
    use crate::testing::{Asked as Heard, Replying, Sure};

    /// A run with a person there to answer.
    fn there() -> Config {
        Config { answer_waits: true, ..Config::default() }
    }

    fn asking(text: &str, about: &str) -> Asked {
        Asked { id: "q1".into(), text: text.into(), about: about.into(), ..Asked::default() }
    }

    fn judged(agent: &Agent, mut question: Asked) -> Asked {
        let id = agent.start(Task::new("renew the permit"), Profile::default());
        let obs = Observation { url: "https://forms.example/renew#top".into(), title: "Renewal".into(), ..Observation::default() };
        agent.judge_secret(&mut agent.session(&id).unwrap().lock().unwrap(), &mut question, &obs);
        question
    }

    #[test]
    fn a_question_that_asks_for_a_secret_is_private_for_good() {
        let agent = |sure: f64| Agent::new(there(), Replying::new("{}").0).with_decider(Sure::of(&[(ASK_SECRET, sure)]));
        for (sure, secret) in [(0.95, true), (0.6, false)] {
            let question = judged(&agent(sure), asking("What is the PIN of the permit?", "Permit PIN"));
            assert_eq!((question.secret, question.private, question.about.as_str()), (secret, secret, "Permit PIN"), "{sure}");
        }
        // One the model asks as a choice has no name of its own: what is kept needs one, and the page waits for it.
        let named = judged(&agent(0.95), asking("What is your password?", ""));
        assert_eq!((named.about.as_str(), named.page.as_str(), named.private), ("What is your password?", "https://forms.example/renew", true));
        let open = judged(&agent(0.1), asking("Which day suits you?", ""));
        assert_eq!(open, asking("Which day suits you?", ""));
    }

    #[test]
    fn it_makes_no_question_open() {
        let private = Asked { private: true, ..asking("What is your licence number?", "Licence number") };
        let judge = Agent::new(there(), Replying::new("{}").0).with_decider(Sure::of(&[(ASK_SECRET, 0.0)]));
        assert_eq!(judged(&judge, private.clone()), private);
        // Nothing can be asked.
        assert_eq!(judged(&Agent::new(there(), Replying::new("{}").0), private.clone()), private);
        let plain = asking("What is the PIN of the permit?", "Permit PIN");
        assert_eq!(judged(&Agent::new(there(), Replying::new("{}").0), plain.clone()), plain);
    }

    #[test]
    fn nothing_is_asked_where_nobody_is_there_to_answer() {
        let agent = Agent::new(Config::default(), Replying::new("{}").0).with_decider(Box::new(crate::testing::Never));
        let plain = asking("What is the PIN of the permit?", "Permit PIN");
        assert_eq!(judged(&agent, plain.clone()), plain);
    }

    #[test]
    fn the_judge_is_told_what_is_asked_and_a_list_of_answers_is_not_put_to_it() {
        let (decider, questions, states) = Heard::recording(&[(ASK_SECRET, 0.0)]);
        let agent = Agent::new(there(), Replying::new("{}").0).with_decider(decider);
        judged(&agent, Asked { options: vec![Choice::new("Blue"), Choice::new("Red")], ..asking("Which colour?", "Colour") });
        assert!(questions.lock().unwrap().is_empty());
        judged(&agent, Asked { why: "The form asks for it.".into(), ..asking("What is the PIN of the permit?", "Permit PIN") });
        let (_, state) = states.lock().unwrap().last().cloned().unwrap();
        for told in ["\"What is the PIN of the permit?\" (their Permit PIN).", "\"The form asks for it.\"", "\"Renewal\""] {
            assert!(state.contains(told), "{told}: {state}");
        }
    }
}
