use super::*;

/// A decider that fails whenever it is asked, and counts how often it was.
struct Failing(Arc<Mutex<usize>>);

impl crate::ports::Decider for Failing {
    fn decide(&self, _decision: crate::ports::Decision) -> Result<crate::ports::Verdicts, crate::ports::Error> {
        *self.0.lock().unwrap() += 1;
        Err(crate::ports::Error::new(crate::ports::ErrorKind::Other, "the decision model is away"))
    }
    fn name(&self) -> &str {
        "failing"
    }
}

/// A decider that answers whether the screen matches as `map` when the state it is shown is text only and as `picture`
/// when the state holds a picture, says no to the rest, and notes how many pictures each of its calls was shown.
struct ByPicture {
    map: f64,
    picture: f64,
    calls: Arc<Mutex<Vec<usize>>>,
}

impl crate::ports::Decider for ByPicture {
    fn decide(&self, decision: crate::ports::Decision) -> Result<crate::ports::Verdicts, crate::ports::Error> {
        let pictures = decision.state.iter().filter(|part| matches!(part, Part::Image(_))).count();
        self.calls.lock().unwrap().push(pictures);
        let matches = if pictures > 0 { self.picture } else { self.map };
        let answers = decision
            .questions
            .keys()
            .map(|key| (key.clone(), crate::ports::Answer { probability: Some(if key.as_str() == ASK_MATCHES { matches } else { 0.0 }), ..Default::default() }))
            .collect();
        Ok(crate::ports::Verdicts { answers, ..Default::default() })
    }
    fn name(&self) -> &str {
        "by-picture"
    }
}

/// A decider that answers each question as `map` lists it when it is shown text only and as `picture` lists it when it is
/// shown a picture, and no to what its list leaves out.
struct ByState {
    map: &'static [(&'static str, f64)],
    picture: &'static [(&'static str, f64)],
}

impl crate::ports::Decider for ByState {
    fn decide(&self, decision: crate::ports::Decision) -> Result<crate::ports::Verdicts, crate::ports::Error> {
        let pictures = decision.state.iter().filter(|part| matches!(part, Part::Image(_))).count();
        let table = if pictures > 0 { self.picture } else { self.map };
        let answers = decision
            .questions
            .keys()
            .map(|key| {
                let probability = table.iter().find(|(asked, _)| asked == key).map_or(0.0, |(_, probability)| *probability);
                (key.clone(), crate::ports::Answer { probability: Some(probability), ..Default::default() })
            })
            .collect();
        Ok(crate::ports::Verdicts { answers, ..Default::default() })
    }
    fn name(&self) -> &str {
        "by-state"
    }
}

#[test]
fn what_covers_the_page_and_whether_it_loads_are_the_pictures_word_once_it_is_asked() {
    // Apple's sign-up form in the debug relay's run of 2026-12-21 09:30: the map's checker took the form's image
    // challenge further down the page for a wall, the picture saw nothing in the way.
    let apple = ByState { map: &[(ASK_MATCHES, 1.0), (ASK_BLOCKED, 0.70)], picture: &[(ASK_MATCHES, 0.97), (ASK_BLOCKED, 0.01)] };
    let t = Thresholds::default();
    let expect = "the Last Name field shows Wang";
    let (verdict, _, asked) = ask_screen(&apple, &t, "jpeg", Some("map"), "", expect, true, 0).unwrap();
    assert!(asked, "the map did not settle it: the picture is asked");
    assert_eq!((verdict.matches, verdict.blocked), (1.0, 0.01));
    assert_eq!(judge(verdict, &t, 0), Outcome::Continue);
    // A run with no picture to ask keeps the map's doubt.
    let (verdict, _, asked) = ask_screen(&apple, &t, "jpeg", Some("map"), "", expect, false, 0).unwrap();
    assert!(!asked);
    assert!(matches!(judge(verdict, &t, 0), Outcome::Look(_)));
    // A picture that sees a dialog over the page still says so, whatever the map holds.
    let dialog = ByState { map: &[(ASK_MATCHES, 1.0), (ASK_BLOCKED, 0.30)], picture: &[(ASK_MATCHES, 0.95), (ASK_BLOCKED, 0.90)] };
    let (verdict, _, _) = ask_screen(&dialog, &t, "jpeg", Some("map"), "", expect, true, 0).unwrap();
    assert!(matches!(judge(verdict, &t, 0), Outcome::Look(_)), "{verdict:?}");
    // A picture that shows the page still loading is waited for.
    let loading = ByState { map: &[(ASK_MATCHES, 1.0), (ASK_BLOCKED, 0.21), (ASK_LOADING, 0.36)], picture: &[(ASK_MATCHES, 0.97), (ASK_BLOCKED, 0.12), (ASK_LOADING, 0.83)] };
    let (verdict, _, _) = ask_screen(&loading, &t, "jpeg", Some("map"), "", expect, true, 0).unwrap();
    assert_eq!(judge(verdict, &t, 0), Outcome::Wait);
}

/// A hybrid task: the model reads the page map, and the screenshot is there for what the map misses.
fn hybrid() -> Task {
    let mut task = task();
    task.mode = crate::task::Mode::Hybrid;
    task
}

/// A task whose model reads the page map and has no picture beside it.
fn dom() -> Task {
    let mut task = task();
    task.mode = crate::task::Mode::Dom;
    task
}

/// A look at a code in eight boxes with no label, each 8 by 10 pixels on an 80 by 60 screen; `typed` says
/// what the first boxes hold, `focused` which has the keyboard according to the map.
fn code(typed: &str, focused: Option<usize>, done: &[&str]) -> Observation {
    let mut obs = look_at(true, done);
    obs.page = Some(crate::page::PageMap {
        nodes: (0..8)
            .map(|i| crate::page::PageNode {
                id: 1 + i as u32,
                role: "textbox".into(),
                value: typed.chars().nth(i).map(String::from).unwrap_or_default(),
                states: if focused == Some(i) { vec!["focused".into()] } else { vec![] },
                x: 2.0 + 9.0 * i as f64,
                y: 20.0,
                w: 8.0,
                h: 10.0,
                ..Default::default()
            })
            .collect(),
    });
    obs
}

/// The model clicks the second box, and then the third: the checks are in the harness's short form. The first is asked because no typing
/// comes after it: a click that only readies a box for the typing keeps no check (`drop_opening_checks`).
const FOCUS_PLAN: &str = r#"{"status":"working","message":"Marking the boxes.","actions":[
        {"kind":"click","target":2,"check":"[2] focused"},
        {"kind":"click","target":3,"check":"[3] value=\"R\""}]}"#;

/// The model clicks the second box and types its character.
const CODE_PLAN: &str = r#"{"status":"working","message":"Typing the code.","actions":[
        {"kind":"click","target":2,"check":"[2] focused"},
        {"kind":"type","text":"R","secret":true,"check":"[2] value=\"R\""}]}"#;

#[test]
fn a_check_in_the_short_form_is_read_by_the_decision_model_with_what_the_map_holds_beside_it() {
    let (model, seen) = Replying::new(FOCUS_PLAN);
    let (decider, questions, states) = Asked::recording(&[(ASK_MATCHES, 1.0)]);
    let agent = Agent::new(Config::default(), model).with_decider(decider);
    let id = agent.start(hybrid(), Profile::default());
    let first = agent.step(&id, code("", None, &[])).unwrap();
    assert_eq!(ids(&first), ["s1a1"]);
    // The check was bound to the box by its place among the eight alike.
    assert_eq!(first.actions[0].check, "[textbox \"\" #2] focused");
    // The map does not say box 2 is focused. The harness does not take that for an answer: the decision model is asked, and
    // is shown what the map holds of the box as evidence.
    let second = agent.step(&id, code("", None, &["s1a1"])).unwrap();
    assert_eq!(ids(&second), ["s1a2"], "the decision model says yes: the next click goes out, no model asked");
    assert_eq!(second.number, 1);
    assert_eq!(seen.lock().unwrap().len(), 1);
    let (pictures, state) = states.lock().unwrap()[0].clone();
    assert_eq!(pictures, 0, "the map was enough for the decision model: no picture was shown");
    assert!(state.contains("The page map lists textbox \"\", with no state"), "{state}");
    let asked = questions.lock().unwrap().join("\n");
    assert!(asked.contains("the text box with no label, the second of several alike has the keyboard focus"), "{asked}");
    // The check on the next click is asked as well, and the plan being spent, the model looks.
    let third = agent.step(&id, code("R", Some(1), &["s1a2"])).unwrap();
    assert_eq!(third.number, 2);
    assert_eq!(states.lock().unwrap().len(), 2);
}

#[test]
fn a_map_that_does_not_settle_it_leaves_the_picture_to_say_so_in_hybrid_mode_only() {
    let (model, seen) = Replying::new(FOCUS_PLAN);
    let calls = Arc::new(Mutex::new(Vec::new()));
    let agent = Agent::new(Config::default(), model).with_decider(Box::new(ByPicture { map: 0.4, picture: 1.0, calls: calls.clone() }));
    let id = agent.start(hybrid(), Profile::default());
    agent.step(&id, code("", None, &[])).unwrap();
    let second = agent.step(&id, code("", None, &["s1a1"])).unwrap();
    assert_eq!(ids(&second), ["s1a2"], "the picture shows it: the next click goes out");
    assert_eq!(*calls.lock().unwrap(), vec![0, 1], "the map was put to the decision model first, then the picture");
    // The model is told, with its next look, that this control does not show its state in the map.
    let third = agent.step(&id, code("R", Some(1), &["s1a2"])).unwrap();
    assert_eq!(third.number, 2);
    assert!(seen.lock().unwrap()[1].contains("does not show its state in the map. Trust the screen for it, not the map."), "{}", seen.lock().unwrap()[1]);
    // A run whose model reads the map with no picture beside it has no picture to ask: its decision model's doubt stands. A click
    // that can be taken back is sent past it, and one that sends the form is not.
    let sends = FOCUS_PLAN.replace(r#""target":3,"#, r#""target":8,"label":"Send","commit":"send","#);
    for (plan, sent) in [(FOCUS_PLAN, true), (sends.as_str(), false)] {
        let (model, seen) = Replying::new(plan);
        let calls = Arc::new(Mutex::new(Vec::new()));
        let agent = Agent::new(Config::default(), model).with_decider(Box::new(ByPicture { map: 0.4, picture: 1.0, calls: calls.clone() }));
        let id = agent.start(dom(), Profile::default());
        agent.step(&id, code("", None, &[])).unwrap();
        let second = agent.step(&id, code("", None, &["s1a1"])).unwrap();
        assert_eq!(calls.lock().unwrap()[0], 0, "asked with the map alone");
        assert_eq!(second.number, if sent { 1 } else { 2 }, "the model looks before what cannot be taken back");
        let seen = seen.lock().unwrap();
        assert_eq!(seen.last().unwrap().contains("could not tell"), !sent, "{}", seen.last().unwrap());
    }
}

#[test]
fn a_decision_model_that_denies_it_gives_the_plan_up_and_says_so() {
    let (model, seen) = Replying::new(FOCUS_PLAN);
    let (decider, _, _) = Asked::recording(&[(ASK_MATCHES, 0.0), (ASK_CONTRADICTED, 0.95)]);
    let agent = Agent::new(Config::default(), model).with_decider(decider);
    let id = agent.start(hybrid(), Profile::default());
    agent.step(&id, code("", None, &[])).unwrap();
    // The map does not say the box is focused, and neither does the decision model: it is told so, whatever the map holds.
    let second = agent.step(&id, code("", Some(1), &["s1a1"])).unwrap();
    assert_eq!(second.number, 2, "the model looks");
    let seen = seen.lock().unwrap();
    assert!(seen[1].contains("The checker did not confirm the screen showed what you expected ([textbox \"\" #2] focused): the screen shows otherwise (0.95 against, 0.00 for)"), "{}", seen[1]);
    assert!(second.dropped.iter().any(|line| line.starts_with("s1a2 (click") && line.contains("not sent")), "{:?}", second.dropped);
}

/// The model clicks two boxes, each click a batch with its own check.
const CLICKS_PLAN: &str = r#"{"status":"working","message":"Marking the boxes.","actions":[
        {"kind":"click","target":2,"check":"[2] value=\"R\""},
        {"kind":"click","target":3,"check":"[3] value=\"w\""}]}"#;

#[test]
fn a_decision_model_that_cannot_be_asked_rests_the_checks_and_the_model_looks() {
    let (model, seen) = Replying::new(CLICKS_PLAN);
    let asked = Arc::new(Mutex::new(0));
    let agent = Agent::new(Config::default(), model).with_decider(Box::new(Failing(asked.clone())));
    let id = agent.start(hybrid(), Profile::default());
    assert_eq!(ids(&agent.step(&id, code("", None, &[])).unwrap()), ["s1a1"]);
    let second = agent.step(&id, code("", None, &["s1a1"])).unwrap();
    assert_eq!((second.number, *asked.lock().unwrap()), (2, 1), "the model looks");
    assert!(seen.lock().unwrap()[1].contains("The screen could not be checked"), "{}", seen.lock().unwrap()[1]);
    // The checks rest: the plan made meanwhile goes out whole, and nothing is asked of it.
    assert_eq!(ids(&second), ["s2a1", "s2a2"]);
    let third = agent.step(&id, code("", None, &["s2a1", "s2a2"])).unwrap();
    assert_eq!((third.number, *asked.lock().unwrap()), (3, 1), "not asked again while they rest");
    // Two steps on they are back: one failure is no reason to go without them for the rest of the run.
    assert_eq!(ids(&third), ["s3a1"], "a plan is checked batch by batch again");
    let fourth = agent.step(&id, code("", None, &["s3a1"])).unwrap();
    assert_eq!((fourth.number, *asked.lock().unwrap()), (4, 2), "asked again");
    // A second failure in a row rests them twice as long.
    let s = agent.session(&id).unwrap();
    let s = s.lock().unwrap();
    assert_eq!(s.checker, crate::session::Failing { times: 2, until: 3 + 4 });
}

#[test]
fn what_a_password_box_holds_is_never_asked_because_no_map_and_no_screen_shows_it() {
    let passworded = |typed: &str, done: &[&str]| {
        let mut obs = code(typed, None, done);
        for node in obs.page.as_mut().unwrap().nodes.iter_mut() {
            node.kind = "password".into();
        }
        obs
    };
    let (model, _) = Replying::new(CODE_PLAN);
    let (decider, _, states) = Asked::recording(&[(ASK_MATCHES, 1.0)]);
    let agent = Agent::new(Config::default(), model).with_decider(decider);
    let id = agent.start(hybrid(), Profile::default());
    // The click only readies the box and goes out with the typing; what was typed is not asked about.
    let first = agent.step(&id, passworded("", &[])).unwrap();
    assert_eq!(ids(&first), ["s1a1", "s1a2"]);
    let second = agent.step(&id, passworded("", &["s1a1", "s1a2"])).unwrap();
    assert_eq!(second.number, 2, "the plan is spent: the model looks");
    assert!(states.lock().unwrap().is_empty(), "the typed value of a password box was not asked about: {:?}", states.lock().unwrap());
}

/// The model fills the first two boxes of the code, each with its check, and sends.
const FILLS_PLAN: &str = r#"{"status":"working","message":"Typing the code.","actions":[
        {"kind":"click","target":1,"check":"[1] focused"},
        {"kind":"type","text":"w","secret":true,"check":"[1] value=\"w\""},
        {"kind":"click","target":2,"check":"[2] focused"},
        {"kind":"type","text":"1","secret":true,"check":"[2] value=\"1\""},
        {"kind":"click","target":8,"label":"Send","commit":"send","check":"exists \"Thank you\""}]}"#;

#[test]
fn the_fields_of_a_batch_are_put_to_the_decision_model_together_and_a_no_says_every_field_is_to_be_read() {
    // The batch of fields is checked as one sentence: the boxes' values, not that each was focused in turn.
    let (model, _) = Replying::new(FILLS_PLAN);
    let (decider, questions, states) = Asked::recording(&[(ASK_MATCHES, 1.0)]);
    let agent = Agent::new(Config::default(), model).with_decider(decider);
    let id = agent.start(hybrid(), Profile::default());
    let first = agent.step(&id, code("", None, &[])).unwrap();
    assert_eq!(ids(&first), ["s1a1", "s1a2", "s1a3", "s1a4"]);
    // The decision model says yes to both boxes in one call, and the next batch, the send, goes out.
    let second = agent.step(&id, code("w1", Some(1), &["s1a1", "s1a2", "s1a3", "s1a4"])).unwrap();
    assert_eq!(ids(&second), ["s1a5"], "{:?}", second.dropped);
    assert_eq!(second.number, 1);
    assert_eq!(states.lock().unwrap().len(), 1, "one call for both boxes");
    let asked = questions.lock().unwrap().join("\n");
    assert!(asked.contains("shows \"w\" as its value") && asked.contains("shows \"1\" as its value"), "{asked}");
    // The decision model says no: the model reads the whole screen and puts every wrong or empty field right.
    let (model, seen) = Replying::new(FILLS_PLAN);
    let (decider, _, _) = Asked::recording(&[(ASK_MATCHES, 0.0), (ASK_CONTRADICTED, 0.95)]);
    let agent = Agent::new(Config::default(), model).with_decider(decider);
    let id = agent.start(hybrid(), Profile::default());
    agent.step(&id, code("", None, &[])).unwrap();
    let wrong = agent.step(&id, code("wX", Some(1), &["s1a1", "s1a2", "s1a3", "s1a4"])).unwrap();
    assert_eq!(wrong.number, 2);
    assert!(seen.lock().unwrap()[1].contains("Look at every field on this screen now"), "{}", seen.lock().unwrap()[1]);
}

/// A look that carries a page map with one radio, checked or not.
fn mapped(checked: bool, done: &[&str]) -> Observation {
    let mut obs = look_at(true, done);
    obs.page = Some(crate::page::PageMap {
        nodes: vec![crate::page::PageNode { id: 1, role: "radio".into(), name: "Work".into(), x: 10.0, y: 10.0, w: 12.0, h: 12.0, states: if checked { vec!["checked".into()] } else { vec![] }, ..Default::default() }],
    });
    obs
}

#[test]
fn a_check_the_page_map_could_answer_is_still_put_to_the_decision_model() {
    let plan = r#"{"status":"working","message":"Choosing.","actions":[
        {"kind":"click","target":1,"check":"[1] checked"},
        {"kind":"click","x":10,"y":50,"label":"Continue","check":"url~=\"/next\""}]}"#;
    let (model, _) = Replying::new(plan);
    let (decider, questions, states) = Asked::recording(&[(ASK_MATCHES, 1.0)]);
    let agent = Agent::new(Config::default(), model).with_decider(decider);
    let id = agent.start(task(), Profile::default());
    let first = agent.step(&id, mapped(false, &[])).unwrap();
    assert_eq!(ids(&first), ["s1a1"]);
    // The target gave the click its point and the check was bound to the node's name.
    assert_eq!(first.actions[0].target.as_ref().map(|t| t.name.as_str()), Some("Work"));
    assert_eq!(first.actions[0].point().map(|p| (p.x, p.y)), Some((16.0, 16.0)));
    // The next look's map lists the radio as checked: that is evidence for the decision model, which is asked.
    let second = agent.step(&id, mapped(true, &["s1a1"])).unwrap();
    assert_eq!(ids(&second), ["s1a2"]);
    assert_eq!(second.number, 1);
    // (The point of the click on Continue, which the map holds no node for, was put to it before, with the picture.)
    let (_, state) = states.lock().unwrap().last().cloned().unwrap();
    assert!(state.contains("The page map lists radio \"Work\", states checked"), "{state}");
    assert!(questions.lock().unwrap().join("\n").contains("the radio labelled \"Work\" is checked"), "{}", questions.lock().unwrap().join("\n"));
    // And when the decision model says the radio is not, the model looks, told so.
    let (model, seen) = Replying::new(plan);
    let agent = Agent::new(Config::default(), model).with_decider(Sure::of(&[(ASK_MATCHES, 0.0), (ASK_CONTRADICTED, 0.95)]));
    let id = agent.start(task(), Profile::default());
    agent.step(&id, mapped(false, &[])).unwrap();
    let second = agent.step(&id, mapped(true, &["s1a1"])).unwrap();
    assert_eq!(second.number, 2);
    assert!(seen.lock().unwrap()[1].contains("The checker did not confirm the screen showed what you expected"), "{}", seen.lock().unwrap()[1]);
}

#[test]
fn the_question_whether_the_page_is_blocked_does_not_take_a_box_for_a_sent_code_for_a_wall() {
    // A recorded page said "enter the 8-character code to confirm you're a human" beside the boxes, and the
    // checker answered 0.77 to 0.99 that something was in the way of a screen it also said matched.
    let (decider, questions, _) = Asked::recording(&[(ASK_MATCHES, 1.0)]);
    look(decider.as_ref(), "", Some("map"), "", "the code boxes show w1RZ").unwrap();
    let asked = questions.lock().unwrap().join("\n");
    assert!(asked.contains("a CAPTCHA") && asked.contains("a box asking for a code the person was sent") && asked.contains("not a wall"), "{asked}");
}

#[test]
fn a_clean_match_continues_and_doubt_looks() {
    let t = Thresholds::default();
    assert_eq!(judge(Verdict { matches: 0.95, contradicted: 0.0, blocked: 0.0, loading: 0.0 }, &t, 0), Outcome::Continue);
    assert_eq!(judge(Verdict { matches: 0.1, contradicted: 0.0, blocked: 0.0, loading: 0.9 }, &t, 0), Outcome::Wait);
    // Too many waits already: look instead.
    assert!(matches!(judge(Verdict { matches: 0.1, contradicted: 0.0, blocked: 0.0, loading: 0.9 }, &t, 4), Outcome::Look(_)));
    assert!(matches!(judge(Verdict { matches: 0.1, contradicted: 0.0, blocked: 0.9, loading: 0.0 }, &t, 0), Outcome::Look(_)));
    assert!(matches!(judge(Verdict { matches: 0.1, contradicted: 0.9, blocked: 0.0, loading: 0.0 }, &t, 0), Outcome::Look(_)));
    assert!(matches!(judge(Verdict { matches: 0.1, contradicted: 0.1, blocked: 0.0, loading: 0.0 }, &t, 0), Outcome::Unsure(_)));
}

/// A look at the eight boxes whose screenshot differs from the look before when `changed` flips.
fn boxes(changed: bool, done: &[&str]) -> Observation {
    let mut obs = look_at(changed, done);
    obs.page = code("", None, &[]).page;
    obs
}

/// Checks only the decision model can make (the model's own words), and batches that can be taken back.
const PROSE_PLAN: &str = r#"{"status":"working","message":"Clicking.","actions":[
        {"kind":"click","target":2,"check":"the second box is highlighted"},
        {"kind":"click","target":3,"check":"the third box is highlighted"},
        {"kind":"click","target":4,"check":"the fourth box is highlighted"}]}"#;

/// The same, but the second batch types.
const PROSE_TYPES_PLAN: &str = r#"{"status":"working","message":"Typing.","actions":[
        {"kind":"click","target":2,"check":"the second box is highlighted"},
        {"kind":"type","text":"R","secret":true,"check":"the second box shows R"}]}"#;

/// The same, but the second batch is the click that sends.
const PROSE_SEND_PLAN: &str = r#"{"status":"working","message":"Sending.","actions":[
        {"kind":"click","target":2,"check":"the second box is highlighted"},
        {"kind":"click","target":3,"commit":"send","check":"a thank-you"}]}"#;

#[test]
fn a_check_runs_beside_the_next_batch_when_that_batch_can_be_taken_back() {
    let (model, seen) = Replying::new(PROSE_PLAN);
    let agent = Agent::new(Config::default(), model).with_decider(Sure::of(&[(ASK_MATCHES, 1.0)]));
    let id = agent.start(hybrid(), Profile::default());
    let first = agent.step(&id, boxes(false, &[])).unwrap();
    assert_eq!(ids(&first), ["s1a1"]);
    // The next batch goes out at once and the check of the screen is still being made.
    let second = agent.step(&id, boxes(true, &["s1a1"])).unwrap();
    assert_eq!(ids(&second), ["s1a2"], "the next click goes out, no model asked");
    assert_eq!(second.number, 1);
    assert!(agent.session(&id).unwrap().lock().unwrap().pending_check.is_some(), "the check is made on a thread of its own");
    // At the next look the answer is taken in, a yes, and the plan goes on without the model.
    let third = agent.step(&id, boxes(false, &["s1a2"])).unwrap();
    assert_eq!(ids(&third), ["s1a3"]);
    assert_eq!(third.number, 1);
    assert_eq!(seen.lock().unwrap().len(), 1, "the driving model was asked once, for the plan");
}

#[test]
fn a_batch_that_types_waits_for_the_check_before_it() {
    // Typing goes where the keyboard is: a click that did not put it there is found out before the typing, not after.
    let (model, _) = Replying::new(PROSE_TYPES_PLAN);
    let (decider, _, states) = Asked::recording(&[(ASK_MATCHES, 1.0)]);
    let agent = Agent::new(Config::default(), model).with_decider(decider);
    let id = agent.start(hybrid(), Profile::default());
    agent.step(&id, boxes(false, &[])).unwrap();
    let second = agent.step(&id, boxes(true, &["s1a1"])).unwrap();
    assert_eq!(ids(&second), ["s1a2"]);
    assert!(agent.session(&id).unwrap().lock().unwrap().pending_check.is_none(), "nothing is typed ahead of its check");
    assert_eq!(states.lock().unwrap().len(), 1, "the checker was asked and waited for");
}

#[test]
fn a_no_that_comes_after_the_next_batch_ran_gives_up_the_plan_and_says_the_batch_ran() {
    let (model, seen) = Replying::new(PROSE_PLAN);
    let agent = Agent::new(Config::default(), model).with_decider(Sure::of(&[(ASK_MATCHES, 0.0), (ASK_CONTRADICTED, 0.95)]));
    let id = agent.start(hybrid(), Profile::default());
    agent.step(&id, boxes(false, &[])).unwrap();
    let second = agent.step(&id, boxes(true, &["s1a1"])).unwrap();
    assert_eq!(ids(&second), ["s1a2"]);
    let third = agent.step(&id, boxes(false, &["s1a2"])).unwrap();
    assert_eq!(third.number, 2, "the model looks");
    assert!(agent.session(&id).unwrap().lock().unwrap().pending_check.is_none());
    let seen = seen.lock().unwrap();
    assert!(seen[1].contains("The next batch of your plan ran while it was being checked"), "{}", seen[1]);
    assert!(third.dropped.iter().any(|line| line.starts_with("s1a3") && line.contains("not sent")), "{:?}", third.dropped);
}

#[test]
fn a_click_that_sends_waits_for_the_check_before_it() {
    let (model, _) = Replying::new(PROSE_SEND_PLAN);
    let (decider, questions, _) = Asked::recording(&[(ASK_MATCHES, 1.0)]);
    let agent = Agent::new(Config::default(), model).with_decider(decider);
    let id = agent.start(hybrid(), Profile::default());
    agent.step(&id, boxes(false, &[])).unwrap();
    agent.step(&id, boxes(true, &["s1a1"])).unwrap();
    assert!(agent.session(&id).unwrap().lock().unwrap().pending_check.is_none(), "nothing is sent ahead of a click that sends");
    assert!(!questions.lock().unwrap().is_empty(), "the checker was asked and waited for");
}

#[test]
fn a_screen_the_checker_cannot_confirm_holds_back_only_what_cannot_be_taken_back() {
    // Nothing contradicts the screen: the clicks go on, each check waited for once the checker has been unsure.
    let (model, seen) = Replying::new(PROSE_PLAN);
    let agent = Agent::new(Config::default(), model).with_decider(Sure::of(&[(ASK_MATCHES, 0.4), (ASK_CONTRADICTED, 0.1)]));
    let id = agent.start(dom(), Profile::default());
    agent.step(&id, boxes(false, &[])).unwrap();
    let second = agent.step(&id, boxes(true, &["s1a1"])).unwrap();
    assert_eq!(ids(&second), ["s1a2"]);
    let third = agent.step(&id, boxes(false, &["s1a2"])).unwrap();
    assert_eq!(ids(&third), ["s1a3"], "an unsure screen did not stop a click that can be taken back");
    assert_eq!(seen.lock().unwrap().len(), 1, "the driving model was asked once, for the plan");
    // A click that cannot be taken back is not sent past a screen nobody confirmed: the model looks, the plan kept.
    let (model, seen) = Replying::new(PROSE_SEND_PLAN);
    let agent = Agent::new(Config::default(), model).with_decider(Sure::of(&[(ASK_MATCHES, 0.4), (ASK_CONTRADICTED, 0.1)]));
    let id = agent.start(dom(), Profile::default());
    agent.step(&id, boxes(false, &[])).unwrap();
    let second = agent.step(&id, boxes(true, &["s1a1"])).unwrap();
    assert_eq!(second.number, 2);
    assert!(seen.lock().unwrap()[1].contains("could not tell"), "{}", seen.lock().unwrap()[1]);
}
