use super::*;
use crate::profile::Profile;
use crate::task::Task;
use crate::testing::{Replying, Sure, look};
use crate::verify::ASK_MATCHES;

#[test]
fn the_screen_a_run_ended_on_is_kept_beside_its_steps() {
    let dir = std::env::temp_dir().join(format!("harness-closing-{}", std::process::id()));
    let shot = crate::change::fitted(&crate::change::test_screenshot(40, 20, false), 20);
    Tracer::new(&dir).record_closing("run", &shot, "https://example.test/end", "The end").unwrap();
    let page: serde_json::Value = serde_json::from_slice(&fs::read(dir.join("run/closing.json")).unwrap()).unwrap();
    assert_eq!((page["url"].as_str(), page["title"].as_str()), (Some("https://example.test/end"), Some("The end")));
    assert!(fs::metadata(dir.join("run/closing.jpg")).unwrap().len() > 0);
    // What is no picture is not written as one.
    assert!(Tracer::new(&dir).record_closing("run", "not a data url", "u", "t").is_err());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_check_that_was_not_made_is_on_the_timeline_line() {
    let error = Error::new(crate::ports::ErrorKind::BadRequest, "the decision model answered 400: Invalid image dimensions.");
    let refused = ModelCall::decision("the end of the run meets each requirement of the request", Err(&error), SystemTime::now());
    let line = timeline_line(&StepTrace::default(), &[], &[refused]);
    assert!(line.contains("| CHECK NOT MADE: the end of the run meets each requirement of the request: BadRequest: the decision model answered 400"), "{line}");
    let answered = ModelCall::decision("a check", Ok(&Verdicts::default()), SystemTime::now());
    assert!(!timeline_line(&StepTrace::default(), &[], &[answered]).contains("CHECK NOT MADE"));
}

#[test]
fn a_run_leaves_the_files_tracesum_reads() {
    let dir = std::env::temp_dir().join(format!("harness-trace-{}", std::process::id()));
    let reply = r#"{"observation":"a form","status":"working","message":"Filling.","actions":[{"kind":"click","x":10,"y":20,"label":"Name","check":"the box is focused"},{"kind":"type","text":"hunter2","secret":true}]}"#;
    let (model, _) = Replying::new(reply);
    let agent = Agent::new(Config::default(), model).with_decider(Sure::of(&[(ASK_MATCHES, 1.0)])).with_trace_dir(&dir);
    let id = agent.start(Task::new("fill the form"), Profile::default());
    agent.step(&id, look(false, &[])).unwrap();
    // The second look continues the plan on the checker's word: an entry of its own.
    agent.step(&id, look(true, &["s1a1"])).unwrap();
    let run = dir.join(&id);
    for name in ["session.json", "system.txt", "001.json", "001.model.json", "001.png", "001.marked.jpg", "002.json", "002.model.json", "timeline.txt"] {
        assert!(run.join(name).exists(), "{name} is missing");
    }
    let entry: serde_json::Value = serde_json::from_slice(&fs::read(run.join("001.json")).unwrap()).unwrap();
    assert_eq!(entry["status"], "working");
    assert_eq!(entry["actions"][0]["kind"], "click");
    assert_eq!(entry["actions"][0]["label"], "Name");
    // The point check's call comes first, then the driving model's.
    let calls: serde_json::Value = serde_json::from_slice(&fs::read(run.join("001.model.json")).unwrap()).unwrap();
    let calls = calls.as_array().unwrap();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert_eq!(calls[0]["kind"], "decision");
    assert!(calls[1]["kind"].is_null() && calls[1]["usage"]["inputTokens"] == 0 && calls[1]["messages"][0]["role"] == "system", "{:?}", calls[1]);
    // The typing went out as the second batch, on the checker's word, with its secret hidden.
    let check: serde_json::Value = serde_json::from_slice(&fs::read(run.join("002.json")).unwrap()).unwrap();
    assert_eq!(check["source"], "check");
    assert_eq!(check["check"]["outcome"], "continue");
    assert_eq!(check["actions"][0]["text"], "[7 secret characters]");
    let calls: serde_json::Value = serde_json::from_slice(&fs::read(run.join("002.model.json")).unwrap()).unwrap();
    assert_eq!(calls[0]["kind"], "decision");
    let timeline = fs::read_to_string(run.join("timeline.txt")).unwrap();
    assert!(timeline.starts_with("001 step 1 working"), "{timeline}");
    assert!(timeline.lines().nth(1).unwrap().starts_with("002 step 1 check:continue"), "{timeline}");
    assert_eq!(rfc3339(UNIX_EPOCH + std::time::Duration::from_millis(1_000_000_000_123)), "2001-09-09T01:46:40.123Z");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_trace_says_how_many_turns_a_step_folded() {
    let dir = std::env::temp_dir().join(format!("harness-trace-folds-{}", std::process::id()));
    let reply = r#"{"observation":"a form","status":"working","message":"Filling.","actions":[]}"#;
    let (model, _) = Replying::new(reply);
    // A budget the history passes at once: from the third step on, the oldest turn is folded.
    let config = Config { history_tokens: 1, ..Config::default() };
    let agent = Agent::new(config, model).with_trace_dir(&dir);
    let id = agent.start(Task::new("fill the form"), Profile::default());
    for _ in 0..3 {
        agent.step(&id, look(false, &[])).unwrap();
    }
    let run = dir.join(&id);
    let entry = |name: &str| -> serde_json::Value { serde_json::from_slice(&fs::read(run.join(name)).unwrap()).unwrap() };
    assert!(entry("001.json").get("foldedTurns").is_none());
    assert_eq!(entry("001.json")["keptTurns"], 1);
    assert_eq!(entry("003.json")["foldedTurns"], 1);
    assert_eq!(entry("003.json")["keptTurns"], 2);
    let timeline = fs::read_to_string(run.join("timeline.txt")).unwrap();
    assert!(timeline.lines().nth(2).unwrap().contains(" folded=1"), "{timeline}");
    assert!(!timeline.lines().next().unwrap().contains("folded="), "{timeline}");
    fs::remove_dir_all(&dir).unwrap();
}

/// A call that waited 180 s for nothing and failed carried no time, and the stall log read the step's gap as the model's own 0.7 s.
#[test]
fn a_call_that_failed_after_waiting_says_how_long_it_waited() {
    let call = crate::recover::Call {
        messages: Vec::new(),
        repair: false,
        started: SystemTime::now() - std::time::Duration::from_secs(180),
        response: Err(Error::new(crate::ports::ErrorKind::Transport, "Claude Code: it did not answer within 180 seconds.")),
    };
    let traced = ModelCall::driving(&call, 0, 0);
    assert!((180_000..190_000).contains(&traced.latency_ms), "{}", traced.latency_ms);
    assert!(traced.error.contains("did not answer"), "{}", traced.error);
}
