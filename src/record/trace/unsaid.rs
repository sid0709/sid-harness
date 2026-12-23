//! What a run typed as secret is kept out of the files it leaves. The model itself goes on having it, in the answers it is given
//! back: a password it made up for a new account is typed again on the next page, and told to the person at the end. A run's
//! folder is what gets looked through, and handed on, when something went wrong.

use serde_json::Value;

use super::{ModelCall, StepTrace};
use crate::ledger::PRIVATE;
use crate::secrets::Secrets;

/// The words typed as secret so far. They are held in memory only: a run taken up again from its folder has them no more.
#[derive(Clone, Default)]
pub struct Unsaid {
    words: Vec<String>,
    /// The same, to be found in any text however it writes them.
    anywhere: Secrets,
}

impl Unsaid {
    pub(crate) fn add(&mut self, typed: Vec<String>) {
        for word in typed {
            if self.words.contains(&word) {
                continue;
            }
            // An answer is JSON, where a quote or a new line stands in another way.
            let quoted = Value::from(word.as_str()).to_string();
            let at = self.words.len();
            self.anywhere.set([(format!("{at}"), word.clone()), (format!("{at} quoted"), quoted[1..quoted.len() - 1].to_owned())].into());
            self.words.push(word);
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.words.is_empty()
    }

    /// A text without them: `[private]` stands for each.
    pub(crate) fn out_of(&self, text: &str) -> String {
        if self.is_empty() {
            return text.to_owned();
        }
        self.anywhere.scrub_text(&as_values(text, &self.words))
    }

    /// What a step's entry says in the model's words, and what its calls were sent and answered. The answer to the person stays as
    /// they were given it.
    pub(super) fn out_of_step(&self, entry: &mut StepTrace, calls: &mut [ModelCall]) {
        if self.is_empty() {
            return;
        }
        let said = [&mut entry.message, &mut entry.memo, &mut entry.observation];
        for text in said.into_iter().chain(calls.iter_mut().flat_map(|call| call.messages.iter_mut().map(|sent| &mut sent.text).chain([&mut call.content]))) {
            *text = self.out_of(text);
        }
    }

    /// Every text of a state that is saved.
    pub(super) fn out_of_state(&self, value: &mut Value) {
        match value {
            Value::String(text) => *text = self.out_of(text),
            Value::Array(items) => items.iter_mut().for_each(|item| self.out_of_state(item)),
            Value::Object(fields) => fields.values_mut().for_each(|field| self.out_of_state(field)),
            _ => {}
        }
    }
}

/// A text without `words` where they stand as values: in an answer of the model, those its actions type or fill in, a number too;
/// elsewhere what stands in quotes. A short one, which `Secrets` leaves since it would tear other words, is found by this alone.
fn as_values(text: &str, words: &[String]) -> String {
    let mut answer = match serde_json::from_str::<Value>(text) {
        Ok(answer) if answer["actions"].is_array() => answer,
        _ => {
            let quoted = |word: &str| Value::from(word).to_string();
            return words.iter().fold(text.to_owned(), |text, word| text.replace(&quoted(word), &quoted(PRIVATE)));
        }
    };
    fn hide(value: &mut Value, words: &[String]) {
        let held = match value {
            Value::String(text) => words.contains(text),
            Value::Number(number) => words.contains(&number.to_string()),
            _ => false,
        };
        match value {
            _ if held => *value = Value::from(PRIVATE),
            Value::Array(items) => items.iter_mut().for_each(|item| hide(item, words)),
            Value::Object(fields) => fields.iter_mut().filter(|(name, _)| *name != "target").for_each(|(_, field)| hide(field, words)),
            _ => {}
        }
    }
    for action in answer["actions"].as_array_mut().into_iter().flatten().filter(|action| action["kind"] == "fill" || action["kind"] == "type") {
        hide(action, words);
    }
    answer.to_string()
}

impl std::fmt::Debug for Unsaid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Unsaid({} held)", self.words.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trace::TracedMessage;

    fn of(words: &[&str]) -> Unsaid {
        let mut unsaid = Unsaid::default();
        unsaid.add(words.iter().map(|word| word.to_string()).collect());
        unsaid
    }

    /// A long one is found wherever it stands and however it is spaced; a short one only as the value of an action, or in quotes, since
    /// it would tear the numbers and the words that hold it.
    #[test]
    fn a_text_is_left_without_what_was_typed_as_secret() {
        let unsaid = of(&["hush-hush", "12", "4242424242424242"]);
        assert_eq!(unsaid.out_of("The password is hush-hush, the card 4242 4242 4242 4242."), "The password is [private], the card [private].");
        assert_eq!(unsaid.out_of(r#"[12] textbox "Guests" = "12", 120 in all"#), r#"[12] textbox "Guests" = "[private]", 120 in all"#);
        let answer = r#"{"message":"12 guests","actions":[{"kind":"click","target":12},{"kind":"fill","entries":[{"target":12,"value":12},{"target":3,"value":"12"},[4,"12"]]},{"kind":"type","text":"12"}]}"#;
        assert_eq!(
            unsaid.out_of(answer),
            r#"{"message":"12 guests","actions":[{"kind":"click","target":12},{"kind":"fill","entries":[{"target":12,"value":"[private]"},{"target":3,"value":"[private]"},[4,"[private]"]]},{"kind":"type","text":"[private]"}]}"#
        );
        assert_eq!(of(&[]).out_of("hush-hush"), "hush-hush");
    }

    /// In the JSON of an answer a quote, a backslash or a new line is written in another way, and once more where the answer is quoted.
    #[test]
    fn one_with_signs_that_json_writes_in_another_way_is_found_there() {
        let word = "a\"b\\c\nd";
        let quoted = Value::from(word).to_string();
        let unsaid = of(&[word]);
        assert_eq!(unsaid.out_of(&format!("It answered {{\"value\":{quoted}")), r#"It answered {"value":"[private]""#);
        assert_eq!(unsaid.out_of(&format!("memo: {}, cut", &quoted[1..quoted.len() - 1])), "memo: [private], cut");
        assert_eq!(unsaid.out_of(&format!("memo: {word}")), "memo: [private]");
    }

    #[test]
    fn a_step_and_a_state_are_left_without_it_and_the_answer_to_the_person_is_not() {
        let unsaid = of(&["hush-hush", "hush-hush"]);
        assert_eq!(format!("{unsaid:?}"), "Unsaid(1 held)");
        let said = || "Typed hush-hush.".to_owned();
        let mut entry = StepTrace { message: said(), memo: said(), observation: said(), answer: Some(said()), ..Default::default() };
        let mut calls = [ModelCall { content: said(), messages: vec![TracedMessage { text: said(), ..Default::default() }], ..Default::default() }];
        unsaid.out_of_step(&mut entry, &mut calls);
        let clean = "Typed [private].";
        assert_eq!([&entry.message, &entry.memo, &entry.observation, &calls[0].content, &calls[0].messages[0].text], [clean; 5]);
        assert_eq!(entry.answer, Some(said()));
        let mut state = serde_json::json!({"memory": {"turns": [{"answer": said()}, 7]}, "goal": "Sign up"});
        unsaid.out_of_state(&mut state);
        assert_eq!(state, serde_json::json!({"memory": {"turns": [{"answer": clean}, 7]}, "goal": "Sign up"}));
    }
}
