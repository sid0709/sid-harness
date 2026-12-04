use super::*;

#[test]
fn a_confirmed_checkpoint_sends_the_next_batch_without_the_model() {
    let (agent, seen) = agent(1.0);
    let id = agent.start(task(), Profile::default());
    let first = agent.step(&id, look_at(false, &[])).unwrap();
    assert_eq!(ids(&first), ["s1a1"]);
    let second = agent.step(&id, look_at(true, &["s1a1"])).unwrap();
    assert_eq!(ids(&second), ["s1a2"]);
    assert_eq!(second.number, 1);
    // The click that sends is a batch of its own: it goes out once the typing before it is checked.
    let third = agent.step(&id, look_at(false, &["s1a2"])).unwrap();
    assert_eq!(ids(&third), ["s1a3"]);
    assert_eq!(third.number, 1);
    assert_eq!(seen.lock().unwrap().len(), 1);
    // The plan is spent: the model looks, told what became of every batch.
    let fourth = agent.step(&id, look_at(true, &["s1a3"])).unwrap();
    assert_eq!(fourth.number, 2);
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 2);
    assert!(seen[1].contains("- s1a1 done") && seen[1].contains("- s1a3 done"));
}

#[test]
fn a_message_from_the_person_stops_a_running_plan_and_reaches_the_model() {
    let (agent, seen) = agent(1.0);
    let id = agent.start(task(), Profile::default());
    agent.step(&id, look_at(false, &[])).unwrap();
    agent.say(&id, "  use my work email instead ").unwrap();
    let second = agent.step(&id, look_at(true, &["s1a1"])).unwrap();
    assert_eq!(second.number, 2);
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 2);
    assert!(seen[1].contains("You planned 3 actions: 1 ran, 2 did not. The person wrote to you meanwhile"), "{}", seen[1]);
    assert!(seen[1].contains("- use my work email instead\n"), "{}", seen[1]);
}

#[test]
fn a_checkpoint_the_screen_contradicts_gives_the_plan_up_and_the_model_looks() {
    let (agent, seen) = agent_sure(0.1, 0.9);
    let id = agent.start(task(), Profile::default());
    agent.step(&id, look_at(false, &[])).unwrap();
    let second = agent.step(&id, look_at(true, &["s1a1"])).unwrap();
    assert_eq!(second.number, 2);
    // The withheld actions are on the record of the step that followed.
    assert!(second.dropped.iter().any(|line| line.starts_with("s1a2 (type") && line.contains("not sent")), "{:?}", second.dropped);
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 2);
    assert!(seen[1].contains("You planned 3 actions: 1 ran, 2 did not. The checker did not confirm"), "{}", seen[1]);
    assert!(seen[1].contains("shows otherwise"), "{}", seen[1]);
}

#[test]
fn an_unsure_check_keeps_the_plan_and_resume_runs_the_rest() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let model = Sequenced(vec![PLAN, r#"{"status":"working","message":"Going on.","actions":[{"kind":"resume"}]}"#], Mutex::new(0), seen.clone());
    let agent = Agent::new(Config::default(), Box::new(model)).with_decider(Sure::of(&[(ASK_MATCHES, 0.1), (ASK_CONTRADICTED, 0.1)]));
    let id = agent.start(task(), Profile::default());
    let first = agent.step(&id, look_at(false, &[])).unwrap();
    assert_eq!(ids(&first), vec!["s1a1"]);
    let second = agent.step(&id, look_at(true, &["s1a1"])).unwrap();
    assert_eq!(second.number, 2);
    assert_eq!(ids(&second), vec!["s1a2"]);
    assert!(second.dropped.is_empty(), "{:?}", second.dropped);
    let seen = seen.lock().unwrap();
    assert!(seen[1].contains("could not tell") && seen[1].contains("is kept, not run: s1a2 type"), "{}", seen[1]);
}

/// A look after these actions, one of which is reported as typing that reached no control.
fn typed_into_nothing(mark: bool, done: &[&str], reached_nothing: &str) -> Observation {
    let mut obs = look_at(mark, done);
    obs.results.push(ActionResult {
        id: reached_nothing.to_string(),
        ok: false,
        unreached: true,
        error: "the typing reached nothing: the page got the key but no control took it, nothing handled it, and the screen did not change".into(),
        ..Default::default()
    });
    obs
}

#[test]
fn the_click_that_sends_is_not_pressed_after_typing_that_reached_nothing_even_when_the_screen_is_confirmed() {
    // The checker is sure of every match: only the failed typing can hold the click.
    let (agent, seen) = agent(1.0);
    let id = agent.start(task(), Profile::default());
    let first = agent.step(&id, look_at(false, &[])).unwrap();
    assert_eq!(ids(&first), ["s1a1"]);
    let second = agent.step(&id, look_at(true, &["s1a1"])).unwrap();
    assert_eq!(ids(&second), ["s1a2"]);
    // The typing is reported as reaching nothing: the batch went on past it, and the next batch holds the send.
    let third = agent.step(&id, typed_into_nothing(false, &[], "s1a2")).unwrap();
    assert_eq!(third.number, 2, "the model looks: the send did not go out");
    assert!(third.actions.is_empty() || !ids(&third).contains(&"s1a3"), "{:?}", ids(&third));
    assert!(third.dropped.iter().any(|line| line.starts_with("s1a3 (click") && line.contains("\"Send\" was not pressed: 1 action before it did not go through (s1a2)")), "{:?}", third.dropped);
    let seen = seen.lock().unwrap();
    assert!(seen[1].contains("was not pressed") && seen[1].contains("put right what failed"), "{}", seen[1]);
}

#[test]
fn a_click_that_does_not_commit_still_goes_on_past_typing_that_reached_nothing() {
    // The same plan with a plain click in place of the send: only a click that cannot be taken back is held.
    let plan = r#"{"status":"working","message":"Filling.","actions":[
        {"kind":"click","x":10,"y":10,"label":"Name","check":"the Name field is focused"},
        {"kind":"type","text":"A. Person","check":"the Name field shows A. Person"},
        {"kind":"click","x":10,"y":50,"label":"Email","check":"the Email field is focused"}]}"#;
    let (model, _) = Replying::new(plan);
    let agent = Agent::new(Config::default(), model).with_decider(Sure::of(&[(ASK_MATCHES, 1.0)]));
    let id = agent.start(task(), Profile::default());
    agent.step(&id, look_at(false, &[])).unwrap();
    agent.step(&id, look_at(true, &["s1a1"])).unwrap();
    let third = agent.step(&id, typed_into_nothing(false, &[], "s1a2")).unwrap();
    assert_eq!(ids(&third), ["s1a3"]);
    assert_eq!(third.number, 1);
}

#[test]
fn a_commit_is_held_for_a_failure_in_an_earlier_batch_of_the_same_plan_too() {
    let (agent, _) = agent(1.0);
    let id = agent.start(task(), Profile::default());
    agent.step(&id, look_at(false, &[])).unwrap();
    // The first batch's action failed without stopping the plan; the typing after it went through.
    let second = agent.step(&id, typed_into_nothing(true, &[], "s1a1")).unwrap();
    assert_eq!(ids(&second), ["s1a2"]);
    // At the checkpoint of the typing, the failure of the batch before is still on the record: the send is held.
    let third = agent.step(&id, look_at(false, &["s1a2"])).unwrap();
    assert_eq!(third.number, 2);
    assert!(third.dropped.iter().any(|line| line.starts_with("s1a3 (click") && line.contains("(s1a1)")), "{:?}", third.dropped);
}

#[test]
fn without_a_checker_the_click_that_commits_waits_until_the_model_has_seen_the_typing_before_it() {
    let (model, seen) = Replying::new(PLAN);
    let agent = Agent::new(Config::default(), model);
    let id = agent.start(task(), Profile::default());
    let first = agent.step(&id, look_at(false, &[])).unwrap();
    assert_eq!(ids(&first), ["s1a1", "s1a2"]);
    assert!(first.dropped.iter().any(|line| line.starts_with("1 action not sent: a click that commits")), "{:?}", first.dropped);
    let second = agent.step(&id, look_at(true, &["s1a1", "s1a2"])).unwrap();
    assert_eq!(second.number, 2, "the model looks before the send");
    let seen = seen.lock().unwrap();
    assert!(seen[1].contains("You planned 3 actions: 2 ran. The click that commits did not"), "{}", seen[1]);
}
