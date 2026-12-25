//! What a person's answer to a run's question comes to, in words: what the question's card says, what the person is
//! shown to have said, what a run that goes on is told, and what goes on with the task once it ended. A vault keeps the
//! answer or not (Sid's desktop keeps it in the profile's vault, `memory-vault`; a phone with none keeps nothing), and
//! the words are these either way. Moved from Sid's memory-vault (`asks.rs`) as it was.

use unicode_segmentation::UnicodeSegmentation;

use crate::sealed::Sealed;

/// What a question's card says when the person asked to keep the answer private and it could not
/// be: the card stays open.
pub const NOT_PRIVATE: &str =
    "It could not be kept privately. Untick Keep private, or fill it in on the page yourself.";

/// The same for a question whose answer is private whatever the person ticks (`Question::secret`): there is no tick to take off.
pub const NOT_PRIVATE_SECRET: &str = "It could not be kept privately. Fill it in on the page yourself.";

/// The longest title a question gives a kept answer.
const LONGEST_TITLE: usize = 110;

/// The note of the vault an answer was kept in: its id, and its path in the vault.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptNote {
    pub id: String,
    pub path: String,
}

/// What a run is told of an answer.
#[derive(Debug, PartialEq, Eq)]
pub enum Reply {
    Text(String),
    /// Kept as a private detail: the run is told its key, its name and, apart from the model,
    /// its words.
    Private {
        key: String,
        label: String,
        value: Sealed,
    },
}

/// What became of an answer to a question for a detail.
#[derive(Debug, PartialEq, Eq)]
pub struct Answered {
    /// What the question's card says from now on.
    pub card: String,
    /// What the person is shown to have said.
    pub said: String,
    /// What a run that goes on is told.
    pub reply: Reply,
    /// The message that goes on with the task when the run has ended.
    pub follow_up: String,
}

/// As `Store::answer_detail`, in a window with no vault to keep the answer in.
pub fn answer_unkept(
    about: &str,
    question: &str,
    text: &str,
    private: bool,
) -> Result<Option<Answered>, &'static str> {
    let value = text.trim();
    if value.is_empty() {
        return Ok(None);
    }
    answered(
        &detail_title(about, question),
        value,
        question,
        private,
        None,
    )
    .map(Some)
}

/// As `answer_unkept`, for a vault that keeps no answer on its own because the Memory Vault's writer decides after
/// the run what lasts of what the person said (the app's docs/diary-memory-keys.md §5.5): the answer goes to the run,
/// and the card says only that.
pub fn answer_sent(about: &str, question: &str, text: &str) -> Option<Answered> {
    let mut answered = answer_unkept(about, question, text, false).ok()??;
    answered.card = "Sent to the run.".to_owned();
    Some(answered)
}

/// What goes on with the task once the person pressed Yes or No under a question.
pub fn fact_message(question: &str, yes: bool) -> String {
    format!("{}. That is my answer to: {question}", yes_or_no(yes))
}

pub fn yes_or_no(yes: bool) -> &'static str {
    if yes { "Yes" } else { "No" }
}

pub fn detail_title(about: &str, question: &str) -> String {
    fact_title(if about.is_empty() { question } else { about })
}

/// What became of an answer, `kept` as the note it was written to, if any.
pub fn answered(
    title: &str,
    value: &str,
    question: &str,
    private: bool,
    kept: Option<KeptNote>,
) -> Result<Answered, &'static str> {
    if private && kept.is_none() {
        return Err(NOT_PRIVATE);
    }
    let card = match (&kept, private) {
        (None, _) => "Sent to the run. It could not be kept in your vault.".to_owned(),
        (Some(_), true) => format!("Kept privately in your vault as {title}."),
        (Some(_), false) => format!("Kept in your vault as {title}."),
    };
    let said = if private {
        format!("{title}: given privately")
    } else {
        value.to_owned()
    };
    let follow_up = if private {
        format!(
            "I gave my {title} privately; it is kept in my vault. That is my answer to: {question}"
        )
    } else {
        format!("{value}. That is my answer to: {question}")
    };
    let reply = match kept {
        Some(note) if private => Reply::Private {
            key: note.id,
            label: note.path,
            value: value.into(),
        },
        _ => Reply::Text(value.to_owned()),
    };
    Ok(Answered {
        card,
        said,
        reply,
        follow_up,
    })
}

/// A question as the title of a kept answer: one line, no slash (which would make a folder), and
/// short enough to read in the list of answers.
pub fn fact_title(question: &str) -> String {
    let line = question
        .replace('/', "-")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if line.graphemes(true).count() <= LONGEST_TITLE {
        return line;
    }
    let cut: String = line.graphemes(true).take(LONGEST_TITLE).collect();
    let cut = cut.rfind(' ').map_or(cut.as_str(), |end| &cut[..end]);
    format!("{cut}…")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_is_one_line_without_a_slash_and_cut_at_a_space() {
        assert_eq!(fact_title(" Visa /  work\npermit? "), "Visa - work permit?");
        let long = format!("{} end", "word ".repeat(30));
        let title = fact_title(&long);
        assert!(title.ends_with("word…"), "{title}");
        assert!(title.chars().count() <= 111);
        assert_eq!(
            fact_title(&"x".repeat(120)),
            format!("{}…", "x".repeat(110))
        );
    }

    #[test]
    fn an_answer_with_no_vault_goes_to_the_run_and_a_private_one_cannot_be_given() {
        let answered = answer_unkept("Mobile phone number", "What is your number?", " 555 0100 ", false).unwrap().unwrap();
        assert_eq!(answered.card, "Sent to the run. It could not be kept in your vault.");
        assert_eq!((answered.said.as_str(), &answered.reply), ("555 0100", &Reply::Text("555 0100".into())));
        assert_eq!(answered.follow_up, "555 0100. That is my answer to: What is your number?");
        assert_eq!(answer_unkept("", "Your ID number?", "123", true), Err(NOT_PRIVATE));
        assert_eq!(answer_unkept("a", "b", "  ", false), Ok(None));
        assert_eq!(fact_message("Do you need a visa?", false), "No. That is my answer to: Do you need a visa?");
    }

    #[test]
    fn an_answer_the_memory_vault_s_writer_decides_on_is_only_sent() {
        let sent = answer_sent("Mobile phone number", "What is your number?", " 010 ").unwrap();
        assert_eq!((sent.card.as_str(), sent.said.as_str()), ("Sent to the run.", "010"));
        assert_eq!(sent.reply, Reply::Text("010".into()));
        assert!(answer_sent("Mobile phone number", "What is your number?", "  ").is_none());
    }
}
