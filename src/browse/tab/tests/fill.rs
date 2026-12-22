//! A fill over a page made of scripts: what is asked of the page and how often, and what is told of each control. What the page
//! script does with a real form is tried in a real browser (`tests/fill_form/`).

use super::*;
use crate::action::{Entry, Target};

/// What the page answers its `fill` operation with, one call after the other.
#[derive(Default)]
pub(super) struct Fills {
    answers: Mutex<Vec<Result<Value, PageError>>>,
    /// The person takes the tab during the first call, and gives it back.
    hand: Option<Hand>,
}

impl Fills {
    pub(super) fn next(&self) -> Result<Value, PageError> {
        if let Some(hand) = &self.hand {
            hand.take();
            hand.give_back();
        }
        let mut answers = self.answers.lock().unwrap();
        if answers.is_empty() { Ok(json!([])) } else { answers.remove(0) }
    }
}

fn entry(at: u32, name: &str, text: &str) -> Action {
    let mut action = Action::new(format!("s1a1e{at}"), Kind::Type { text: text.into(), secret: false, vault: None });
    action.label = name.into();
    action.target = Some(Target { id: at, role: "textbox".into(), name: name.into(), ..Target::default() });
    action.entry = Some(Entry { of: "s1a1".into(), ..Default::default() });
    action
}

fn three() -> Vec<Action> {
    vec![entry(1, "Name", "Ada"), entry(2, "City", "Bend"), entry(3, "State", "Oregon")]
}

/// The tab after it filled in `actions` on a page that answers so, what was told of each, and what the page was asked.
fn filled(answers: Vec<Result<Value, PageError>>, actions: &[Action], with: impl FnOnce(Tab) -> Tab) -> (Vec<ActionResult>, Vec<Value>) {
    let (mut page, asked) = Scripted::new(true);
    page.fills.answers = Mutex::new(answers);
    let mut tab = with(tab_on(page));
    tab.observe(false).unwrap();
    let results = tab.act(actions).unwrap();
    let asked = asked.lock().unwrap().iter().filter_map(|line| serde_json::from_str(line.strip_prefix("fill ")?).ok()).collect();
    (results, asked)
}

fn errors(results: &[ActionResult]) -> Vec<&str> {
    results.iter().map(|result| result.error.as_str()).collect()
}

/// A call answers within a second or two, and the rest of a long form is asked for again: each control that is at its end goes
/// along with what became of it, to be read back, and each other one with how long it was waited for.
#[test]
fn a_long_form_is_asked_for_until_each_control_is_at_its_end() {
    let waits = json!({"more": true, "waited": 900, "why": "it is disabled"});
    let (results, asked) = filled(
        vec![
            Ok(json!([{"holds": true}, {"more": true}, waits])),
            Ok(json!([{"holds": true}, {"holds": true, "picked": "Bend, Oregon", "near": true}, {"more": true, "waited": 1900}])),
            Ok(json!([{"holds": true, "marks": "Too short."}, {"holds": true, "was": true}, {"why": "it is disabled"}])),
        ],
        &three(),
        |tab| tab,
    );
    assert_eq!(asked.len(), 3);
    assert_eq!(asked[0]["entries"][0], json!({"id": 1, "role": "textbox", "name": "Name", "kind": "type", "text": "Ada"}));
    assert_eq!((&asked[1]["entries"][0]["done"], &asked[1]["entries"][2]["more"]), (&json!({"holds": true}), &waits));
    assert_eq!((&asked[2]["entries"][1]["done"]["picked"], &asked[2]["entries"][1]["more"]), (&json!("Bend, Oregon"), &Value::Null));
    assert_eq!(errors(&results), ["", "", "it is disabled"]);
    // What is told is what the page said last.
    assert_eq!((results[0].proved, results[0].detail.as_str()), (false, "the page says of it: \"Too short.\""));
    assert!(results[1].proved && results[1].skipped);
}

/// An answer the page refused is asked for anew, and only that one: the others are left alone where they hold already.
#[test]
fn an_answer_that_is_to_be_given_anew_says_so_to_the_page() {
    let mut actions = three();
    actions[1].entry.as_mut().unwrap().anew = true;
    let (_, asked) = filled(vec![Ok(json!([{"holds": true}, {"holds": true}, {"holds": true}]))], &actions, |tab| tab);
    assert_eq!(asked[0]["entries"].as_array().unwrap().iter().map(|entry| &entry["anew"]).collect::<Vec<_>>(), [&Value::Null, &json!(true), &Value::Null]);
}

/// A page that brings no control to its end, call after call, is given up, with what it said last.
#[test]
fn a_page_that_gets_nowhere_is_given_up() {
    let stuck = json!([{"more": true, "why": "it offers no option yet"}, {"more": true}]);
    let (results, asked) = filled(vec![Ok(stuck); 9], &three()[..2], |tab| tab);
    assert_eq!(asked.len(), 3);
    assert_eq!(errors(&results), ["it offers no option yet", "the page did not get to it"]);
    assert!(results.iter().all(|result| !result.ok && !result.skipped));
}

/// A page that goes away in the middle: what was done until then is told, and the rest is not said to be done.
#[test]
fn what_was_filled_before_the_page_went_away_is_told() {
    let gone = PageError::new("the page is another one");
    let (results, _) = filled(vec![Ok(json!([{"holds": true}, {"more": true}])), Err(gone)], &three()[..2], |tab| tab);
    assert!(results[0].ok && results[0].proved);
    assert_eq!(results[1].error, "the page went away while it was filled in: the page is another one");
}

/// The person takes the page in the middle of a form: nothing more is asked of it, and what was not reached is left for a fresh look.
#[test]
fn the_person_taking_the_page_ends_a_fill() {
    let (mut page, asked) = Scripted::new(true);
    let hand = Hand::default();
    page.fills = Fills { answers: Mutex::new(vec![Ok(json!([{"holds": true}, {"more": true}, {"more": true}]))]), hand: Some(hand.clone()) };
    let mut tab = Tab::new(Box::new(page), Pace::default().with_hand(Some(hand)), Teller::new(|_| {}));
    tab.observe(false).unwrap();
    let results = tab.act(&three()).unwrap();
    assert_eq!(asked.lock().unwrap().iter().filter(|line| line.starts_with("fill ")).count(), 1);
    assert_eq!(results.iter().map(|result| (result.ok, result.skipped)).collect::<Vec<_>>(), [(true, false), (false, true), (false, true)]);
    assert!(results[2].error.contains("fresh look"), "{}", results[2].error);
}

/// A gate that holds one control of a form holds that one: the page is asked for the others. A run that only reads asks for none.
#[test]
fn a_gate_holds_the_entry_it_refuses_and_a_reading_run_fills_nothing() {
    struct Not(&'static str);
    impl Judge for Not {
        fn judge(&self, action: &Action, _page: &str, _document: Option<&(String, String)>) -> Result<Option<String>, String> {
            Ok((action.label == self.0).then(|| "refused by the gate".to_owned()))
        }
    }
    let both = json!([{"holds": true}, {"holds": true}]);
    let (results, asked) = filled(vec![Ok(both)], &three(), |tab| tab.with_judge(Some(Box::new(Not("City")))));
    assert_eq!(errors(&results), ["", "refused by the gate", ""]);
    assert_eq!(asked[0]["entries"].as_array().unwrap().iter().map(|entry| entry["name"].as_str().unwrap()).collect::<Vec<_>>(), ["Name", "State"]);
    let (results, asked) = filled(vec![], &three(), |tab| tab.reading_only(true));
    assert!(asked.is_empty() && results.iter().all(|result| result.error.contains("Read only")), "{results:?}");
}

/// The person is told once that the form is filled in, whatever its length, and nothing planned for the page before the fill is
/// done on the one after it.
#[test]
fn a_fill_is_told_once_and_ends_what_was_planned_with_it() {
    let (mut page, asked) = Scripted::new(true);
    page.fills.answers = Mutex::new(vec![Ok(json!([{"holds": true}, {"holds": true}, {"holds": true}]))]);
    let told = Arc::new(Mutex::new(Vec::new()));
    let kept = told.clone();
    let mut tab = Tab::new(Box::new(page), Pace::default(), Teller::new(move |told| kept.lock().unwrap().push(format!("{told:?}"))));
    tab.observe(false).unwrap();
    told.lock().unwrap().clear();
    let mut actions = three();
    actions.push(Action::new("a2", Kind::Key { keys: "Enter".into() }));
    let results = tab.act(&actions).unwrap();
    assert_eq!(told.lock().unwrap().iter().filter(|told| told.contains("Filling in the form")).count(), 1, "{told:?}");
    assert!(results[3].skipped && !asked.lock().unwrap().iter().any(|line| line.starts_with("input")), "{results:?}");
}
