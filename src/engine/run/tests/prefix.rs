//! What a provider's cache can give a run: the part of each prompt that is the prompt before it, from the first byte on.

use std::sync::{Arc, Mutex};

use super::*;
use crate::page::{PageMap, PageNode};
use crate::tools::Tool;

/// One call as the provider reads it: the form of the reply, then the messages, each with whether it ends a part to cache; and how much
/// of the last one, the look, the next call is to repeat.
struct Call(Vec<(String, bool)>, usize);

impl Call {
    fn bytes(&self) -> String {
        self.0.iter().map(|(text, _)| text.as_str()).collect()
    }

    /// Everything but the last message, which is the look the call was made for.
    fn before_the_look(&self) -> usize {
        self.0[..self.0.len() - 1].iter().map(|(text, _)| text.len()).sum()
    }

    /// Everything the next call is to repeat: all before the look, and what the history keeps of it.
    fn before_the_page(&self) -> usize {
        let look = &self.0.last().unwrap().0;
        self.before_the_look() + look.find("Step ").unwrap() + self.1
    }

    /// The form of the reply and the standing instruction.
    fn standing(&self) -> usize {
        self.0[..2].iter().map(|(text, _)| text.len()).sum()
    }

    fn marked(&self) -> Vec<&str> {
        self.0.iter().filter(|(_, marked)| *marked).map(|(text, _)| text.as_str()).collect()
    }
}

/// Fills in a form of many pages, one click a step, and keeps every call; asked for a summary of its history it writes one at once.
struct Filling(Arc<Mutex<Vec<Call>>>);

impl Model for Filling {
    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        if request.schema_name == crate::summary::SCHEMA_NAME {
            return Ok(ModelResponse { content: r#"{"summary":"The first pages of the form are filled in."}"#.into(), ..Default::default() });
        }
        let mut calls = self.0.lock().unwrap();
        let mut parts = vec![(request.schema.to_string(), false)];
        parts.extend(request.messages.iter().map(|m| (format!("\n<{:?}>\n{}{}", m.role, m.text, m.images.concat()), m.cache)));
        calls.push(Call(parts, request.messages.last().unwrap().kept));
        let n = calls.len();
        let reply = serde_json::json!({
            "status": "working", "message": format!("Filling in page {n}."), "observation": format!("Page {n} of the form is shown."),
            "memo": format!("Pages 1 to {n} are filled in, with 4 River Lane for the address."), "answer": "The form is filled in as far as it goes.",
            "actions": [{"kind": "click", "target": 2, "label": "Next", "commit": "next"}]
        });
        Ok(ModelResponse { content: reply.to_string(), ..Default::default() })
    }
    fn name(&self) -> &str {
        "filling"
    }
}

/// The look at page `n` of the form, after the click of the step before.
fn page(n: u32) -> Observation {
    let node = |id: u32, role: &str, name: String| PageNode { id, role: role.into(), name, x: 10.0, y: 2.0 * id as f64, w: 60.0, h: 2.0, ..Default::default() };
    let mut nodes = vec![node(1, "heading", format!("Delivery form, page {n}")), node(2, "button", "Next".into())];
    nodes.extend((3..40).map(|id| node(id, "textbox", format!("Question {id} of page {n}, answered in a word or two"))));
    let done = ActionResult { id: format!("s{}a1", n - 1), ok: true, ..Default::default() };
    Observation { url: format!("https://form.example.com/{n}"), title: format!("Page {n}"), page: Some(PageMap { nodes }), results: if n > 1 { vec![done] } else { Vec::new() }, ..look() }
}

/// A task at the form for a run that has a connected tool.
fn task() -> Task {
    let mut task = Task::new("fill in the delivery form");
    task.mode = crate::task::Mode::Dom;
    task.browser.read_pages = true;
    task.tools.push(Tool { id: "notes".into(), title: "Notes".into(), description: "Reads the person's notes.".into(), kind: crate::resource::ResourceKind::App, reaches: Vec::new() });
    task
}

/// The pictures of the form's pages are all alike, which is no reason to end this run.
fn config() -> Config {
    Config { max_stale: 100, ..Config::default() }
}

/// A run that is shown `steps` pages of the form, with `between` done before each. Every call it made.
fn calls(config: Config, task: Task, steps: u32, between: impl Fn(&Agent, &str, u32)) -> Vec<Call> {
    calls_of(config, task, steps, between, page)
}

/// The same, with what the run is shown at each step.
fn calls_of(config: Config, task: Task, steps: u32, between: impl Fn(&Agent, &str, u32), shown: impl Fn(u32) -> Observation) -> Vec<Call> {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let agent = Agent::new(config, Box::new(Filling(calls.clone())));
    let id = agent.start(task, Profile::default());
    for n in 1..=steps {
        between(&agent, &id, n);
        agent.step(&id, shown(n)).unwrap();
    }
    drop(agent);
    Arc::into_inner(calls).unwrap().into_inner().unwrap()
}

/// How many bytes two calls share from the first on.
fn shared(before: &Call, now: &Call) -> usize {
    before.bytes().bytes().zip(now.bytes().bytes()).take_while(|(a, b)| a == b).count()
}

/// The share of each call that the one before it holds, printed for whoever wants the figures (`--nocapture`).
fn told(calls: &[Call]) -> Vec<usize> {
    calls.windows(2).enumerate().map(|(n, pair)| {
        let (same, all) = (shared(&pair[0], &pair[1]), pair[1].bytes().len());
        println!("call {:>2}: {all:>6} bytes, {same:>6} as in the call before ({} in 100)", n + 2, 100 * same / all);
        same
    }).collect()
}

/// A step adds to the prompt and changes nothing of it: the person's words, a note, the memo and the last look's results come with the
/// look they came with, and stand in the history as they were told. The page comes after them, so they are read back at the next step.
#[test]
fn a_step_leaves_every_byte_before_the_last_look_as_it_was() {
    let calls = calls(config(), task(), 12, |agent, id, n| {
        if n == 5 {
            agent.say(id, "Leave it at the door, please.").unwrap();
        }
    });
    assert_eq!(calls.len(), 12);
    let same = told(&calls);
    for (n, pair) in calls.windows(2).enumerate() {
        assert!(pair[0].1 > 0 && same[n] >= pair[0].before_the_page(), "call {}: {} of {}", n + 2, same[n], pair[0].before_the_page());
        // A provider that caches only where it is told to finds the place the call before marked.
        assert_eq!(pair[0].marked().last(), pair[1].marked().iter().rev().nth(1), "call {}", n + 2);
    }
}

/// While a run works with something else and its page stays as it was, the page is sent once and pointed to after that: what is new in
/// each call is a small part of the page's own size. The page that comes after is sent whole again, and leaves the one before it where it
/// stands: more was said after it than it is long, and all of that would be new without it.
#[test]
fn a_page_that_stays_as_it_was_is_sent_once() {
    let stays = |n: u32| if n < 3 { n } else if n < 9 { 3 } else { n };
    let calls = calls_of(config(), task(), 10, |_, _, _| {}, |n| Observation { results: page(n).results, ..page(stays(n)) });
    let map = "Question 7 of page 3, answered in a word or two";
    for (at, call) in calls.iter().enumerate() {
        let n = at + 1;
        let (last, before) = call.0.split_last().unwrap();
        let held = before.iter().filter(|(text, _)| text.contains(map)).count();
        assert_eq!((held, last.0.contains(map)), (usize::from(n >= 4), n == 3), "call {n}");
        assert_eq!(last.0.contains("has not changed since step 3"), (4..9).contains(&n), "call {n}");
    }
    let same = told(&calls);
    let page_bytes = calls[2].0.last().unwrap().0.len();
    // The call after the page came reads it back already, and those after it all but what the last step added.
    for n in 4..9 {
        let new = calls[n - 1].bytes().len() - same[n - 2];
        assert!(new * 2 < page_bytes, "call {n}: {new} new bytes, the page has {page_bytes}");
    }
    for n in 9..=10 {
        assert!(same[n - 2] >= calls[n - 2].before_the_page(), "call {n}");
    }
}

/// A fold makes the history new once, and leaves the standing instruction; the summary that stands for it was written ahead.
#[test]
fn a_fold_costs_one_call_its_history_and_none_its_standing_instruction() {
    let standing = calls(config(), task(), 1, |_, _, _| {})[0].standing();
    let config = Config { history_tokens: 3_000, ..config() };
    let calls = calls(config, task(), 24, |_, _, _| std::thread::sleep(std::time::Duration::from_millis(5)));
    let same = told(&calls);
    let new: Vec<usize> = calls.windows(2).enumerate().filter(|(n, pair)| same[*n] < pair[0].before_the_look()).map(|(n, _)| n).collect();
    assert!((1..=2).contains(&new.len()), "made new at the calls {new:?}");
    assert!(new.iter().all(|n| same[*n] >= standing), "{new:?}: {same:?}");
}

/// The last word is asked of the run with the prompt of its steps, so what the steps have paid for is read back once more.
#[test]
fn the_last_word_of_a_run_is_asked_with_the_prompt_of_its_steps() {
    let mut task = task();
    task.persistence.max_steps = 5;
    let calls = calls(config(), task, 6, |_, _, _| {});
    let same = told(&calls);
    let [.., before, last] = calls.as_slice() else { panic!("{} calls", calls.len()) };
    assert!(last.0.last().unwrap().0.contains("The run is ending now"));
    assert!(*same.last().unwrap() >= before.before_the_look(), "{same:?}");
    assert_eq!(before.marked().last(), last.marked().iter().rev().nth(1));
}

/// What a run comes to know of its task while it goes on (its request, read while it began by its tools; a yes of the person's) is told
/// with the look it comes with, and the instruction stays as it was sent: a line of it that changed made all that came after it new.
#[test]
fn what_a_run_learns_of_its_task_leaves_all_that_was_sent_as_it_was() {
    let calls = calls(config(), task(), 9, |agent, id, n| match n {
        4 => {
            let sheet = crate::intake::Sheet { done_when: "the form is sent".into(), requirements: vec!["the parcel is left at the door".into()], ..Default::default() };
            agent.apply_checks(id, &sheet).unwrap();
        }
        7 => agent.session(id).unwrap().lock().unwrap().allow(Irreversible::Send, Allowance::Auto),
        _ => {}
    });
    let same = told(&calls);
    for (n, pair) in calls.windows(2).enumerate() {
        assert!(same[n] >= pair[0].before_the_page(), "call {}: {} of {}", n + 2, same[n], pair[0].before_the_page());
    }
    for (n, told, before) in [
        (4, "- the parcel is left at the door", None),
        (7, "# What the person allows\n- send (submit, send, apply, place an order): allowed", Some("- send (submit, send, apply, place an order): ask first")),
    ] {
        for (at, call) in calls.iter().enumerate() {
            let holds = call.0.iter().filter(|(text, _)| text.contains(told)).count();
            assert_eq!(holds, usize::from(at + 1 >= n), "call {}: {told}", at + 1);
        }
        let look = &calls[n - 1].0.last().unwrap().0;
        let changed = look.split_once("Your instructions have changed. From now on these lines hold:\n").unwrap_or_else(|| panic!("call {n}: {look}")).1;
        assert!(changed.contains(told), "{changed}");
        // What held before and is told otherwise is named too.
        assert!(before.is_none_or(|line| changed.split_once("And these lines of them hold no more:\n").unwrap().1.contains(line)), "{changed}");
    }
}

/// A fold makes the history new to the provider whatever stands before it, so the instruction goes out then as it is by then, and the
/// changes that went away with their steps are in it.
#[test]
fn a_fold_sends_the_instruction_as_it_is_by_then() {
    let allowed = "- send (submit, send, apply, place an order): allowed";
    let config = Config { history_tokens: 4_000, ..config() };
    let calls = calls(config, task(), 24, |agent, id, n| {
        std::thread::sleep(std::time::Duration::from_millis(5));
        if n == 3 {
            agent.session(id).unwrap().lock().unwrap().allow(Irreversible::Send, Allowance::Auto);
        }
    });
    let folded = |call: &Call| call.0[2].0.contains("Earlier in this run");
    assert!(calls.iter().any(folded));
    for (at, call) in calls.iter().enumerate().skip(3) {
        assert_eq!(call.0[1].0.contains(allowed), folded(call), "call {}", at + 1);
        assert!(call.0.iter().any(|(text, _)| text.contains(allowed)), "call {}: it is told somewhere", at + 1);
    }
}

/// One look can bring more than the budget (a tool's long answer). The history stays whole while its summary is written, for a few looks
/// at the most, and is folded once: it was folded into lines at once, and made new again when the summary came.
#[test]
fn a_history_far_from_its_budget_that_one_look_takes_past_it_is_folded_once() {
    let config = Config { history_tokens: 4_000, ..config() };
    let calls = calls_of(config, task(), 14, |_, _, _| std::thread::sleep(std::time::Duration::from_millis(5)), |n| {
        let mut look = page(n);
        if n == 6 {
            look.notes.push("a long note of the browser. ".repeat(700));
        }
        look
    });
    let same = told(&calls);
    let new: Vec<usize> = calls.windows(2).enumerate().filter(|(n, pair)| same[*n] < pair[0].before_the_look()).map(|(n, _)| n + 2).collect();
    assert_eq!(new.len(), 1, "made new at the calls {new:?}");
    assert!(calls.last().unwrap().0[2].0.contains("The first pages of the form are filled in."), "behind the summary, not lines");
}

/// A run that fills in a page is sent the page once, and then what its work has changed on it: each look tells all that differs from that
/// one map, whatever the looks between them told. A plan that names what the page does not have has the page sent whole again.
#[test]
fn a_page_the_run_works_on_is_sent_once_and_then_by_what_has_changed() {
    let form = |n: u32| {
        let mut look = page(1);
        let nodes = &mut look.page.as_mut().unwrap().nodes;
        // Every step fills in one more field; the fifth brings a new one.
        for id in 3..2 + n {
            nodes[id as usize - 1].value = format!("answer {id}");
        }
        if n >= 5 {
            nodes.push(PageNode { id: 77, role: "textbox".into(), name: "What else is there to say".into(), x: 10.0, y: 90.0, w: 60.0, h: 2.0, ..Default::default() });
        }
        Observation { results: page(n).results, ..look }
    };
    let calls = calls_of(config(), task(), 7, |_, _, _| {}, form);
    let whole = "Question 30 of page 1, answered in a word or two";
    for (at, call) in calls.iter().enumerate().skip(1) {
        let (look, before) = call.0.split_last().unwrap();
        let n = at as u32 + 1;
        assert_eq!(before.iter().filter(|(text, _)| text.contains(whole)).count(), 1, "call {n}");
        assert!(look.0.contains("The page is as the map given whole at step 1 tells it") && !look.0.contains(whole), "call {n}: {}", look.0);
        for id in 3..2 + n {
            assert!(look.0.contains(&format!("~ textbox[{id}] \"Question {id} of page 1, answered in a word or two\" value=\"answer {id}\"")), "call {n}: {}", look.0);
        }
        assert_eq!(look.0.contains("+ textbox[77] \"What else is there to say\""), n >= 5, "call {n}");
        assert!(before.iter().all(|(text, _)| !text.contains("\n~ ")), "call {n}: what changed is told by the newest look alone");
    }
    // The button named at every step is on the page. One that is not has the page sent whole.
    let missing = calls_of(config(), task(), 4, |_, _, _| {}, |n| {
        let mut look = form(n);
        if n == 2 {
            look.page.as_mut().unwrap().nodes.retain(|node| node.id != 2);
        }
        look
    });
    let sent: Vec<bool> = missing.iter().map(|call| call.0.last().unwrap().0.contains(whole)).collect();
    assert_eq!(sent, [true, false, true, false]);
}
