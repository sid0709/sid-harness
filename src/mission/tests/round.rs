//! A card of several questions: asked before the start or for a stop, answered at once or one by one, changed, left to Sid, and
//! what the run its answer begins is told.

use super::{Script, choice, decision, detail, plain};
use crate::{
    clarify::Unclear,
    mission::{
        Again, AskAnswer, AskId, AskState, Change, Effects, How, Intent, Line, MissionSnapshot, Pick, Reached, Refusal, Round, RoundAct, RoundState,
        RunCommand, RunState, Unkept, board, intend,
    },
    run::{Choice, Question},
};

fn question(text: &str, labels: &[&str]) -> Question {
    let options = labels.iter().enumerate().map(|(at, label)| Choice { recommended: at == 0, ..Choice::new(*label) }).collect();
    Question { text: text.into(), options, ..Question::default() }
}

fn permits() -> Unclear {
    Unclear { line: "Asked which permit".into(), questions: vec![question("Which permit do you mean?", &["At home", "At work"])] }
}

fn two() -> Unclear {
    let which = Question { several: true, ..question("Which permits?", &["At home", "At work", "The van"]) };
    Unclear { line: "Asked which and how long".into(), questions: vec![which, question("For how long?", &["A month", "A year"])] }
}

fn finished(answered: bool, text: &str) -> Change {
    Change::Finished { answered, text: text.into(), sources: Vec::new() }
}

/// A mission whose run asked `unclear` before it did anything, and ended with it.
fn asked(unclear: Unclear) -> Script {
    let mut script = Script::new();
    let words = unclear.words();
    script.begun("Renew my permit").change(Change::Unclear { unclear, waits: false }).change(finished(true, &words));
    script
}

/// A mission whose run stopped for a choice, and waits.
fn stopped(unclear: Unclear) -> Script {
    let mut script = Script::new();
    script.begun("Renew my permit").change(Change::Handoff { message: "There are two permits. Say which one.".into() });
    script.change(Change::Unclear { unclear, waits: true });
    script
}

fn id(leg: u32, id: &str) -> AskId {
    AskId { leg, id: id.into() }
}

fn does(mission: &MissionSnapshot, act: RoundAct) -> Effects {
    let round = mission.rounds.last().expect("a card").id.clone();
    intend(mission, Intent::Round { round, act }, &mut Unkept)
}

fn picks(labels: &[&str]) -> RoundAct {
    RoundAct::Answer { picks: labels.iter().map(|label| Pick::label(*label)).collect() }
}

/// Carries out what an intent came to as a platform does, up to the run it begins.
fn carried(script: &mut Script, effects: Effects) -> Option<String> {
    script.changes(effects.changes);
    if effects.stop {
        script.change(Change::Stopped { message: "Stopped.".into() });
    }
    if let Some(goal) = &effects.begin {
        script.begun(goal);
    }
    effects.begin
}

fn states(mission: &MissionSnapshot) -> Vec<AskState> {
    mission.asks.iter().map(|ask| ask.state.clone()).collect()
}

fn answered(card: &str) -> AskState {
    AskState::Answered { card: card.into() }
}

#[test]
fn a_card_asked_before_the_start_stays_open_after_its_run_and_is_said_once() {
    let script = asked(permits());
    let mission = &script.mission;
    assert_eq!((mission.run.clone(), mission.rounds.len()), (RunState::Idle, 1));
    let round = mission.open_round().expect("an open card");
    assert_eq!((round.id.clone(), round.asks.clone(), round.waits, round.picks.len()), (id(1, "u1"), vec![id(1, "u1")], false, 0));
    assert_eq!(mission.questions_of(round).map(|ask| ask.question.text.as_str()).collect::<Vec<_>>(), ["Which permit do you mean?"]);
    assert_eq!(states(mission), [AskState::Open]);
    let words = mission.lines.iter().filter(|line| matches!(line, Line::Sid { .. })).count();
    assert_eq!(words, 0, "the card says it, not a line beside it: {:?}", mission.lines);
    assert_eq!(board::card(mission).standing, board::Standing::NeedsYou);
}

#[test]
fn an_answer_goes_out_as_words_the_person_could_have_typed() {
    let several = |labels: &[&str], other: &str| Pick { labels: labels.iter().map(|label| (*label).to_owned()).collect(), other: other.into() };
    let one = |act: RoundAct| does(&asked(permits()).mission, act).begin;
    assert_eq!(one(picks(&["At work"])).as_deref(), Some("At work"));
    let own = RoundAct::Answer { picks: vec![Pick::words_of_their_own(" the one of the van ")] };
    assert_eq!(one(own).as_deref(), Some("the one of the van"));
    assert_eq!(one(RoundAct::LetSidChoose).as_deref(), Some("At home"), "the recommended one");
    // One answer alone: words of their own come before an answer beside them.
    assert_eq!(one(RoundAct::Answer { picks: vec![several(&["At home", "At work"], "")] }).as_deref(), Some("At home"));
    assert_eq!(one(RoundAct::Answer { picks: vec![several(&["At home"], "both")] }).as_deref(), Some("both"));

    let both = |act: RoundAct| does(&asked(two()).mission, act).begin;
    let ticked = RoundAct::Answer { picks: vec![several(&["The van", "At home"], "the boat"), Pick::label("A year")] };
    assert_eq!(both(ticked).as_deref(), Some("Which permits? At home, The van, the boat\nFor how long? A year"));
    assert_eq!(both(RoundAct::LetSidChoose).as_deref(), Some("Which permits? At home\nFor how long? A month"));
}

#[test]
fn an_answer_begins_the_next_run_and_allows_nothing() {
    let mut script = asked(permits());
    let effects = does(&script.mission, picks(&["At work"]));
    assert!(effects.answers && effects.commands.is_empty() && !effects.stop);
    assert_eq!(effects.order, None);
    assert_eq!(effects.changes, [Change::Picked { round: id(1, "u1"), picks: vec![Pick::label("At work")] }], "nothing is answered as leave is");
    carried(&mut script, effects);
    let mission = &script.mission;
    assert_eq!((mission.leg, mission.run.clone()), (2, RunState::Working));
    assert_eq!(mission.rounds[0].state, RoundState::Answered { leg: 2 });
    assert_eq!(mission.rounds[0].picks, [Pick::label("At work")]);
    assert_eq!(states(mission), [answered("At work")]);
    let last = &mission.lines[mission.lines.len() - 2..];
    assert_eq!(last, [Line::Person { text: "At work".into() }, Line::Step { text: "Asked which permit".into() }]);
    assert_eq!(mission.open_round(), None);
}

#[test]
fn a_card_whose_run_has_not_ended_yet_is_answered_a_moment_later() {
    let mut script = Script::new();
    script.begun("Renew my permit").change(Change::Unclear { unclear: permits(), waits: false });
    assert_eq!(does(&script.mission, picks(&["At work"])).refused, Some(Refusal::Busy), "two runs would be on at once");
    script.change(finished(true, &permits().words()));
    assert!(does(&script.mission, picks(&["At work"])).begin.is_some());
}

#[test]
fn a_card_takes_one_answer_and_only_a_whole_one() {
    let mut script = asked(two());
    for act in [picks(&["At home"]), picks(&["At home", "A century"]), RoundAct::Answer { picks: Vec::new() }, RoundAct::Change] {
        assert_eq!(does(&script.mission, act.clone()).refused, Some(Refusal::NotOpen), "{act:?}");
    }
    let effects = does(&script.mission, picks(&["At home", "A month"]));
    carried(&mut script, effects);
    assert_eq!(does(&script.mission, picks(&["At work", "A year"])).refused, Some(Refusal::NotOpen), "the first press counts");
    assert_eq!(does(&script.mission, RoundAct::LetSidChoose).refused, Some(Refusal::NotOpen));
    let gone = Intent::Round { round: id(7, "u1"), act: RoundAct::LetSidChoose };
    assert_eq!(intend(&script.mission, gone, &mut Unkept).refused, Some(Refusal::NotOpen));
}

#[test]
fn a_view_that_draws_the_questions_one_by_one_answers_them_one_by_one() {
    let mut script = asked(two());
    let answer = |script: &Script, ask: &str, text: &str| {
        intend(&script.mission, Intent::Answer { ask: id(1, ask), answer: AskAnswer::Text { text: text.into() } }, &mut Unkept)
    };
    assert_eq!(answer(&script, "u2", " ").changes, []);
    let first = answer(&script, "u2", "A year");
    assert_eq!((first.begin.clone(), first.commands.len()), (None, 0), "one is still to be answered");
    carried(&mut script, first);
    assert_eq!(states(&script.mission), [AskState::Open, answered("A year")]);
    assert_eq!(answer(&script, "u2", "A month").refused, Some(Refusal::NotOpen));
    let last = answer(&script, "u1", "both of them");
    assert!(last.answers);
    assert_eq!(carried(&mut script, last).as_deref(), Some("Which permits? both of them\nFor how long? A year"));
    assert_eq!(script.mission.rounds[0].state, RoundState::Answered { leg: 2 });
    // The only question of a card is answered as every question is.
    let one = asked(permits());
    let effects = answer(&one, "u1", "At work");
    assert_eq!((effects.begin.as_deref(), effects.answers), (Some("At work"), true));
    let leave = Intent::Answer { ask: id(1, "u1"), answer: AskAnswer::Decision { allow: true, said: "Allow".into() } };
    assert_eq!(intend(&one.mission, leave, &mut Unkept).refused, Some(Refusal::NotOpen), "it is no leave");
}

#[test]
fn words_in_the_composer_close_the_card_and_go_out_as_they_are() {
    let mut script = asked(permits());
    let effects = intend(&script.mission, Intent::Type { text: "Never mind, what is the weather?".into() }, &mut Unkept);
    assert!(!effects.answers, "the run reads them as the answer, or as a new request when they are one");
    assert_eq!(effects.order.as_deref(), Some("Never mind, what is the weather?"));
    carried(&mut script, effects);
    assert_eq!(script.mission.rounds[0].state, RoundState::Closed);
    assert_eq!(states(&script.mission), [AskState::Closed]);
    assert!(!script.mission.lines.iter().any(|line| matches!(line, Line::Step { .. })));
}

#[test]
fn an_answer_can_be_changed_until_the_run_does_something() {
    let mut script = asked(permits());
    let effects = does(&script.mission, picks(&["At home"]));
    carried(&mut script, effects);
    let can = |script: &Script| script.mission.can_change(&script.mission.rounds[0]);
    assert!(can(&script));
    script.change(Change::Reached { reached: Reached::Started });
    assert!(can(&script));
    let effects = does(&script.mission, RoundAct::Change);
    assert!(effects.stop && effects.begin.is_none());
    carried(&mut script, effects);
    let round = script.mission.open_round().expect("the card is open again").clone();
    assert_eq!((round.again, round.picks.clone()), (Some(Again::Changed), vec![Pick::label("At home")]));
    assert_eq!((script.mission.run.clone(), states(&script.mission)), (RunState::Idle, vec![AskState::Open]));
    assert!(!can(&script));

    // The new answer says what it answers: the turn that asked is not the one before it.
    let effects = does(&script.mission, picks(&["At work"]));
    assert!(effects.answers);
    assert_eq!(carried(&mut script, effects).as_deref(), Some("Which permit do you mean? At work"));
    assert_eq!(script.mission.rounds[0].again, None);
    script.change(Change::Reached { reached: Reached::Started }).change(Change::Handoff { message: "Sign in on the page.".into() });
    assert!(!can(&script), "the run waits for the person");
    script.change(Change::Resumed);
    assert!(can(&script));
    script.change(Change::Reached { reached: Reached::Acted });
    assert!(!can(&script), "the run has done something");
    assert_eq!(does(&script.mission, RoundAct::Change).refused, Some(Refusal::NotOpen));
}

#[test]
fn a_run_that_cannot_start_opens_the_card_again_with_the_answer_still_picked() {
    let mut script = asked(permits());
    let effects = does(&script.mission, picks(&["At work"]));
    carried(&mut script, effects);
    script.change(finished(false, "There is no network."));
    let round = script.mission.open_round().expect("the card is open again");
    assert_eq!((round.again, round.picks.clone()), (Some(Again::NotStarted), vec![Pick::label("At work")]));
    assert_eq!(script.mission.lines.iter().filter(|line| matches!(line, Line::Sid { text } if text == "There is no network.")).count(), 1);
    let effects = does(&script.mission, picks(&["At work"]));
    assert_eq!(carried(&mut script, effects).as_deref(), Some("Which permit do you mean? At work"));

    // One that had begun and failed is the run's own end.
    script.change(Change::Reached { reached: Reached::Started }).change(finished(false, "The page is gone."));
    assert_eq!(script.mission.open_round(), None);
    assert_eq!(script.mission.ended.as_ref().map(|ended| ended.how), Some(How::Failed));
}

#[test]
fn a_run_no_platform_could_begin_leaves_the_card_answerable_and_other_words_clear_it() {
    let mut script = asked(permits());
    let effects = does(&script.mission, picks(&["At work"]));
    script.changes(effects.changes);
    script.change(Change::Reopened { round: id(1, "u1"), why: Again::NotStarted });
    assert_eq!(states(&script.mission), [AskState::Open]);
    let effects = intend(&script.mission, Intent::Type { text: "Something else".into() }, &mut Unkept);
    carried(&mut script, effects);
    assert_eq!(script.mission.rounds[0].state, RoundState::Closed, "the words were no answer to it");
}

#[test]
fn a_stop_for_a_choice_is_answered_with_the_runs_next_message() {
    let mut script = stopped(permits());
    let effects = does(&script.mission, picks(&["At work"]));
    assert_eq!(effects.commands, [RunCommand::Answer { id: "u1".into(), text: "At work".into(), allow: None }]);
    assert!(effects.begin.is_none() && !effects.answers);
    carried(&mut script, effects);
    assert_eq!(script.mission.rounds[0].state, RoundState::Answered { leg: 1 });
    assert_eq!((script.mission.run.clone(), states(&script.mission)), (RunState::Working, vec![answered("At work")]));
    assert_eq!(script.mission.lines.last(), Some(&Line::Person { text: "At work".into() }));
    assert!(!script.mission.can_change(&script.mission.rounds[0]), "the run it answers has worked before");
    // The next stop of the same run asks beside it.
    script.change(Change::Handoff { message: "And how long?".into() }).change(Change::Unclear { unclear: permits(), waits: true });
    assert_eq!(script.mission.rounds[1].id, id(1, "u2"));
}

#[test]
fn a_stopped_run_that_goes_on_or_ends_without_the_card() {
    // Other words, or the person's hand on the page, carry it on: the card closes.
    for goes_on in [Change::Said { text: "I did it myself".into() }, Change::Resumed] {
        let mut script = stopped(permits());
        script.change(goes_on);
        assert_eq!((script.mission.rounds[0].state, states(&script.mission)), (RoundState::Closed, vec![AskState::Closed]));
    }
    // Answers written too late, for a run that went on meanwhile or is over, are for nobody.
    let mut late = Script::new();
    late.begun("Renew my permit").change(Change::Handoff { message: "Which one?".into() }).change(Change::Resumed);
    late.change(Change::Unclear { unclear: permits(), waits: true });
    assert!(late.mission.rounds.is_empty() && late.mission.asks.is_empty());
    late.change(Change::Stopped { message: "Stopped.".into() }).change(Change::Unclear { unclear: permits(), waits: false });
    assert!(late.mission.rounds.is_empty());

    // Stopped or closed while it waits, its card still stands, and its answer begins a run that is told what it answers.
    let mut script = stopped(permits());
    script.change(Change::Stopped { message: "Stopped.".into() });
    assert_eq!(states(&script.mission), [AskState::Open]);
    let effects = does(&script.mission, picks(&["At work"]));
    assert!(effects.answers && effects.commands.is_empty());
    assert_eq!(carried(&mut script, effects).as_deref(), Some("Which permit do you mean? At work"));
    assert_eq!(script.mission.rounds[0].state, RoundState::Answered { leg: 2 });
}

#[test]
fn a_run_tells_the_answer_of_a_card_from_an_answer_to_its_own_question() {
    use crate::mission::on_a_card;
    assert!(on_a_card("u1") && on_a_card("u12"));
    assert!(!["q1", "u", "2.1.u1", "u1a", ""].iter().any(|own| on_a_card(own)));
}

#[test]
fn a_stop_with_no_answers_to_pick_from_takes_the_persons_words_alone() {
    let script = stopped(Unclear { line: "Asked which one".into(), questions: vec![question("Say which one.", &[])] });
    assert_eq!(does(&script.mission, RoundAct::LetSidChoose).refused, Some(Refusal::NotOpen), "there is nothing to choose from");
    let own = RoundAct::Answer { picks: vec![Pick::words_of_their_own("the first")] };
    assert_eq!(does(&script.mission, own).commands, [RunCommand::Answer { id: "u1".into(), text: "the first".into(), allow: None }]);
}

#[test]
fn a_choice_asked_in_passing_can_be_left_to_sid_and_the_run_hears_nothing() {
    let mut script = Script::new();
    script.begun("Buy the shoes").asked(choice("q1")).asked(plain("q2", "Which day?")).asked(decision("q3")).asked(detail("q4", "Shoe size", false));
    let left = |script: &Script, ask: &str| intend(&script.mission, Intent::Round { round: id(1, ask), act: RoundAct::LetSidChoose }, &mut Unkept);
    for ask in ["q2", "q3", "q4", "q9"] {
        assert_eq!(left(&script, ask).refused, Some(Refusal::NotOpen), "{ask} has nothing that Sid could choose");
    }
    let effects = left(&script, "q1");
    assert_eq!((effects.commands.len(), effects.begin.clone()), (0, None));
    script.changes(effects.changes);
    assert_eq!(script.mission.asks[0].state, AskState::Skipped);
    // With nothing left to do without it, the run is told what Sid chose.
    let mut waits = Script::new();
    waits.begun("Buy the shoes").asked(choice("q1")).change(Change::Awaiting { ask: id(1, "q1") });
    let recommended = waits.mission.asks[0].question.recommended().expect("a recommended answer").label.clone();
    assert_eq!(left(&waits, "q1").commands, [RunCommand::Answer { id: "q1".into(), text: recommended, allow: None }]);
}

#[test]
fn a_card_reads_back_as_it_was_and_a_mission_kept_before_there_were_any_reads_too() {
    let script = asked(two());
    let json = serde_json::to_value(&script.mission).unwrap();
    assert_eq!(serde_json::from_value::<MissionSnapshot>(json.clone()).unwrap(), script.mission);
    let mut old = json;
    old.as_object_mut().unwrap().remove("rounds");
    assert!(serde_json::from_value::<MissionSnapshot>(old).unwrap().rounds.is_empty());
    let empty = serde_json::to_value(MissionSnapshot::default()).unwrap();
    assert!(empty.get("rounds").is_none() && empty.get("reached").is_none(), "a mission with no card is written as before");
    for intent in [picks(&["At home", "A year"]), RoundAct::LetSidChoose, RoundAct::Change] {
        let intent = Intent::Round { round: id(1, "u1"), act: intent };
        assert_eq!(serde_json::from_value::<Intent>(serde_json::to_value(&intent).unwrap()).unwrap(), intent);
    }
    assert_eq!(serde_json::from_str::<Round>("{}").unwrap(), Round::default());
}
