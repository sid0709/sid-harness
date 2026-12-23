use super::*;
use crate::observe::PageLoad;
use crate::page::{PageMap, PageNode};
use crate::testing::{Asked, Never, Recording, Sequenced};

/// A form of a few controls, each with what it holds: a city, a private number, a region to choose, a box that agrees to the terms and
/// the button that sends it.
fn form(held: [&str; 4], results: Vec<ActionResult>) -> Observation {
    let node = |id: u32, role: &str, name: &str, value: &str| PageNode {
        id,
        role: role.into(),
        name: name.into(),
        kind: if role == "textbox" { "text".into() } else { String::new() },
        value: if role == "checkbox" { String::new() } else { value.into() },
        states: if role == "checkbox" && !value.is_empty() { vec!["checked".into()] } else { vec![] },
        x: 5.,
        y: 8. * f64::from(id),
        w: 60.,
        h: 6.,
        ..Default::default()
    };
    Observation {
        url: "https://forms.example/order".into(),
        load: Some(PageLoad { drawn: true, idle: true, ..Default::default() }),
        page: Some(PageMap { nodes: vec![node(1, "textbox", "City", held[0]), node(2, "textbox", "National ID", held[1]), node(3, "combobox", "Region", held[2]), node(4, "checkbox", "I agree", held[3]), node(5, "button", "Send", "")] }),
        results,
        ..look()
    }
}

/// What the browser says of an entry: it holds what it was given, or why it does not.
fn result(id: &str, why: &str) -> ActionResult {
    ActionResult { id: id.into(), ok: why.is_empty(), proved: why.is_empty(), error: why.into(), ..Default::default() }
}

fn dom(goal: &str) -> Task {
    let mut task = Task::new(goal).with_autonomy(Autonomy::Auto);
    task.mode = crate::task::Mode::Dom;
    task
}

const FILL_AND_SEND: &str = r#"{"status":"working","message":"Filling in the order.","actions":[
    {"kind":"fill","entries":[{"target":1,"value":"River"},{"target":3,"value":"North"},{"target":4,"value":true}],"check":null},
    {"kind":"click","target":5,"label":"Send","commit":"send","check":"the order is confirmed"}]}"#;

/// One answer fills the form and sends it: the browser says what each control holds, so neither the model nor the checker is asked
/// between the two, and what became of the fill is one line.
#[test]
fn a_form_filled_and_proved_is_sent_with_no_call_between() {
    let (model, calls) = Recording::new(FILL_AND_SEND);
    let agent = Agent::new(Config::default(), model).with_decider(Box::new(Never));
    let id = agent.start(dom("Order it"), Profile::default());
    let step = agent.step(&id, form(["", "", "", ""], vec![])).unwrap();
    assert_eq!(step.actions.iter().map(|action| action.id.as_str()).collect::<Vec<_>>(), ["s1a1e1", "s1a1e2", "s1a1e3"], "{:?}", step.dropped);
    assert!(step.actions.iter().all(|action| !action.hold_on_change && action.entry.is_some()));
    let filled = vec![result("s1a1e1", ""), result("s1a1e2", ""), ActionResult { detail: "checked: false → true".into(), ..result("s1a1e3", "") }];
    let step = agent.step(&id, form(["River", "", "North", "on"], filled)).unwrap();
    assert_eq!(step.actions.iter().map(|action| action.id.as_str()).collect::<Vec<_>>(), ["s1a2"], "{step:?}");
    assert_eq!(calls.lock().unwrap().len(), 1);
    let session = agent.session(&id).unwrap();
    let s = session.lock().unwrap();
    assert_eq!(s.carried.iter().map(|result| (result.id.as_str(), result.detail.as_str())).collect::<Vec<_>>(), [("s1a1", "filled in: 3 controls hold what you gave")]);
    assert_eq!(s.ledger.iter().map(|fill| (fill.label.as_str(), fill.value.as_str())).collect::<Vec<_>>(), [("City", "River"), ("Region", "North")]);
    assert_eq!(s.memory.turns()[0].summary, "step 1: Filling in the order. [fill \"City\", \"Region\", \"I agree\"; click at 35,43]");
    assert_eq!((s.planned, s.sent), (2, 2));
}

/// A control that did not take its value keeps the form from being sent, and the model reads which one and why, once.
#[test]
fn a_control_that_does_not_hold_its_value_keeps_the_form_from_being_sent() {
    let (model, seen) = Sequenced::new(&[FILL_AND_SEND]);
    let agent = Agent::new(Config::default(), model).with_decider(Asked::of(&[]).0);
    let id = agent.start(dom("Order it"), Profile::default());
    agent.step(&id, form(["", "", "", ""], vec![])).unwrap();
    let why = "no option of the list is \"North\"; it has \"Upper\", \"Lower\"";
    agent.step(&id, form(["River", "", "", "on"], vec![result("s1a1e1", ""), result("s1a1e2", why), result("s1a1e3", "")])).unwrap();
    let told = seen.lock().unwrap()[1].clone();
    assert!(told.contains("- s1a1 failed: 2 of 3 controls hold what you gave, and these do not: combobox \"Region\": no option of the list is \"North\"; it has \"Upper\", \"Lower\"\n"), "{told}");
    assert!(told.contains("You planned 2 actions: 1 ran, 1 did not. The last actions failed: s1a1 (its result names the controls)."), "{told}");
    assert_eq!(told.matches("no option of the list").count(), 1, "said once: {told}");
    // Part of the form was filled: the step was no failure that ends a run when it comes again.
    assert!(!told.contains("An action failed. Use the live result"), "{told}");
    // The same fill again, with nothing left to do but the one control that will not take its value, is one.
    let again = |id: &str, ok: bool| ActionResult { skipped: ok, ..result(id, if ok { "" } else { why }) };
    agent.step(&id, form(["River", "", "", "on"], vec![again("s2a1e1", true), again("s2a1e2", false), again("s2a1e3", true)])).unwrap();
    assert!(seen.lock().unwrap()[2].contains("An action failed. Use the live result"));
}

/// A detail the person is asked about each time, and a box that agrees in their name, are each held by themselves: the rest of the
/// form is filled meanwhile, and nothing that follows the fill goes out.
#[test]
fn an_entry_the_person_must_allow_waits_alone() {
    use crate::vault::{Field, Policy, Vault};
    let reply = r#"{"status":"working","message":"Filling.","actions":[
        {"kind":"fill","entries":[{"target":2,"vault":"national_id"},{"target":4,"value":true,"commit":"attest"},{"target":1,"value":"River"},{"target":3,"value":"North"}],"check":null},
        {"kind":"click","target":5,"label":"Send","commit":"send","check":null}]}"#;
    let (model, _) = Recording::new(reply);
    let (decider, _) = Asked::of(&[]);
    let agent = Agent::new(Config::default(), model).with_decider(decider);
    let profile = Profile::new("The person is B.").with_vault(Vault { fields: vec![Field::new("national_id", "National ID number", "12-34", Policy::Ask, true)], ..Default::default() });
    let id = agent.start(dom("Order it").with_autonomy(Autonomy::Ask), profile);
    let step = agent.step(&id, form(["", "", "", ""], vec![])).unwrap();
    assert_eq!(step.actions.iter().map(|action| action.id.as_str()).collect::<Vec<_>>(), ["s1a1e3", "s1a1e4"], "{:?}", step.dropped);
    assert_eq!(step.questions.iter().map(|question| (question.vault.as_deref(), question.allows)).collect::<Vec<_>>(), [(Some("national_id"), None), (None, Some(Irreversible::Attest))]);
    assert!(agent.session(&id).unwrap().lock().unwrap().plan.is_empty(), "the button that sends waits for the answers");
}

/// What earlier steps filled in is a line of names in the history. A secret stands in none of the files the run leaves; the model has
/// it still in the answer it gave, since a password it made up is to be typed again on the next page.
#[test]
fn the_history_keeps_a_fill_short_and_the_files_no_secret() {
    let dir = std::env::temp_dir().join(format!("harness-trace-fill-{}", std::process::id()));
    let entries: Vec<String> = ["\"target\":1,\"value\":\"River\"", "\"target\":2,\"value\":\"77-12\",\"secret\":true"].iter().map(|entry| format!("{{{entry}}}")).collect();
    let reply = format!(r#"{{"status":"working","message":"Filling in 77-12.","memo":"The number is 77-12.","actions":[{{"kind":"fill","entries":[{}],"check":null}}]}}"#, entries.join(","));
    let (model, calls) = Recording::new(&reply);
    let agent = Agent::new(Config::default(), model).with_decider(Asked::of(&[]).0).with_trace_dir(&dir);
    let id = agent.start(dom("Fill it in"), Profile::default());
    agent.step(&id, form(["", "", "", ""], vec![])).unwrap();
    agent.step(&id, form(["River", "", "", ""], vec![result("s1a1e1", ""), result("s1a1e2", "")])).unwrap();
    let calls = calls.lock().unwrap();
    let said: String = calls[1].iter().map(|message| message.text.as_str()).collect::<Vec<_>>().join("\n");
    assert!(said.contains("s1a1 done (filled in: 2 controls hold what you gave)") && said.contains("- National ID: [private]"), "{said}");
    let answered = calls[1].iter().find(|message| message.role == crate::ports::Role::Assistant).unwrap();
    assert!(answered.text.contains(r#""value":"77-12""#), "{}", answered.text);
    let mut left = 0;
    for file in std::fs::read_dir(dir.join(&id)).unwrap() {
        let path = file.unwrap().path();
        let text = String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned();
        assert!(!text.contains("77-12"), "{}", path.display());
        left += usize::from(text.contains("[private]"));
    }
    assert!(left >= 4, "the entries, the calls and the state say that something stood there: {left}");
    std::fs::remove_dir_all(&dir).unwrap();
}
