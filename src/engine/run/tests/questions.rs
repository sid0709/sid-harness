use super::*;

#[test]
fn a_question_is_sent_with_the_step_and_its_answer_reaches_the_model() {
    let reply = r#"{"status":"working","message":"","question":"Which card should I use, the blue one or the red one?","actions":[{"kind":"wait","ms":100}]}"#;
    let (model, seen) = crate::testing::Replying::new(reply);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
    let id = agent.start(Task::new("buy a kettle"), Profile::default());
    let step = agent.step(&id, look()).unwrap();
    assert_eq!(step.questions, vec![Question { id: "q1".into(), text: "Which card should I use, the blue one or the red one?".into(), ..Default::default() }]);
    agent.answer(&id, "q1", "the blue one").unwrap();
    agent.answer(&id, "q9", "and no gift wrap").unwrap();
    assert!(agent.step(&id, look()).unwrap().questions.is_empty());
    let seen = seen.lock().unwrap();
    assert!(seen[1].contains("- Answer to your question \"Which card should I use, the blue one or the red one?\": the blue one\n- and no gift wrap\n"), "{}", seen[1]);
}

/// The model asks for a detail only the person has and, with nothing else left, stops for it.
const ASKS_FOR_A_NUMBER: &str = r#"{"status":"need_person","message":"The form needs your mobile number.","question":{"text":"What is your mobile phone number?","about":"Mobile phone number","options":null,"private":false},"stop":{"reason":"missing_detail","problem":"The form needs a mobile number.","action":"Give it in the chat."},"actions":[]}"#;

#[test]
fn a_stop_for_a_missing_detail_waits_for_the_persons_answer_and_goes_on_with_it() {
    let typing = r#"{"status":"working","message":"Entering it.","actions":[{"kind":"wait","ms":100}]}"#;
    let (model, seen) = crate::testing::Sequenced::new(&[ASKS_FOR_A_NUMBER, typing]);
    let agent = Agent::new(Config { answer_waits: true, stop_passes: 0, max_stale: 100, ..Config::default() }, model);
    let id = agent.start(Task::new("apply"), Profile::default());
    let step = agent.step(&id, look()).unwrap();
    assert_eq!((step.status, step.awaiting.as_deref(), step.actions.len()), (Status::Working, Some("q1"), 0));
    assert_eq!(step.questions[0].about, "Mobile phone number");
    // A look before anything came still waits, with no model call.
    assert_eq!(agent.step(&id, look()).unwrap().awaiting.as_deref(), Some("q1"));
    assert_eq!(seen.lock().unwrap().len(), 1);
    // The answer goes to the model with the next look, which plans with it.
    agent.answer(&id, "q1", "555-0100").unwrap();
    let next = agent.step(&id, look()).unwrap();
    assert_eq!((next.status, next.awaiting), (Status::Working, None));
    let seen = seen.lock().unwrap();
    assert!(seen[1].contains("The person answered your question \"What is your mobile phone number?\": 555-0100. It is their \"Mobile phone number\""), "{}", seen[1]);
}

#[test]
fn a_wait_no_answer_comes_to_ends_the_run_for_the_detail_and_with_nobody_to_answer_the_stop_ends_it_at_once() {
    let (model, _) = crate::testing::Sequenced::new(&[ASKS_FOR_A_NUMBER]);
    let agent = Agent::new(Config { answer_waits: true, stop_passes: 0, ..Config::default() }, model);
    let id = agent.start(Task::new("apply"), Profile::default());
    assert!(agent.step(&id, look()).unwrap().awaiting.is_some());
    agent.stop_waiting(&id).unwrap();
    let end = agent.step(&id, look()).unwrap();
    assert_eq!(end.status, Status::NeedPerson);
    assert_eq!(end.stop.unwrap().reason, StopReason::MissingDetail);
    assert!(end.report.unwrap().questions[0].answer.is_none(), "the question stays open for an answer given later");
    // The bench and the command line have nobody to answer: the stop ends the run as it always did.
    let (model, _) = crate::testing::Sequenced::new(&[ASKS_FOR_A_NUMBER]);
    let agent = Agent::new(Config { stop_passes: 0, ..Config::default() }, model);
    let id = agent.start(Task::new("apply"), Profile::default());
    assert_eq!(agent.step(&id, look()).unwrap().status, Status::NeedPerson);
}

/// In auto mode the person takes no part and is not asked (ACN-44): the question the model writes is dropped, its stop for the
/// detail is sent back, the run does not wait, and the next look tells the model to leave the field and go on. Not run: the
/// owner checks it in a mission.
#[test]
fn in_auto_mode_a_question_for_a_detail_is_not_put_to_the_person_and_the_run_does_not_wait() {
    let leaving = r#"{"status":"working","message":"Leaving it.","actions":[{"kind":"wait","ms":100}]}"#;
    let (model, seen) = crate::testing::Sequenced::new(&[ASKS_FOR_A_NUMBER, leaving]);
    let agent = Agent::new(Config { answer_waits: true, stop_passes: 0, max_stale: 100, ..Config::default() }, model);
    let id = agent.start(Task::new("apply").with_autonomy(crate::task::Autonomy::Auto), Profile::default());
    let step = agent.step(&id, look()).unwrap();
    assert_eq!((step.status, step.awaiting.as_deref()), (Status::Working, None));
    assert!(step.questions.is_empty(), "the person is not asked in auto mode");
    agent.step(&id, look()).unwrap();
    let seen = seen.lock().unwrap();
    assert!(seen[1].contains("In auto mode the person takes no part and is not asked anything"), "{}", seen[1]);
}

#[test]
fn dom_mode_sends_the_map_and_no_picture_and_ends_when_the_looks_with_no_map_go_on() {
    use crate::page::{PageMap, PageNode};
    use crate::ports::ModelRequest;
    struct Seeing(std::sync::Mutex<Vec<(usize, String, String)>>);
    impl Model for Seeing {
        fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
            let last = request.messages.last().unwrap();
            self.0.lock().unwrap().push((last.images.len(), last.text.clone(), request.messages[0].text.clone()));
            Ok(ModelResponse { content: r#"{"status":"working","message":"","actions":[{"kind":"click","target":1,"label":"Go","commit":null,"modifiers":null,"check":"url~=\"/next\""}]}"#.to_string(), ..Default::default() })
        }
        fn name(&self) -> &str {
            "seeing"
        }
    }
    let seen = std::sync::Arc::new(Seeing(std::sync::Mutex::new(Vec::new())));
    struct Shared(std::sync::Arc<Seeing>);
    impl Model for Shared {
        fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
            self.0.complete(request)
        }
        fn name(&self) -> &str {
            "seeing"
        }
    }
    let agent = Agent::new(Config::default(), Box::new(Shared(seen.clone())));
    let mut task = Task::new("go");
    task.mode = crate::task::Mode::Dom;
    let id = agent.start(task, Profile::default());
    let mut obs = look();
    obs.page = Some(PageMap { nodes: vec![PageNode { id: 1, role: "button".into(), name: "Go".into(), x: 10.0, y: 10.0, w: 20.0, h: 10.0, ..Default::default() }] });
    let step = agent.step(&id, obs).unwrap();
    assert_eq!(step.status, Status::Working);
    assert_eq!(step.actions[0].target.as_ref().map(|t| t.id), Some(1));
    let calls = seen.0.lock().unwrap();
    assert_eq!(calls[0].0, 0, "no image in DOM mode");
    assert!(calls[0].1.contains("The map of the page") && calls[0].1.contains("button[1] \"Go\""), "{}", calls[0].1);
    assert!(calls[0].2.contains("# The map"), "the DOM prompt");
    drop(calls);
    // A look with no map is told to the model (it has other ways to what it came for), and the run ends rather than guessing from nothing
    // only when the looks with no map go on (`reading.rs` has the waits for a page that has not drawn itself).
    for _ in 0..3 {
        assert_eq!(agent.step(&id, look()).unwrap().status, Status::Working);
    }
    let stuck = agent.step(&id, look()).unwrap();
    assert_eq!(stuck.status, Status::Stuck);
    assert_eq!(stuck.stop.unwrap().reason, StopReason::PageProblem);
}

/// A decision model that says the page is still loading while the flag is set, and nothing else.
pub(super) struct LoadingWhile(pub(super) std::sync::Arc<std::sync::atomic::AtomicBool>);

impl crate::ports::Decider for LoadingWhile {
    fn decide(&self, decision: crate::ports::Decision) -> Result<crate::ports::Verdicts, Error> {
        let loading = if self.0.load(std::sync::atomic::Ordering::SeqCst) { 0.95 } else { 0.02 };
        let answers = decision
            .questions
            .keys()
            .map(|key| (key.clone(), crate::ports::Answer { probability: Some(if key == crate::verify::ASK_LOADING { loading } else { 0.0 }), ..Default::default() }))
            .collect();
        Ok(crate::ports::Verdicts { answers, ..Default::default() })
    }
    fn name(&self) -> &str {
        "loading-while"
    }
}

/// The question the model writes, made fit for the person's cards: the run's own few answers (at most four, no label
/// twice, one recommended at most, the first), and why. Answers written as plain strings, as before 2026-12-15, still read.
#[test]
fn a_choice_offers_a_few_answers_one_recommended_with_why_and_plain_answers_still_read() {
    let first = |reply: &str| {
        let (model, _) = crate::testing::Replying::new(reply);
        let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
        let id = agent.start(Task::new("book the dentist"), Profile::default());
        agent.step(&id, look()).unwrap().questions.remove(0)
    };
    let reply = r#"{"status":"working","message":"","question":{"text":"Which slot should I book?","why":"  Tuesday is the earliest morning slot. ","about":null,"options":[{"label":" Tue 9:30 ","detail":"The first morning slot","recommended":true},{"label":"Thu 10:00","detail":null,"recommended":true},{"label":"tue 9:30","detail":null,"recommended":null},{"label":" ","detail":"nothing","recommended":null},{"label":"Fri 8:00","detail":null,"recommended":null},{"label":"Sat 11:00","detail":null,"recommended":null},{"label":"Mon 9:00","detail":null,"recommended":null}],"private":null},"actions":[{"kind":"wait","ms":100}]}"#;
    let question = first(reply);
    let labels: Vec<&str> = question.options.iter().map(|choice| choice.label.as_str()).collect();
    assert_eq!(labels, ["Tue 9:30", "Thu 10:00", "Fri 8:00", "Sat 11:00"]);
    assert_eq!(question.options.iter().filter(|choice| choice.recommended).count(), 1);
    assert_eq!(question.recommended().unwrap().detail, "The first morning slot");
    assert_eq!(question.why, "Tuesday is the earliest morning slot.");
    let plain = r#"{"status":"working","message":"","question":{"text":"Which colour?","about":null,"options":["Blue"," Red ",""],"private":null},"actions":[{"kind":"wait","ms":100}]}"#;
    let question = first(plain);
    assert_eq!(question.options, vec![crate::run::Choice::new("Blue"), crate::run::Choice::new("Red")]);
    assert!(question.recommended().is_none() && question.why.is_empty());
}

/// A detail's answers are the page's list, which may be longer than a choice's few; and what only the person knows, the
/// run never recommends.
#[test]
fn a_question_for_a_detail_offers_the_page_s_list_and_recommends_none() {
    let options: Vec<String> = (1..=14).map(|n| format!(r#"{{"label":"Country {n}","detail":null,"recommended":{}}}"#, n == 3)).collect();
    let reply = format!(
        r#"{{"status":"working","message":"","question":{{"text":"Which country do you live in?","why":null,"about":"Country of residence","options":[{}],"private":false}},"actions":[{{"kind":"wait","ms":100}}]}}"#,
        options.join(",")
    );
    let (model, _) = crate::testing::Replying::new(&reply);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model);
    let id = agent.start(Task::new("apply"), Profile::default());
    let question = agent.step(&id, look()).unwrap().questions.remove(0);
    assert_eq!(question.options.len(), 12);
    assert!(question.recommended().is_none());
}

#[test]
fn an_answer_s_label_and_line_are_clipped_to_fit_a_card() {
    let long = crate::run::Choice { label: "x".repeat(200), detail: "y".repeat(400), recommended: false };
    let fit = crate::run::offered(vec![long], crate::run::MAX_CHOICES, false);
    assert!(fit[0].label.chars().count() <= crate::run::MAX_CHOICE_LABEL);
    assert!(fit[0].detail.chars().count() <= crate::run::MAX_CHOICE_DETAIL);
}

