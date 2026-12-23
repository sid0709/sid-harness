//! The board (`board.rs`): how a mission stands as a card, its trail and its resources, and the agent's own line.

use super::{Script, choice, decision, plain};
use crate::{
    milestones::{Item, Milestones, State},
    mission::{
        AskAnswer, AskId, Change, Crew, Intent, MissionSnapshot, Piece, PieceId, PieceState,
        board::{Card, Mood, Need, Standing, Use, card, needs, voice},
        intend,
    },
    resource::{ResourceEvent, ResourceKind, ResourceStatus},
};

fn used(kind: ResourceKind, id: &str, title: &str, status: ResourceStatus, sequence: usize) -> ResourceEvent {
    ResourceEvent { run_id: "run-1".into(), step: 1, sequence, kind, id: id.into(), title: title.into(), status, purpose: None, related: None }
}

fn step(text: &str) -> Change {
    Change::Step { text: text.into() }
}

fn finished(text: &str) -> Change {
    Change::Finished { answered: true, text: text.into(), sources: Vec::new() }
}

fn standing(script: &Script) -> Standing {
    card(&script.mission).standing
}

#[test]
fn a_mission_stands_as_its_run_and_its_questions_say() {
    let mut script = Script::new();
    assert_eq!(standing(&script), Standing::Idle);
    script.begun("Book a table");
    assert_eq!(standing(&script), Standing::Working);
    // A question the run goes on without still waits on the person.
    script.asked(choice("q1"));
    assert_eq!(standing(&script), Standing::NeedsYou);
    assert!(card(&script.mission).can_stop);
    script.change(Change::Answered { ask: AskId { leg: 1, id: "q1".into() }, said: "Tue 9:30".into(), card: "Tue 9:30".into() });
    assert_eq!(standing(&script), Standing::Working);
    script.change(Change::Handoff { message: "Sign in on the page.".into() });
    assert_eq!(standing(&script), Standing::NeedsYou);
    assert!(card(&script.mission).can_continue);
    script.change(Change::Resumed).change(finished("Booked."));
    assert_eq!(standing(&script), Standing::Done);
    assert!(!card(&script.mission).can_stop);
}

#[test]
fn how_a_run_ended_is_how_its_mission_stands() {
    let mut failed = Script::new();
    failed.begun("Find it").change(Change::Finished { answered: false, text: "The site is down.".into(), sources: Vec::new() });
    assert_eq!(standing(&failed), Standing::Failed);
    let mut stopped = Script::new();
    stopped.begun("Find it").change(Change::Stopped { message: "Stopped.".into() });
    assert_eq!(standing(&stopped), Standing::Stopped);
    // The next run of the same mission works again.
    stopped.begun("Try once more");
    assert_eq!(standing(&stopped), Standing::Working);
}

#[test]
fn a_tab_is_taken_over_only_from_a_run_at_work_and_the_card_says_who_holds_it() {
    let mut script = Script::new();
    assert!(!card(&script.mission).can_take_over);
    script.begun("Book a table");
    assert!(card(&script.mission).can_take_over);
    script.change(Change::TakenOver);
    let taken = card(&script.mission);
    assert_eq!(taken.standing, Standing::Taken);
    assert!(!taken.can_take_over);
    script.change(Change::GivenBack);
    assert_eq!(standing(&script), Standing::Working);
    // A run that waits for an answer waits already: the rule of the intent and of the card is one.
    script.asked(plain("q1", "Which day?")).change(Change::Awaiting { ask: AskId { leg: 1, id: "q1".into() } });
    assert!(!card(&script.mission).can_take_over);
    let effects = intend(&script.mission, Intent::TakeOver, &mut super::FakeVault::default());
    assert!(effects.changes.is_empty() && effects.taken.is_none());
}

#[test]
fn the_trail_is_the_last_runs_lines_of_work_with_what_was_used_under_each() {
    let mut script = Script::new();
    script.begun("Compare desks").changes(vec![
        Change::Resources { events: vec![used(ResourceKind::Skill, "search", "Search the web", ResourceStatus::Opened, 0)] },
        step("Find desks"),
        Change::Resources { events: vec![used(ResourceKind::App, "gmail", "Gmail", ResourceStatus::Started, 1)] },
        Change::Resources { events: vec![used(ResourceKind::App, "gmail", "Gmail", ResourceStatus::Succeeded, 2)] },
        step("Compare prices"),
    ]);
    let running = card(&script.mission);
    let lines: Vec<(&str, bool, Vec<&str>)> =
        running.trail.iter().map(|step| (step.text.as_str(), step.now, step.used.iter().map(|used| used.title.as_str()).collect())).collect();
    // What was used before the first line waits for it; the same app twice is listed once.
    assert_eq!(lines, [("Find desks", false, vec!["Search the web", "Gmail"]), ("Compare prices", true, vec![])]);
    assert_eq!(running.step, "Compare prices");
    assert!(!running.talk);
    script.change(finished("Alto 48."));
    assert!(card(&script.mission).trail.iter().all(|step| !step.now));
    // A second run has a trail of its own.
    script.begun("And chairs?").change(step("Find chairs"));
    let second: Vec<String> = card(&script.mission).trail.into_iter().map(|step| step.text).collect();
    assert_eq!(second, ["Find chairs"]);
    script.change(finished("Two chairs."));
    let after: Vec<String> = card(&script.mission).trail.into_iter().map(|step| step.text).collect();
    assert_eq!(after, ["Find chairs"]);
}

#[test]
fn what_holds_a_run_up_is_its_step_and_words_alone_are_talk() {
    let mut script = Script::new();
    script.begun("What can you do?");
    assert!(card(&script.mission).talk);
    script.change(finished("I can book and compare."));
    let talked = card(&script.mission);
    assert!(talked.talk && talked.step.is_empty() && talked.trail.is_empty());
    let mut slow = Script::new();
    slow.begun("Book it").change(step("Open the site")).change(Change::Status { status: Some("The model is slow to answer".into()) });
    assert_eq!(card(&slow.mission).step, "The model is slow to answer");
}

#[test]
fn a_resource_is_in_use_while_a_run_at_work_has_begun_and_not_ended_it() {
    let mut script = Script::new();
    script.begun("Send the summary").change(Change::Resources {
        events: vec![
            used(ResourceKind::Memory, "field:office", "work/office.md", ResourceStatus::Succeeded, 0),
            used(ResourceKind::App, "gmail", "Gmail", ResourceStatus::Started, 1),
        ],
    });
    let state = |card: &Card, id: &str| card.wires.iter().find(|wire| wire.id == id).map(|wire| wire.state);
    let working = card(&script.mission);
    assert_eq!(state(&working, "field:office"), Some(Use::Used));
    assert_eq!(state(&working, "gmail"), Some(Use::Active));
    assert!(working.wires[1].is(ResourceKind::App, "gmail") && !working.wires[1].is(ResourceKind::Skill, "gmail"));
    // While the person holds the tab nothing is in use.
    script.change(Change::TakenOver);
    assert_eq!(state(&card(&script.mission), "gmail"), Some(Use::Used));
    script.change(Change::GivenBack);
    assert_eq!(state(&card(&script.mission), "gmail"), Some(Use::Active));
    script.change(Change::Resources { events: vec![used(ResourceKind::App, "gmail", "Gmail", ResourceStatus::Succeeded, 2)] });
    assert_eq!(state(&card(&script.mission), "gmail"), Some(Use::Used));
    // Begun and never ended, it is not in use once the run is over.
    script.change(Change::Resources { events: vec![used(ResourceKind::App, "gmail", "Gmail", ResourceStatus::Started, 3)] }).change(finished("Sent."));
    assert_eq!(state(&card(&script.mission), "gmail"), Some(Use::Used));
}

#[test]
fn a_question_for_leave_marks_the_resource_it_asks_for() {
    let mut script = Script::new();
    script.begun("Pay the bill").asked(decision("q1"));
    let asking = card(&script.mission);
    let wire = asking.wires.iter().find(|wire| wire.id == "field:card").expect("the detail the question asks for");
    assert_eq!((wire.state, wire.kind), (Use::Asking, Some(ResourceKind::Memory)));
    let allow = Intent::Answer { ask: AskId { leg: 1, id: "q1".into() }, answer: AskAnswer::Decision { allow: true, said: "Allow".into() } };
    let effects = intend(&script.mission, allow, &mut super::FakeVault::default());
    script.changes(effects.changes);
    assert!(card(&script.mission).wires.iter().all(|wire| wire.state != Use::Asking));
    // A grant of tools marks each tool, whatever kind the view lists it as.
    let mut tools = Script::new();
    let grant = crate::run::Question { id: "q1".into(), text: "May I use your calendar for this task?".into(), tool: true, grants: vec!["calendar".into()], ..Default::default() };
    tools.begun("Plan the week").change(Change::Resources { events: vec![used(ResourceKind::App, "calendar", "Google Calendar", ResourceStatus::Opened, 0)] }).asked(grant);
    let card = card(&tools.mission);
    assert_eq!(card.wires.len(), 1);
    assert_eq!((card.wires[0].state, card.wires[0].title.as_str()), (Use::Asking, "Google Calendar"));
}

#[test]
fn the_stages_are_the_plans() {
    let mut script = Script::new();
    let stage = |id: u32, title: &str, state: State| Item { id, title: title.into(), state, ..Item::default() };
    let plan = Milestones { items: vec![stage(1, "Find cafés", State::Done), stage(2, "Book", State::Now)], ..Milestones::default() };
    script.begun("Book a café").change(Change::Plan { plan });
    let card = card(&script.mission);
    let stages: Vec<(&str, State)> = card.stages.iter().map(|stage| (stage.title.as_str(), stage.state)).collect();
    assert_eq!(stages, [("Find cafés", State::Done), ("Book", State::Now)]);
    assert!(!card.talk);
}

#[test]
fn the_agents_line_is_about_who_waits_then_who_works() {
    let idle = MissionSnapshot::default();
    assert_eq!(voice([("a", &idle)]).mood, Mood::Idle);
    let mut working = Script::new();
    working.begun("Compare desks").change(step("Find desks"));
    let mut asking = Script::new();
    asking.begun("Book a table").asked(choice("q1"));
    let mut done = Script::new();
    done.begun("Sum up the mail").change(finished("Seven unread."));
    let said = voice([("done", &done.mission), ("working", &working.mission)]);
    assert_eq!((said.mood, said.mission.as_deref(), said.step.as_str()), (Mood::Working, Some("working"), "Find desks"));
    let said = voice([("working", &working.mission), ("asking", &asking.mission)]);
    assert_eq!((said.mood, said.mission.as_deref()), (Mood::NeedsYou, Some("asking")));
    // A tab the person holds waits for them, after a question does.
    working.change(Change::TakenOver);
    assert_eq!(voice([("working", &working.mission)]).mood, Mood::Waiting);
    assert_eq!(voice([("working", &working.mission), ("asking", &asking.mission)]).mood, Mood::NeedsYou);
    assert_eq!(needs(&working.mission).len(), 1);
}

/// While others of its parts are worked on, a part that needs the person makes the mission one that waits for them.
#[test]
fn a_part_that_waits_for_the_person_is_what_its_mission_needs() {
    let mut script = Script::new();
    let piece = |title: &str, state, waits, said: &str| Piece { title: title.into(), state, waits, said: said.into(), page: String::new() };
    let pieces = vec![piece("One", PieceState::Working, false, ""), piece("Two", PieceState::Working, false, "")];
    script.begun("Fill in both forms").change(Change::Crew { crew: Crew { number: 1, title: "Forms".into(), pieces } });
    assert!(needs(&script.mission).is_empty());
    assert_eq!(card(&script.mission).standing, Standing::Working);
    let two = piece("Two", PieceState::NeedsPerson, true, "Sign in on its page.");
    script.change(Change::Piece { id: PieceId { crew: 1, piece: 2 }, piece: two.clone() });
    assert_eq!(needs(&script.mission), [Need::Part(&two)]);
    assert_eq!(card(&script.mission).standing, Standing::NeedsYou);
    // Once nothing goes on without them, the run says so itself, and that is what it waits for.
    let message = "Two: Sign in on its page.".to_owned();
    script.change(Change::Handoff { message: message.clone() });
    assert_eq!(needs(&script.mission), [Need::Handoff(&message)]);
    script.change(Change::Resumed).change(finished("Both are filled in."));
    assert!(needs(&script.mission).is_empty(), "a run that is over waits for nobody");
}
