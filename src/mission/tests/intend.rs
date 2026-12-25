//! What the person's intents come to: one rule for every view.

use super::{FakeVault, Script, choice, decision, detail, plain, private, secret, tool_call};
use crate::learn::Proposal;
use crate::memories::{Kind, writer::How};
use crate::mission::{
    AskAnswer, AskId, AskState, Change, Effects, Intent, Line, MemoryLine, MissionSnapshot, OfferId, Refusal, RunCommand,
    RunState, intend,
};

fn ask(leg: u32, id: &str) -> AskId {
    AskId { leg, id: id.into() }
}

fn typed(script: &Script, text: &str) -> Effects {
    intend(&script.mission, Intent::Type { text: text.into() }, &mut FakeVault::default())
}

fn refused(why: Refusal) -> Effects {
    Effects { refused: Some(why), ..Effects::default() }
}

#[test]
fn typed_words_begin_a_run_steer_it_or_answer_its_first_plain_question() {
    let mut script = Script::new();
    assert_eq!(typed(&script, "Find a flight").begin.as_deref(), Some("Find a flight"));
    script.begun("Find a flight");
    let steer = typed(&script, "Only morning flights");
    assert_eq!(steer.changes, vec![Change::Said { text: "Only morning flights".into() }]);
    assert_eq!(steer.commands, vec![RunCommand::Message { text: "Only morning flights".into() }]);
    script.asked(plain("q1", "Which airport?")).asked(plain("q2", "Which seat?"));
    let answer = typed(&script, "Gimpo");
    assert_eq!(answer.commands, vec![RunCommand::Answer { id: "q1".into(), text: "Gimpo".into(), allow: None }]);
    script.changes(answer.changes);
    assert_eq!(script.mission.asks[0].state, AskState::Answered { card: "Gimpo".into() });
    assert_eq!(typed(&script, "Window").commands[0], RunCommand::Answer { id: "q2".into(), text: "Window".into(), allow: None });
}

/// The diary keeps the person's orders and nothing else (the app's docs/diary-memory-keys.md §4.1): a task begun and
/// words sent to a run at work; not an answer, a skip, or the words a vault makes to begin a run.
#[test]
fn only_a_task_begun_and_words_sent_to_a_run_at_work_are_orders() {
    let mut script = Script::new();
    assert_eq!(typed(&script, "Find a flight").order.as_deref(), Some("Find a flight"));
    script.begun("Find a flight");
    assert_eq!(typed(&script, "Only morning flights").order.as_deref(), Some("Only morning flights"));
    script.asked(plain("q1", "Which airport?")).asked(detail("q2", "Mobile phone number", false));
    assert_eq!(typed(&script, "Gimpo").order, None, "an answer to the agent's question is no order");
    let mut vault = FakeVault::default();
    let given = AskAnswer::Detail { text: "010".into(), private: false };
    assert_eq!(intend(&script.mission, Intent::Answer { ask: ask(1, "q2"), answer: given }, &mut vault).order, None);
    assert_eq!(intend(&script.mission, Intent::Skip { ask: ask(1, "q2") }, &mut vault).order, None);
    script.change(Change::Fact { question: "Is it for you?".into() });
    script.change(Change::Finished { answered: false, text: "It needs your answer.".into(), sources: Vec::new() });
    let fact = intend(&script.mission, Intent::Fact { question: "Is it for you?".into(), yes: true }, &mut vault);
    assert!(fact.begin.is_some() && fact.order.is_none(), "a run begun in the vault's words is no order: {fact:?}");
}

#[test]
fn typed_words_leave_a_question_for_a_detail_to_its_own_field() {
    let mut script = Script::new();
    script.begun("Book a table").asked(detail("q1", "Mobile phone number", false));
    let steer = typed(&script, "Make it 7 pm");
    assert_eq!(steer.commands, vec![RunCommand::Message { text: "Make it 7 pm".into() }]);
}

#[test]
fn typed_words_never_answer_a_decision_or_a_private_question() {
    let mut script = Script::new();
    script.begun("Pay").asked(decision("q1"));
    assert_eq!(typed(&script, "yes"), refused(Refusal::UseDecision));
    let mut script = Script::new();
    script.begun("Add it").asked(tool_call("q1"));
    assert_eq!(typed(&script, "ok"), refused(Refusal::UseDecision));
    let mut script = Script::new();
    script.begun("Pay").asked(private("q1"));
    assert_eq!(typed(&script, "123"), refused(Refusal::EnterOnPage));
    let sent = Intent::Answer { ask: ask(1, "q1"), answer: AskAnswer::Text { text: "123".into() } };
    assert_eq!(intend(&script.mission, sent, &mut FakeVault::default()), refused(Refusal::EnterOnPage), "nor do words sent as its answer");
}

/// The card system of every view (docs/full-agent-harness.md §11): a choice is answered by picking one of its answers or
/// in the person's own words, on its card's field or in the composer, and all three come to the same command.
#[test]
fn a_choice_is_answered_by_one_of_its_answers_or_by_the_person_s_own_words_alike() {
    let mut script = Script::new();
    script.begun("Book the dentist").asked(choice("q1"));
    let answer = |text: &str| Intent::Answer { ask: ask(1, "q1"), answer: AskAnswer::Text { text: text.into() } };
    let told = |text: &str| vec![RunCommand::Answer { id: "q1".into(), text: text.into(), allow: None }];
    let recommended = script.mission.asks[0].question.recommended().unwrap().label.clone();
    let picked = intend(&script.mission, answer(&recommended), &mut FakeVault::default());
    assert_eq!(picked.commands, told("Tue 9:30"));
    let other = intend(&script.mission, answer("Friday afternoon"), &mut FakeVault::default());
    assert_eq!(other.commands, told("Friday afternoon"));
    assert_eq!(typed(&script, "Friday afternoon").commands, other.commands);
    script.changes(picked.changes);
    assert_eq!(script.mission.asks[0].state, AskState::Answered { card: "Tue 9:30".into() });
}

#[test]
fn a_decision_is_answered_by_its_buttons_and_nothing_else() {
    let mut script = Script::new();
    script.begun("Pay").asked(decision("q1"));
    let mut vault = FakeVault::default();
    let allow = AskAnswer::Decision { allow: true, said: "Allow for this task".into() };
    let effects = intend(&script.mission, Intent::Answer { ask: ask(1, "q1"), answer: allow }, &mut vault);
    let told = RunCommand::Answer { id: "q1".into(), text: "Allow for this task".into(), allow: Some(true) };
    assert_eq!(effects.commands, vec![told]);
    let words = AskAnswer::Text { text: "sure".into() };
    let effects = intend(&script.mission, Intent::Answer { ask: ask(1, "q1"), answer: words }, &mut vault);
    assert_eq!(effects, refused(Refusal::NotOpen));
}

#[test]
fn a_detail_is_kept_first_and_then_told_to_the_run_that_asked() {
    let mut script = Script::new();
    script.begun("Book a table").asked(detail("q1", "Mobile phone number", false));
    let mut vault = FakeVault::default();
    let answer = |text: &str, private| AskAnswer::Detail { text: text.into(), private };
    let effects =
        intend(&script.mission, Intent::Answer { ask: ask(1, "q1"), answer: answer("010", false) }, &mut vault);
    assert_eq!(
        effects.changes,
        vec![Change::Answered {
            ask: ask(1, "q1"),
            said: "Mobile phone number: 010".into(),
            card: "Mobile phone number: kept".into(),
        }]
    );
    assert_eq!(effects.commands, vec![RunCommand::Answer { id: "q1".into(), text: "010".into(), allow: None }]);
    let effects =
        intend(&script.mission, Intent::Answer { ask: ask(1, "q1"), answer: answer("010", true) }, &mut vault);
    let private = RunCommand::Private {
        id: "q1".into(),
        key: "detail-1".into(),
        label: "Mobile phone number".into(),
        value: "010".into(),
    };
    assert_eq!(effects.commands, vec![private]);
    assert_eq!(
        intend(&script.mission, Intent::Answer { ask: ask(1, "q1"), answer: answer("  ", false) }, &mut vault),
        Effects::default(),
        "nothing typed, nothing kept"
    );
}

/// A question that asks for a secret (`act/ask/secret.rs`): a view that sends its answer as an open one does not make it one.
#[test]
fn the_answer_to_a_question_for_a_secret_is_private_whatever_a_view_says() {
    let mut script = Script::new();
    script.begun("Renew the permit").asked(secret("q1", "Permit PIN"));
    let answer = |private| Intent::Answer { ask: ask(1, "q1"), answer: AskAnswer::Detail { text: "4711".into(), private } };
    for says in [false, true] {
        let effects = intend(&script.mission, answer(says), &mut FakeVault { keeps: true, ..FakeVault::default() });
        let private = RunCommand::Private {
            id: "q1".into(),
            key: "detail-1".into(),
            label: "Permit PIN".into(),
            value: "4711".into(),
        };
        assert_eq!(effects.commands, vec![private], "{says}");
        assert!(!format!("{:?}", effects.changes).contains("4711"), "{:?}", effects.changes);
    }
    // With nowhere to keep it, the card has no tick to take off.
    let kept_nowhere = intend(&script.mission, answer(false), &mut crate::mission::Unkept);
    assert_eq!(kept_nowhere, refused(Refusal::Vault { note: crate::answers::NOT_PRIVATE_SECRET.into() }));
}

#[test]
fn a_detail_of_an_ended_run_is_news_to_the_next_run_or_begins_one() {
    let mut script = Script::new();
    script.begun("Book a table").asked(detail("q1", "Mobile phone number", false));
    script.change(Change::Finished { answered: false, text: "It needs your number.".into(), sources: Vec::new() });
    let mut vault = FakeVault::default();
    let answer = AskAnswer::Detail { text: "010".into(), private: false };
    let effects = intend(&script.mission, Intent::Answer { ask: ask(1, "q1"), answer: answer.clone() }, &mut vault);
    assert_eq!(effects.begin.as_deref(), Some("My Mobile phone number is 010."));
    assert!(effects.commands.is_empty());
    script.begun("Book it for Friday");
    let effects = intend(&script.mission, Intent::Answer { ask: ask(1, "q1"), answer }, &mut vault);
    assert_eq!(effects.commands, vec![RunCommand::Message { text: "My Mobile phone number is 010.".into() }]);
}

#[test]
fn the_vault_s_refusal_is_said_and_nothing_is_told() {
    let mut script = Script::new();
    script.begun("Book a table").asked(detail("q1", "Mobile phone number", false));
    let mut vault = FakeVault { refuse: Some("The vault is locked.".into()), ..FakeVault::default() };
    let answer = AskAnswer::Detail { text: "010".into(), private: false };
    let effects = intend(&script.mission, Intent::Answer { ask: ask(1, "q1"), answer }, &mut vault);
    assert_eq!(effects, refused(Refusal::Vault { note: "The vault is locked.".into() }));
}

#[test]
fn a_question_for_a_detail_is_skipped_and_the_run_that_asked_is_told() {
    let mut script = Script::new();
    script.begun("Book a table").asked(detail("q1", "Mobile phone number", false)).asked(plain("q2", "Which day?"));
    let mut vault = FakeVault::default();
    let effects = intend(&script.mission, Intent::Skip { ask: ask(1, "q1") }, &mut vault);
    assert_eq!(effects.changes, vec![Change::Skipped { ask: ask(1, "q1") }]);
    assert_eq!(effects.commands, vec![RunCommand::Skip { id: "q1".into() }]);
    assert_eq!(intend(&script.mission, Intent::Skip { ask: ask(1, "q2") }, &mut vault), refused(Refusal::NotOpen));
}

#[test]
fn a_question_for_a_detail_goes_to_the_secure_form_and_stays_open() {
    let mut script = Script::new();
    script.begun("Book a table").asked(detail("q1", "Mobile phone number", false)).asked(plain("q2", "Which day?"));
    script.asked(detail("1.2.q1", "Mobile phone number", false));
    let mut vault = FakeVault::default();
    let mut privately = |mission: &MissionSnapshot, id: &str| intend(mission, Intent::Privately { ask: ask(1, id) }, &mut vault);
    assert_eq!(privately(&script.mission, "q1"), Effects { commands: vec![RunCommand::Privately { id: "q1".into() }], ..Effects::default() });
    assert_eq!(privately(&script.mission, "q2"), refused(Refusal::NotOpen), "only a detail has a place in a form");
    assert_eq!(privately(&script.mission, "1.2.q1"), refused(Refusal::NotOpen), "a piece of the task has no form");
    script.change(Change::Stopped { message: "Stopped.".into() });
    assert_eq!(privately(&script.mission, "q1"), refused(Refusal::NotOpen), "a run that is over has no form");
}

#[test]
fn a_yes_or_no_is_answered_while_the_run_waits_and_goes_on_with_what_it_says() {
    let mut script = Script::new();
    script.begun("Order the gift").change(Change::Fact { question: "Is it for you?".into() });
    let mut vault = FakeVault::default();
    let yes = || Intent::Fact { question: "Is it for you?".into(), yes: true };
    assert_eq!(intend(&script.mission, yes(), &mut vault), refused(Refusal::Busy));
    script.change(Change::Handoff { message: String::new() });
    let effects = intend(&script.mission, yes(), &mut vault);
    assert_eq!(effects.note.as_deref(), Some("Kept in your answers"));
    assert_eq!(effects.commands, vec![RunCommand::Message { text: "Is it for you? Yes.".into() }]);
    script.changes(effects.changes);
    assert_eq!(script.mission.run, RunState::Working);
    script.change(Change::Handoff { message: String::new() });
    let again = intend(&script.mission, Intent::Fact { question: "Is it for you?".into(), yes: false }, &mut vault);
    assert_eq!(again, refused(Refusal::NotOpen), "a yes-or-no is answered once");
}

#[test]
fn a_yes_or_no_after_the_run_ended_begins_the_next_one() {
    let mut script = Script::new();
    script.begun("Order the gift").change(Change::Fact { question: "Is it for you?".into() });
    script.change(Change::Finished { answered: false, text: "It needs your answer.".into(), sources: Vec::new() });
    let effects = intend(&script.mission, Intent::Fact { question: "Is it for you?".into(), yes: false }, &mut FakeVault::default());
    assert_eq!(effects.begin.as_deref(), Some("Is it for you? No."));
}

#[test]
fn an_offered_answer_is_kept_once() {
    let mut script = Script::new();
    let offer = Proposal { id: "p1".into(), kind: "answer".into(), title: "Shoe size".into(), text: "42".into() };
    script.begun("Buy shoes").change(Change::Offered { proposals: vec![offer] });
    let mut vault = FakeVault::default();
    let id = OfferId { leg: 1, id: "p1".into() };
    let effects = intend(&script.mission, Intent::Keep { offer: id.clone(), keep: true }, &mut vault);
    assert_eq!(vault.kept, vec![("Shoe size".to_owned(), "42".to_owned())]);
    script.changes(effects.changes);
    let again = intend(&script.mission, Intent::Keep { offer: id, keep: true }, &mut vault);
    assert_eq!(again, refused(Refusal::NotOpen));
    assert_eq!(vault.kept.len(), 1);
}

#[test]
fn continue_and_stop_reach_a_run_going_on_only() {
    let mut script = Script::new();
    let mut vault = FakeVault::default();
    assert_eq!(intend(&script.mission, Intent::Stop, &mut vault), Effects::default());
    assert_eq!(intend(&script.mission, Intent::Continue, &mut vault), Effects::default());
    script.begun("Fill the form").change(Change::Handoff { message: "Solve the check.".into() });
    let effects = intend(&script.mission, Intent::Continue, &mut vault);
    assert_eq!(effects.commands, vec![RunCommand::Continue]);
    assert_eq!(effects.changes, vec![Change::Resumed]);
    assert!(intend(&script.mission, Intent::Stop, &mut vault).stop);
}

/// The person takes a working run's tab over and gives it back (docs/full-agent-harness.md §11 W4b): the host holds
/// the run's hand on the tab, and the run hears, once it may go on, that the page may have changed.
#[test]
fn the_person_takes_a_working_run_s_tab_and_gives_it_back_telling_the_run() {
    let mut script = Script::new();
    script.begun("Book a table");
    let effects = intend(&script.mission, Intent::TakeOver, &mut FakeVault::default());
    assert_eq!((effects.changes.clone(), effects.taken), (vec![Change::TakenOver], Some(true)));
    assert!(effects.commands.is_empty() && !effects.stop);
    script.changes(effects.changes);
    assert!(script.mission.taken);
    assert_eq!(intend(&script.mission, Intent::TakeOver, &mut FakeVault::default()), Effects::default(), "taken once");
    let effects = intend(&script.mission, Intent::GiveBack, &mut FakeVault::default());
    assert_eq!((effects.changes.clone(), effects.taken), (vec![Change::GivenBack], Some(false)));
    assert!(matches!(&effects.commands[..], [RunCommand::Message { text }] if text.contains("worked on the page myself")), "{:?}", effects.commands);
    script.changes(effects.changes);
    assert!(!script.mission.taken);
    assert_eq!(intend(&script.mission, Intent::GiveBack, &mut FakeVault::default()), Effects::default(), "given back once");
}

#[test]
fn a_run_that_waits_or_none_is_not_taken_over_and_the_end_of_a_run_frees_its_tab() {
    let mut waiting = Script::new();
    waiting.begun("Book a table").asked(plain("q1", "For how many?")).change(Change::Awaiting { ask: ask(1, "q1") });
    assert_eq!(intend(&waiting.mission, Intent::TakeOver, &mut FakeVault::default()), Effects::default());
    let idle = Script::new();
    assert_eq!(intend(&idle.mission, Intent::TakeOver, &mut FakeVault::default()), Effects::default());
    let mut taken = Script::new();
    taken.begun("Book a table").change(Change::TakenOver);
    assert!(taken.mission.taken);
    taken.change(Change::Stopped { message: "Stopped.".into() });
    assert!(!taken.mission.taken);
    assert_eq!(taken.mission.run, RunState::Idle);
}

/// What the Memory Vault's writer changed after a run is a line of the mission (the app's docs/diary-memory-keys.md
/// §5.2), and the person takes back a memory it added, once; an update or a removal is not taken back here.
#[test]
fn a_memory_the_writer_added_is_taken_back_once_and_no_other() {
    let mut script = Script::new();
    script.begun("Find a flight");
    let added = MemoryLine { how: How::Added, id: "m-1".into(), kind: Kind::Preference, text: "Aisle seats.".into(), undone: false };
    let updated = MemoryLine { how: How::Updated, id: "m-2".into(), ..added.clone() };
    script.change(Change::Remembered { memories: vec![added, updated] });
    script.change(Change::Remembered { memories: Vec::new() });
    let lines = |script: &Script| -> Vec<MemoryLine> {
        script.mission.lines.iter().filter_map(|line| match line { Line::Remembered { memories } => Some(memories.clone()), _ => None }).flatten().collect()
    };
    assert_eq!(lines(&script).len(), 2, "one line, and none for a run that changed nothing");
    let effects = intend(&script.mission, Intent::Forget { memory: "m-1".into() }, &mut FakeVault::default());
    assert_eq!((effects.forget.as_deref(), effects.changes.clone()), (Some("m-1"), vec![Change::Forgotten { memory: "m-1".into() }]));
    script.changes(effects.changes);
    assert_eq!(lines(&script).iter().map(|kept| kept.undone).collect::<Vec<_>>(), [true, false]);
    let again = intend(&script.mission, Intent::Forget { memory: "m-1".into() }, &mut FakeVault::default());
    assert_eq!(again, refused(Refusal::NotOpen), "taken back once");
    let update = intend(&script.mission, Intent::Forget { memory: "m-2".into() }, &mut FakeVault::default());
    assert_eq!(update, refused(Refusal::NotOpen));
}

/// A platform whose Memory Vault keeps what lasts by itself (the app's docs/diary-memory-keys.md §5.5): an open answer
/// for a detail only goes to the run, a private one is still the vault's, and a yes or no is not kept.
#[test]
fn with_a_memory_vault_that_keeps_by_itself_an_open_answer_and_a_yes_or_no_go_to_the_run_only() {
    let mut script = Script::new();
    script.begun("Book a table").asked(detail("q1", "Mobile phone number", false));
    let mut vault = FakeVault { keeps: true, ..FakeVault::default() };
    let open = AskAnswer::Detail { text: "010".into(), private: false };
    let effects = intend(&script.mission, Intent::Answer { ask: ask(1, "q1"), answer: open }, &mut vault);
    assert!(matches!(&effects.changes[..], [Change::Answered { card, .. }] if card == "Sent to the run."), "{:?}", effects.changes);
    assert_eq!(effects.commands, vec![RunCommand::Answer { id: "q1".into(), text: "010".into(), allow: None }]);
    let private = AskAnswer::Detail { text: "010".into(), private: true };
    let effects = intend(&script.mission, Intent::Answer { ask: ask(1, "q1"), answer: private }, &mut vault);
    assert!(matches!(&effects.commands[..], [RunCommand::Private { .. }]), "a private answer is still the vault's");
    let mut script = Script::new();
    script.begun("Order the gift").change(Change::Fact { question: "Is it for you?".into() });
    script.change(Change::Handoff { message: String::new() });
    let effects = intend(&script.mission, Intent::Fact { question: "Is it for you?".into(), yes: true }, &mut vault);
    assert_eq!(effects.note, None, "nothing kept, nothing said of it");
    assert_eq!(effects.commands, vec![RunCommand::Message { text: "Yes. That is my answer to: Is it for you?".into() }]);
}
