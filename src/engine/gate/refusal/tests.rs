//! Runs that send a made-up form, with pages that refuse it for one reason or another. The decision model is a fake that reads each
//! page as it is told to: what is tested is what the harness asks of it, and what it does with the answer.

use std::sync::{Arc, Mutex};

use super::*;
use crate::observe::{ActionResult, Viewport};
use crate::page::{PageMap, PageNode};
use crate::ports::Decision;
use crate::profile::Profile;
use crate::run::{Config, Step};
use crate::task::{Autonomy, Mode, Task};
use crate::testing::{Reads, Sequenced};

mod around;
mod asked;
mod cause;
mod count;
mod ending;
mod words;

const FORM: &str = "https://example.test/join";
const CODE_WRONG: &str = "That code does not match. Enter the characters again.";
const NO_ACCOUNT: &str = "We cannot open an account for you now.";

/// What the model answers: it sends the form, it types the code, it only waits, it stops.
const SEND: &str = r#"{"status":"working","message":"Sending.","actions":[{"kind":"click","target":4,"label":"Open account","commit":"create_account"}]}"#;
const TYPE: &str = r#"{"status":"working","message":"Typing.","actions":[{"kind":"click","target":3,"label":"Code"},{"kind":"type","text":"k7f2"}]}"#;
const WAIT: &str = r#"{"status":"working","message":"Looking.","actions":[{"kind":"wait","ms":100}]}"#;
const STOP: &str = r#"{"status":"need_person","message":"The site refuses.","stop":{"reason":"account_rejected","problem":"The site did not open the account.","action":"Ask the site why."},"actions":[]}"#;

/// One line of a page: its role, its name, its value and its states.
type Line<'a> = (&'a str, &'a str, &'a str, &'a [&'a str]);

fn map(lines: &[Line]) -> PageMap {
    let node = |(at, (role, name, value, states)): (usize, &Line)| PageNode {
        id: at as u32 + 1,
        role: role.to_string(),
        name: name.to_string(),
        value: value.to_string(),
        states: states.iter().map(|state| state.to_string()).collect(),
        x: 10.0,
        y: 20.0 * (at as f64 + 1.0),
        w: 200.0,
        h: 16.0,
        ..Default::default()
    };
    PageMap { nodes: lines.iter().enumerate().map(node).collect() }
}

/// The form, with the code as it stands, and these lines after it.
fn form<'a>(code: &'a str, after: &[Line<'a>]) -> PageMap {
    let mut lines: Vec<Line> = vec![("heading", "Open an account", "", &[]), ("textbox", "Email", "a@example.test", &[]), ("textbox", "Code", code, &[]), ("button", "Open account", "", &[])];
    lines.extend_from_slice(after);
    map(&lines)
}

struct Run {
    agent: Agent,
    id: String,
    /// What the driving model, and the one that thinks, were told at each look of theirs.
    told: Arc<Mutex<Vec<String>>>,
    thought: Arc<Mutex<Vec<String>>>,
    asked: Arc<Mutex<Vec<Decision>>>,
    last: Step,
}

impl Run {
    /// A run whose model answers so at each look, thinking or not, and whose decision model reads the page so each time it is asked.
    fn new(replies: &[&str], reads: &[(&str, &[&str])]) -> Run {
        Run::of(Task::new("open an account").with_autonomy(Autonomy::Auto), replies, reads)
    }

    fn of(mut task: Task, replies: &[&str], reads: &[(&str, &[&str])]) -> Run {
        task.mode = Mode::Dom;
        Run::with(Config { max_stale: 100, ..Config::default() }, task, replies, reads)
    }

    fn with(config: Config, task: Task, replies: &[&str], reads: &[(&str, &[&str])]) -> Run {
        let [(model, told), (stronger, thought)] = Sequenced::two(replies);
        let (decider, asked) = Reads::of(reads);
        let agent = Agent::new(config, model).with_decider(decider).with_escalation(stronger);
        let id = agent.start(task, Profile::default());
        Run { agent, id, told, thought, asked, last: Step::default() }
    }

    /// The next look, with all that was sent at the look before done.
    fn sees(&mut self, page: PageMap) -> Step {
        self.sees_at(FORM, page)
    }

    fn sees_at(&mut self, url: &str, page: PageMap) -> Step {
        let viewport = Viewport { width: 800, height: 600, page_width: 800.0, page_height: 600.0, ..Default::default() };
        self.sees_after(ActionResult { ok: true, ..Default::default() }, Observation { url: url.to_string(), page: Some(page), viewport, ..Default::default() })
    }

    /// The next look, with this result for each action that was sent at the look before.
    fn sees_after(&mut self, result: ActionResult, mut seen: Observation) -> Step {
        seen.results = self.last.actions.iter().map(|action| ActionResult { id: action.id.clone(), ..result.clone() }).collect();
        self.last = self.agent.step(&self.id, seen).unwrap();
        self.last.clone()
    }

    /// What the model was told at its last look, by the plain model or by the one that thinks.
    fn told(&self) -> String {
        self.told.lock().unwrap().last().cloned().unwrap_or_default()
    }

    fn thought(&self) -> String {
        self.thought.lock().unwrap().last().cloned().unwrap_or_default()
    }

    /// How many looks the model had.
    fn looks(&self) -> usize {
        self.told.lock().unwrap().len() + self.thought.lock().unwrap().len()
    }

    /// The questions put to the decision model about the clicks that sent the page.
    fn judged(&self) -> Vec<Decision> {
        self.asked.lock().unwrap().iter().filter(|decision| decision.rule == "submit").cloned().collect()
    }

    fn refusal(&self) -> Option<Refusal> {
        self.agent.session(&self.id).unwrap().lock().unwrap().refusal.clone()
    }
}

/// The text of the state a decision was asked on.
fn state(decision: &Decision) -> String {
    decision.state.iter().filter_map(|part| if let Part::Text(text) = part { Some(text.as_str()) } else { None }).collect::<Vec<_>>().join("\n")
}

/// The recorded run, on a made-up page: the site takes the code at the second try and refuses the account. The page is asked about once it
/// has settled; the model is told the site's own sentence, that the one about the code is gone, and that no answer is wrong, and thinks.
#[test]
fn a_refusal_is_read_once_the_page_has_settled_and_told_with_what_came_and_what_went() {
    let mut run = Run::new(&[SEND, TYPE, SEND, WAIT], &[("outcome", &["working", "answers", "other"]), ("line", &["none", CODE_WRONG, NO_ACCOUNT])]);
    assert_eq!(run.sees(form("k7f3", &[])).actions.len(), 1);
    // The page is at work on the click: it is waited for, and the model is not asked.
    let step = run.sees(form("k7f3", &[("status", "Sending your answers", "", &[])]));
    assert_eq!(step.actions.iter().map(|action| action.kind.clone()).collect::<Vec<_>>(), [Kind::Wait { ms: 500 }]);
    assert_eq!(run.looks(), 1);
    // It has settled: the code was wrong.
    run.sees(map(&[("heading", "Open an account", "", &[]), ("textbox", "Email", "a@example.test", &[]), ("textbox", "Code", "", &["invalid"]), ("button", "Open account", "", &[]), ("text", CODE_WRONG, "", &[])]));
    let told = run.told();
    assert!(told.contains(&format!("The page did not accept the click on \"Open account\". It says: {CODE_WRONG:?}. It marks these fields as wrong: \"Code\".")), "{told}");
    assert!(!told.contains("It names no answer"), "{told}");
    assert!(told.contains("s1a1 done"), "what the click did is told after the wait: {told}");
    assert_eq!(run.thought.lock().unwrap().len(), 0, "one refusal is no reason to think longer");
    // The model types the code again, which clears the message, and sends.
    run.sees(form("k7f2", &[]));
    // The code was taken, and the site refuses for another reason.
    run.sees(form("", &[("text", NO_ACCOUNT, "", &[])]));
    let told = run.thought();
    assert!(told.contains(&format!("The page did not accept the click on \"Open account\" 2 times in a row. It says: {NO_ACCOUNT:?}. What it said when it refused before is gone from it: {CODE_WRONG:?}. So it no longer finds that wrong. It names no answer as missing or wrong")), "{told}");
    assert!(told.contains("a field it emptied for another try (a code, a password) is no sign that its answer was wrong"), "{told}");
    assert!(told.contains("check the one other cause you find most likely") && !told.contains("do not send it again as it is"), "the reason is new: {told}");
    assert_eq!(run.thought.lock().unwrap().len(), 1, "the second refusal in a row is thought about");

    let judged = run.judged();
    assert_eq!(judged.len(), 3);
    let last = state(&judged[2]);
    assert!(last.contains(&format!("Lines that are new on the page since that click: {NO_ACCOUNT:?}\n")), "{last}");
    assert!(last.contains(&format!("The page refused the click before this one, saying {CODE_WRONG:?}. It no longer says that.")), "{last}");
    assert_eq!(judged[2].questions["line"].options.values().filter(|text| *text == NO_ACCOUNT).count(), 1);
}

/// A wrong answer is put right and sent again, however often it takes: no refusal of an answer ends the run or asks for its end, and the
/// click that sends the page waits each time for the look that shows the field set.
#[test]
fn a_wrong_answer_is_set_again_and_sent_again_with_no_limit() {
    // Another code each time, as a page that draws a new one asks for.
    let code = |time: u32| format!("k7f{time}");
    let both: Vec<String> = (1..=12).map(|time| format!(r#"{{"status":"working","message":"Again.","actions":[{{"kind":"click","target":3,"label":"Code"}},{{"kind":"type","text":"{}"}},{{"kind":"click","target":4,"label":"Open account","commit":"create_account"}}]}}"#, code(time))).collect();
    let replies: Vec<&str> = std::iter::once(SEND).chain(both.iter().flat_map(|both| [both.as_str(), SEND])).collect();
    let mut run = Run::new(&replies, &[("outcome", &["answers"]), ("line", &[CODE_WRONG])]);
    run.sees(form("k7f0", &[]));
    for time in 1..=12 {
        let step = run.sees(form("", &[("alert", CODE_WRONG, "", &[])]));
        assert_eq!(step.status, Status::Working);
        assert_eq!(step.actions.len(), 2);
        assert!(step.dropped.iter().any(|line| line.contains("was held back")), "the click that sends is held for a look: {:?}", step.dropped);
        assert_eq!(run.refusal().unwrap().times, time);
        let told = if time == 1 { run.told() } else { run.thought() };
        assert!(told.contains("Set each field it names again") && !told.contains("end now") && !told.contains("account_rejected\" when"), "{told}");
        assert_eq!(told.contains("Work out what is wrong with the answer it names before you set it again"), time > 1, "{told}");
        assert_eq!(run.sees(form(&code(time), &[("alert", CODE_WRONG, "", &[])])).actions.len(), 1, "then it goes out");
    }
}

/// A click the page took is not spoken of, and ends the count of the refusals before it: the next one is a first one again.
#[test]
fn a_click_the_page_takes_is_not_spoken_of_and_ends_the_count() {
    let next: Line = ("textbox", "Street", "", &[]);
    let mut run = Run::new(&[SEND, TYPE, SEND, WAIT], &[("outcome", &["answers", "accepted"]), ("line", &[CODE_WRONG, "none"])]);
    run.sees(form("k7f3", &[]));
    run.sees(form("", &[("alert", CODE_WRONG, "", &[])]));
    assert!(run.refusal().is_some());
    run.sees(form("k7f2", &[]));
    run.sees(map(&[("heading", "Where do you live?", "", &[]), next]));
    assert!(run.refusal().is_none());
    assert!(!run.told().contains("did not accept"), "{}", run.told());
    assert_eq!(run.judged().len(), 2);
}

/// Another page came: the click went through, and nothing is asked. The same form drawn again where it was sent to is asked about.
#[test]
fn another_page_is_not_asked_about_and_the_form_drawn_again_at_another_address_is() {
    let mut run = Run::new(&[SEND, WAIT], &[]);
    run.sees(form("k7f2", &[]));
    run.sees_at("https://example.test/welcome", map(&[("heading", "Welcome", "", &[]), ("alert", "Your account is open.", "", &[])]));
    assert!(run.judged().is_empty());
    assert!(!run.told().contains("did not accept"), "{}", run.told());

    let mut run = Run::new(&[SEND, WAIT], &[("outcome", &["other"]), ("line", &[NO_ACCOUNT])]);
    run.sees(form("k7f2", &[]));
    run.sees_at("https://example.test/join/check", form("", &[("text", NO_ACCOUNT, "", &[])]));
    assert_eq!(run.judged().len(), 1);
    assert!(run.told().contains(&format!("It says: {NO_ACCOUNT:?}.")), "{}", run.told());
    assert_eq!(run.refusal().unwrap().url, "https://example.test/join/check");
}

/// A page that says nothing yet is not asked about until it says something, and its answer is read then, a look or more after the click.
#[test]
fn a_message_that_comes_late_is_still_read() {
    let mut run = Run::new(&[SEND, WAIT, WAIT, WAIT], &[("outcome", &["silent", "other"]), ("line", &["none", NO_ACCOUNT])]);
    run.sees(form("k7f2", &[]));
    run.sees(form("k7f2", &[]));
    assert!(run.judged().is_empty(), "not a word more than before the click");
    let hint: Line = ("text", "Fields with a star are needed", "", &[]);
    run.sees(form("k7f2", &[hint]));
    assert_eq!(run.judged().len(), 1);
    assert!(!run.told().contains("did not accept"), "{}", run.told());
    run.sees(form("k7f2", &[hint]));
    assert_eq!(run.judged().len(), 1, "the same words are not asked about twice");
    run.sees(form("k7f2", &[hint, ("text", NO_ACCOUNT, "", &[])]));
    assert_eq!(run.judged().len(), 2);
    assert!(run.told().contains(&format!("It says: {NO_ACCOUNT:?}.")), "{}", run.told());
}

/// A refusal that no words of the page bear out is not told: it is only what the decision model thinks. A field the page marks as wrong
/// bears one out without a word, for an answer alone.
#[test]
fn a_refusal_is_told_only_on_what_the_page_shows() {
    let hint: Line = ("text", "Fields with a star are needed", "", &[]);
    let mut run = Run::new(&[SEND, WAIT], &[("outcome", &["other"]), ("line", &["none"])]);
    run.sees(form("k7f2", &[]));
    run.sees(form("k7f2", &[hint]));
    assert_eq!(run.judged().len(), 1);
    assert!(!run.told().contains("did not accept") && run.refusal().is_none(), "{}", run.told());

    let marked = || map(&[("heading", "Open an account", "", &[]), ("textbox", "Email", "a@example.test", &["invalid"]), ("textbox", "Code", "k7f2", &[]), ("button", "Open account", "", &[])]);
    let mut run = Run::new(&[SEND, WAIT], &[("outcome", &["other"])]);
    run.sees(form("k7f2", &[]));
    run.sees(marked());
    assert_eq!(run.judged().len(), 1);
    assert!(!run.told().contains("did not accept") && run.refusal().is_none(), "{}", run.told());

    let mut run = Run::new(&[SEND, WAIT], &[("outcome", &["answers"])]);
    run.sees(form("k7f2", &[]));
    run.sees(marked());
    assert!(!run.judged()[0].questions.contains_key("line"), "there is no line to pick");
    assert!(run.told().contains("The page did not accept the click on \"Open account\". It still shows the form. It marks these fields as wrong: \"Email\"."), "{}", run.told());
}

/// Something else done to the page leaves nothing to judge the click by.
#[test]
fn a_click_is_let_go_once_something_else_was_done_to_the_page() {
    let mut run = Run::new(&[SEND, TYPE, WAIT], &[("outcome", &["other"]), ("line", &[NO_ACCOUNT])]);
    run.sees(form("k7f2", &[]));
    run.sees(form("k7f2", &[]));
    run.sees(form("k7f2", &[("text", "Your code expires in 5 minutes.", "", &[])]));
    assert!(run.judged().is_empty());
}

/// A page that stays at work on the click longer than it is waited for is told so: not to press again, and to look again.
#[test]
fn a_page_that_stays_at_work_on_the_click_is_told_so_once_the_waits_run_out() {
    let busy = || form("k7f2", &[("status", "Sending your answers", "", &[])]);
    let mut run = Run::new(&[SEND, WAIT], &[("outcome", &["working", "working", "working", "working", "working", "working", "working", "other"]), ("line", &["none", "none", "none", "none", "none", "none", "none", NO_ACCOUNT])]);
    run.sees(form("k7f2", &[]));
    let waits: Vec<Kind> = (0..6).map(|_| run.sees(busy()).actions[0].kind.clone()).collect();
    assert_eq!(waits, [500, 1000, 1500, 2000, 2500, 3000].map(|ms| Kind::Wait { ms }));
    assert_eq!(run.looks(), 1);
    run.sees(busy());
    assert_eq!(run.looks(), 2);
    assert!(run.told().contains("The page is still at work on the click on \"Open account\", though it was waited for. Do not make that click again"), "{}", run.told());
    run.sees(form("", &[("text", NO_ACCOUNT, "", &[])]));
    assert!(run.told().contains(&format!("It says: {NO_ACCOUNT:?}.")), "the answer is read when it comes: {}", run.told());
}

/// While the page stands by a refusal that no answer can put right, the line on it comes with every look, no line says that an unchanged
/// screen may show an old message, and the thinking comes on again at the third look, the sixth and the twelfth.
#[test]
fn a_refusal_for_another_reason_stands_beside_every_look_and_is_thought_about_again() {
    let refused = || form("", &[("text", NO_ACCOUNT, "", &[])]);
    let mut run = Run::new(&[SEND, WAIT], &[("outcome", &["other"]), ("line", &[NO_ACCOUNT])]);
    run.sees(form("k7f2", &[]));
    run.sees(refused());
    let mut thought = Vec::new();
    for look in 1..=13 {
        let before = run.thought.lock().unwrap().len();
        run.sees(refused());
        let thinks = run.thought.lock().unwrap().len() > before;
        let told = if thinks { run.thought() } else { run.told() };
        assert!(told.contains(&format!("The page refused the click on \"Open account\", and still says: {NO_ACCOUNT:?}. It names no answer as wrong.\n")), "{told}");
        assert!(!told.contains("The page did not accept"), "told once: {told}");
        assert!(!told.contains("the screen looks the same"), "{told}");
        if thinks {
            thought.push(look);
        }
    }
    assert_eq!(thought, [3, 6, 12]);
    // The page says something else: the refusal no longer stands.
    run.sees(form("k7f2", &[]));
    assert!(!run.told().contains("The page refused"), "{}", run.told());
}

/// A refusal of an answer is the run's to put right: it is told once, stands beside no look after, and brings no thinking on by itself.
#[test]
fn a_refusal_of_an_answer_is_told_once() {
    let wrong = || form("", &[("alert", CODE_WRONG, "", &[])]);
    let mut run = Run::new(&[SEND, WAIT], &[("outcome", &["answers"]), ("line", &[CODE_WRONG])]);
    run.sees(form("k7f2", &[]));
    run.sees(wrong());
    assert!(run.told().contains("The page did not accept"), "{}", run.told());
    for _ in 0..4 {
        run.sees(wrong());
        assert!(!run.told().contains("The page did not accept") && !run.told().contains("The page refused"), "{}", run.told());
    }
    assert_eq!((run.looks(), run.thought.lock().unwrap().len()), (6, 0));
}

/// The same reason twice: what was done between the two changed nothing, and the model is told to end unless the page gives another cause.
#[test]
fn the_same_reason_twice_asks_for_the_end() {
    let refused = || form("", &[("text", "Too many tries. Wait 60 seconds.", "", &[])]);
    let again = form("", &[("text", "Too many tries. Wait 45 seconds.", "", &[])]);
    let mut run = Run::new(&[SEND, SEND, WAIT], &[("outcome", &["other"]), ("line", &["Too many tries"])]);
    run.sees(form("k7f2", &[]));
    run.sees(refused());
    assert!(!run.told().contains("do not send it again as it is"), "{}", run.told());
    run.sees(again);
    assert!(run.thought().contains("What was done between the two did not change its answer, so do not send it again as it is."), "{}", run.thought());
    let refusal = run.refusal().unwrap();
    assert_eq!((refusal.times, refusal.same, refusal.gone.len()), (2, 2, 0));
}

/// A page that was waited for as one that loads is not waited for as long again for the click.
#[test]
fn the_waits_for_a_page_that_loads_count_for_the_click() {
    let mut run = Run::new(&[SEND, WAIT], &[("outcome", &["working"]), ("loading", &["0.0", "0.9"])]);
    run.sees(form("k7f2", &[]));
    let mut waits = 0;
    while run.looks() == 1 {
        run.sees(form("k7f2", &[("status", "Sending your answers", "", &[])]));
        waits += 1;
    }
    assert_eq!((waits, run.judged().len()), (7, 1), "six waits for the page, then the look");
    assert!(run.told().contains("The page is still at work on the click"), "{}", run.told());
}

/// With no decision model, or one that cannot be asked, nothing is said of the click: the model looks at the page as before. The click is
/// asked about again at the next look.
#[test]
fn nothing_is_said_when_the_decision_model_cannot_be_asked() {
    let mut run = Run::new(&[SEND, WAIT], &[("outcome", &["fails", "other"]), ("line", &[NO_ACCOUNT])]);
    run.sees(form("k7f2", &[]));
    run.sees(form("", &[("alert", NO_ACCOUNT, "", &[])]));
    assert_eq!(run.looks(), 2);
    assert!(!run.told().contains("did not accept"), "{}", run.told());
    assert!(run.refusal().is_none());
    run.sees(form("", &[("alert", NO_ACCOUNT, "", &[])]));
    assert!(run.told().contains(&format!("It says: {NO_ACCOUNT:?}.")), "{}", run.told());

    let (model, told) = Sequenced::new(&[SEND, WAIT]);
    let agent = Agent::new(Config::default(), model);
    let mut task = Task::new("open an account").with_autonomy(Autonomy::Auto);
    task.mode = Mode::Dom;
    let id = agent.start(task, Profile::default());
    let seen = |page: PageMap, done: &[&str]| Observation { url: FORM.to_string(), page: Some(page), viewport: Viewport { width: 800, height: 600, ..Default::default() }, results: done.iter().map(|id| ActionResult { id: id.to_string(), ok: true, ..Default::default() }).collect(), ..Default::default() };
    let first = agent.step(&id, seen(form("k7f2", &[]), &[])).unwrap();
    agent.step(&id, seen(form("", &[("alert", NO_ACCOUNT, "", &[])]), &[&first.actions[0].id])).unwrap();
    assert!(!told.lock().unwrap()[1].contains("did not accept"));
}
