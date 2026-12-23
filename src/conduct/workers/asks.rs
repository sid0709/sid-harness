//! What the parts ask the person. Parts that do the same kind of work ask the same now and then: the person is asked once and
//! told that the answer counts for the others too, and every part that asked, or asks later, has it.

use crate::{
    mission::{PieceId, RunCommand},
    run::Question,
    task::Irreversible,
    words::phrase,
};

/// What makes the questions of two parts one.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Same {
    /// A detail of the person's, by what it is called.
    Detail(String),
    /// Leave for a kind of action, where one yes is good for more than one of them.
    Leave(Irreversible),
    /// Leave to type one of their kept details, or to attach one of their files.
    Kept(String),
    /// Leave for the calls of these tools.
    Tools(Vec<String>),
}

impl Same {
    fn of(question: &Question) -> Option<Self> {
        // A call of a tool is asked about with what it sends: each is its own.
        if question.tool {
            return None;
        }
        if let Some(kind) = question.allows {
            // Money and deletion are each their own decision, with an amount or a thing of their own.
            return kind.remembered().then_some(Same::Leave(kind));
        }
        if let Some(key) = &question.vault {
            return Some(Same::Kept(key.clone()));
        }
        if !question.grants.is_empty() {
            return Some(Same::Tools(question.grants.clone()));
        }
        let about = question.about.trim().to_lowercase();
        (!about.is_empty()).then_some(Same::Detail(about))
    }
}

/// A question the person has.
struct Open {
    /// What their answer names it by.
    id: String,
    text: String,
    same: Option<Same>,
    /// The parts that asked it, by their places in the order, and what each calls it.
    by: Vec<(usize, String)>,
    /// Whether it asks leave, which what the part has ready waits for.
    leave: bool,
}

/// What becomes of a part's question.
#[derive(Debug, PartialEq)]
pub(super) enum Asked {
    /// It is put to the person.
    Now(Box<Question>),
    /// The person has it already.
    Already,
    /// The person answered it before, for another part.
    Known(RunCommand),
}

/// The questions of all the parts a run gives out.
#[derive(Default)]
pub(super) struct Asks {
    open: Vec<Open>,
    known: Vec<(Same, RunCommand)>,
    /// What the person answered, for the model that gave the parts out.
    answered: Vec<String>,
}

impl Asks {
    pub(super) fn ask(&mut self, part: usize, piece: PieceId, title: &str, mut question: Question) -> Asked {
        if self.open.iter().any(|open| open.by.iter().any(|(by, id)| *by == part && *id == question.id)) {
            return Asked::Already;
        }
        let same = Same::of(&question);
        if let Some(same) = &same {
            if let Some((_, command)) = self.known.iter().find(|(known, _)| known == same) {
                return Asked::Known(named(command, &question.id));
            }
            if let Some(open) = self.open.iter_mut().find(|open| open.same.as_ref() == Some(same)) {
                open.by.push((part, question.id));
                return Asked::Already;
            }
        }
        let id = format!("{}.{}.{}", piece.crew, piece.piece, question.id);
        let text = question.text.trim();
        let text = if same.is_some() { phrase("{}: {} Your answer counts for the other parts too.", &[&title, &text]) } else { format!("{title}: {text}") };
        let leave = question.needs_decision();
        let asked = std::mem::replace(&mut question.id, id.clone());
        question.text.clone_from(&text);
        self.open.push(Open { id, text, same, by: vec![(part, asked)], leave });
        Asked::Now(Box::new(question))
    }

    /// What the person says, for the parts whose question it answers; or handed back, when it answers none of theirs.
    pub(super) fn heard(&mut self, command: RunCommand) -> Result<Vec<(usize, RunCommand)>, RunCommand> {
        let (RunCommand::Answer { id, .. } | RunCommand::Skip { id } | RunCommand::Private { id, .. }) = &command else { return Err(command) };
        let Some(at) = self.open.iter().position(|open| open.id == *id) else { return Err(command) };
        let open = self.open.remove(at);
        match &command {
            RunCommand::Answer { text, .. } if !open.leave => self.answered.push(format!("- {:?}: {}", open.text, text.trim())),
            RunCommand::Private { label, .. } => self.answered.push(format!("- {:?}: given privately, as {label}", open.text)),
            RunCommand::Skip { .. } => self.answered.push(format!("- {:?}: they will not say", open.text)),
            _ => {}
        }
        // Leave is known once it is a plain yes or no: words are each part's to read, and may be about that part alone.
        let plain = !open.leave || matches!(&command, RunCommand::Answer { allow: Some(_), .. });
        if let Some(same) = open.same.filter(|_| plain) {
            self.known.push((same, command.clone()));
        }
        Ok(open.by.into_iter().map(|(part, id)| (part, named(&command, &id))).collect())
    }

    /// The question of a part the person has, by what their answer names it by: one that asks leave before any other.
    pub(super) fn of(&self, part: usize) -> Option<&str> {
        let of = || self.open.iter().filter(|open| open.by.iter().any(|(by, _)| *by == part));
        of().find(|open| open.leave).or_else(|| of().next()).map(|open| open.id.as_str())
    }

    /// Whether a part has something ready that waits for the person's leave.
    pub(super) fn waits_for_leave(&self, part: usize) -> bool {
        self.open.iter().any(|open| open.leave && open.by.iter().any(|(by, _)| *by == part))
    }

    /// The words of a question the person has.
    pub(super) fn text(&self, id: &str) -> Option<&str> {
        self.open.iter().find(|open| open.id == id).map(|open| open.text.as_str())
    }

    /// A part is over: nothing it asked is waited for. The question stays with the person, and their answer is known to the
    /// parts that ask the same later.
    pub(super) fn over(&mut self, part: usize) {
        for open in &mut self.open {
            open.by.retain(|(by, _)| *by != part);
        }
    }

    /// The parts of one order are all over: the questions the person still has, by what their answers name them by and with
    /// their words; and what they answered, for the model.
    pub(super) fn end(&mut self) -> (Vec<(String, String)>, Vec<String>) {
        (std::mem::take(&mut self.open).into_iter().map(|open| (open.id, open.text)).collect(), std::mem::take(&mut self.answered))
    }
}

/// The same words of the person's as an answer to the question a part calls `id`.
fn named(command: &RunCommand, id: &str) -> RunCommand {
    let mut command = command.clone();
    if let RunCommand::Answer { id: name, .. } | RunCommand::Skip { id: name } | RunCommand::Private { id: name, .. } = &mut command {
        *name = id.to_owned();
    }
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(piece: u32) -> PieceId {
        PieceId { crew: 2, piece }
    }

    fn question(id: &str, text: &str) -> Question {
        Question { id: id.into(), text: text.into(), ..Question::default() }
    }

    fn detail(id: &str, about: &str) -> Question {
        Question { about: about.into(), ..question(id, "Which size?") }
    }

    fn leave(id: &str, kind: Irreversible) -> Question {
        Question { allows: Some(kind), ..question(id, "May I?") }
    }

    fn answer(id: &str, text: &str, allow: Option<bool>) -> RunCommand {
        RunCommand::Answer { id: id.into(), text: text.into(), allow }
    }

    fn shown(asked: Asked) -> Question {
        let Asked::Now(question) = asked else { panic!("{asked:?} is not put to the person") };
        *question
    }

    #[test]
    fn a_detail_several_parts_need_is_asked_once_and_answered_for_all() {
        let mut asks = Asks::default();
        let asked = shown(asks.ask(0, piece(1), "North", detail("q1", "Shoe size")));
        assert_eq!((asked.id.as_str(), asked.text.as_str(), asked.about.as_str()), ("2.1.q1", "North: Which size? Your answer counts for the other parts too.", "Shoe size"));
        assert_eq!(asks.ask(0, piece(1), "North", detail("q1", "Shoe size")), Asked::Already, "one told twice is one");
        assert_eq!(asks.ask(3, piece(4), "East", detail("q7", "shoe size ")), Asked::Already);
        assert_eq!((asks.of(3), asks.of(1), asks.waits_for_leave(3)), (Some("2.1.q1"), None, false));
        assert_eq!(asks.text("2.1.q1"), Some(asked.text.as_str()));
        assert_eq!(asks.heard(answer("2.1.q1", "43", None)).unwrap(), [(0, answer("q1", "43", None)), (3, answer("q7", "43", None))]);
        assert_eq!(asks.of(3), None);
        assert_eq!(asks.ask(5, piece(6), "West", detail("q2", "Shoe size")), Asked::Known(answer("q2", "43", None)), "one that asks later has it");
        let (open, answered) = asks.end();
        assert!(open.is_empty() && answered == [format!("- {:?}: 43", asked.text)], "{answered:?}");
        // The next order's parts have it too.
        assert_eq!(asks.ask(0, PieceId { crew: 3, piece: 1 }, "Old", detail("q1", "SHOE SIZE")), Asked::Known(answer("q1", "43", None)));
    }

    #[test]
    fn one_let_go_or_given_privately_is_so_for_all() {
        let mut asks = Asks::default();
        shown(asks.ask(0, piece(1), "North", detail("q1", "Card")));
        shown(asks.ask(0, piece(1), "North", detail("q2", "Middle name")));
        let private = |id: &str| RunCommand::Private { id: id.into(), key: "card".into(), label: "Card".into(), value: "41".into() };
        assert_eq!(asks.heard(private("2.1.q1")).unwrap(), [(0, private("q1"))]);
        assert_eq!(asks.heard(RunCommand::Skip { id: "2.1.q2".into() }).unwrap(), [(0, RunCommand::Skip { id: "q2".into() })]);
        assert_eq!(asks.ask(1, piece(2), "East", detail("q5", "Card")), Asked::Known(private("q5")));
        assert_eq!(asks.ask(1, piece(2), "East", detail("q6", "Middle name")), Asked::Known(RunCommand::Skip { id: "q6".into() }));
        let answered = asks.end().1.join("\n");
        assert!(answered.contains("given privately, as Card") && answered.contains("they will not say") && !answered.contains("41"), "{answered}");
    }

    #[test]
    fn a_yes_is_good_for_all_the_parts_but_not_for_money_or_a_deletion() {
        let mut asks = Asks::default();
        shown(asks.ask(0, piece(1), "North", leave("q1", Irreversible::Send)));
        assert_eq!(asks.ask(1, piece(2), "East", leave("q1", Irreversible::Send)), Asked::Already);
        assert!(asks.waits_for_leave(1));
        // Words that are no plain yes or no are for the parts that asked: another one is asked about anew.
        assert_eq!(asks.heard(answer("2.1.q1", "only if it is free", None)).unwrap().len(), 2);
        shown(asks.ask(2, piece(3), "West", leave("q1", Irreversible::Send)));
        asks.heard(answer("2.3.q1", "yes", Some(true))).unwrap();
        assert_eq!(asks.ask(3, piece(4), "Old", leave("q9", Irreversible::Send)), Asked::Known(answer("q9", "yes", Some(true))));
        for kind in [Irreversible::Pay, Irreversible::Delete] {
            for (part, title) in [(0, "North"), (1, "East")] {
                let asked = shown(asks.ask(part, piece(part as u32 + 1), title, leave("q3", kind)));
                assert_eq!(asked.text, format!("{title}: May I?"), "each is its own, and says whose it is");
                assert_eq!(asks.heard(answer(&asked.id, "yes", Some(true))).unwrap(), [(part, answer("q3", "yes", Some(true)))]);
            }
        }
        assert!(asks.end().1.is_empty(), "leave is no answer to tell of");
    }

    #[test]
    fn leave_for_a_kept_detail_or_for_tools_is_shared_and_a_choice_or_a_call_is_not() {
        let mut asks = Asks::default();
        let kept = |id: &str| Question { vault: Some("phone".into()), ..question(id, "May I type it?") };
        let tools = |id: &str| Question { grants: vec!["mail.send".into()], ..question(id, "May I use it?") };
        // A call names what it is about and its tool, as the others do, and still has what it sends to itself.
        let call = |id: &str| Question { tool: true, about: "Mail".into(), grants: vec!["mail.send".into()], ..question(id, "Send this?") };
        let choice = |id: &str| question(id, "Blue or red?");
        for shared in [kept as fn(&str) -> Question, tools] {
            shown(asks.ask(0, piece(1), "North", shared("q1")));
            assert_eq!(asks.ask(1, piece(2), "East", shared("q1")), Asked::Already);
            assert!(asks.waits_for_leave(1));
            let id = asks.of(1).unwrap().to_owned();
            asks.heard(answer(&id, "yes", Some(true))).unwrap();
        }
        for own in [call as fn(&str) -> Question, choice] {
            shown(asks.ask(0, piece(1), "North", own("q4")));
            shown(asks.ask(1, piece(2), "East", own("q4")));
            for id in ["2.1.q4", "2.2.q4"] {
                assert_eq!(asks.heard(answer(id, "yes", Some(true))).unwrap().len(), 1);
            }
        }
    }

    #[test]
    fn a_part_that_asked_for_a_detail_and_for_leave_waits_for_the_leave_first() {
        let mut asks = Asks::default();
        shown(asks.ask(0, piece(1), "North", detail("q1", "Size")));
        assert_eq!(asks.of(0), Some("2.1.q1"));
        shown(asks.ask(0, piece(1), "North", leave("q2", Irreversible::Pay)));
        assert_eq!(asks.of(0), Some("2.1.q2"));
    }

    #[test]
    fn what_is_no_answer_to_a_part_is_handed_back_and_what_stays_open_is_told_at_the_end() {
        let mut asks = Asks::default();
        shown(asks.ask(0, piece(1), "North", question("q1", "Blue or red?")));
        for command in [answer("q1", "Blue", None), RunCommand::Continue, RunCommand::Message { text: "Hello".into() }, RunCommand::Skip { id: "2.9.q1".into() }] {
            assert_eq!(asks.heard(command.clone()), Err(command));
        }
        shown(asks.ask(1, piece(2), "East", detail("q1", "Size")));
        asks.over(1);
        assert_eq!(asks.of(1), None);
        // Its question stays with the person, and their answer is for whoever asks the same later.
        assert_eq!(asks.heard(answer("2.2.q1", "43", None)).unwrap(), []);
        assert_eq!(asks.ask(2, piece(3), "West", detail("q1", "Size")), Asked::Known(answer("q1", "43", None)));
        assert_eq!(asks.end().0, [("2.1.q1".to_owned(), "North: Blue or red?".to_owned())]);
        assert_eq!(asks.of(0), None);
    }
}
