use std::sync::Mutex;

use super::*;
use crate::observe::ActionResult;
use crate::ports::ModelResponse;
use crate::profile::Profile;
use crate::run::{Agent, Config};
use crate::task::Task;
use crate::testing::{Recording, look};

const FILL: &str = r#"{"status":"working","message":"Filling.","memo":"name first, then the résumé","actions":[{"kind":"click","x":10,"y":20,"label":"First name"},{"kind":"type","text":"Jane"}]}"#;

/// The state a run saved after filling in one field, as if Sid closed under it.
fn saved(name: &str) -> RunState {
    let dir = std::env::temp_dir().join(format!("harness-resume-{name}-{}", std::process::id()));
    let (model, _) = Recording::new(FILL);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_trace_dir(&dir);
    let id = agent.start(Task::new("apply for the job"), Profile::default());
    agent.step(&id, look(false, &[])).unwrap();
    let mut second = look(false, &[]);
    second.title = "Apply".into();
    second.url = "https://jobs.test/apply".into();
    second.results = vec![ActionResult { id: "s1a1".into(), ok: true, ..Default::default() }, ActionResult { id: "s1a2".into(), ok: true, ..Default::default() }];
    agent.step(&id, second).unwrap();
    let state = RunState::load(&dir.join(&id).join("state.json")).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    state
}

/// Answers as scripted and keeps what it was asked.
struct Writes(&'static str, Mutex<Vec<ModelRequest>>);

impl Model for Writes {
    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        self.1.lock().unwrap().push(request);
        Ok(ModelResponse { content: self.0.to_string(), model: "writer".into(), ..Default::default() })
    }
    fn name(&self) -> &str {
        "writes"
    }
}

#[test]
fn the_code_tells_how_it_stood_where_and_what_was_typed() {
    let state = saved("facts");
    let facts = facts(&state);
    for part in ["it was stopped or closed before it finished, after 2 steps", "https://jobs.test/apply", "name first, then the résumé", "- First name: Jane"] {
        assert!(facts.contains(part), "{part}: {facts}");
    }
    assert!(is_short(&state));
    let plain = plain(&state);
    assert!(plain.starts_with("What it did, a step a line:\n- ") && plain.ends_with(&facts), "{plain}");
}

#[test]
fn a_model_writes_over_the_handoff_before_and_the_facts_end_it() {
    let state = saved("write");
    let model = Writes(r###"{"summary":"  ## Left to do\nSend the form.  "}"###, Mutex::default());
    let written = write(&model, &state, Some("## Done\nSigned in.")).unwrap();
    assert!(written.text.starts_with("## Left to do\nSend the form.\n\nHow it stood:"), "{}", written.text);
    assert_eq!(written.model, "writer");
    let asked = model.1.lock().unwrap();
    assert_eq!(asked[0].schema_name, SCHEMA_NAME);
    assert!(asked[0].messages[0].text.contains("CONTEXT CHECKPOINT COMPACTION"));
    let shown = &asked[0].messages[1].text;
    assert!(shown.starts_with("The task: apply for the job\n"), "{shown}");
    assert!(shown.contains("## Done\nSigned in.") && shown.contains("=== Step 2 ==="), "{shown}");
    assert!(write(&Writes(r#"{"summary":" "}"#, Mutex::default()), &state, None).is_err());
}
