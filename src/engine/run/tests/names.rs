//! A model is asked, and shown what it answered, under the names it is given for the parts of a reply (`model::wire`).

use std::sync::{Arc, Mutex};

use super::*;
use crate::page::{PageMap, PageNode};
use crate::task::Mode;

/// Closes a dialog, as a model of a provider that writes a reply in the alphabet's order does, and keeps what it was asked.
struct Sorted(Arc<Mutex<Vec<ModelRequest>>>);

const ANSWER: &str = r#"{"analysis":"A dialog covers the search box.","message":"Closing it.","status":"working","then":[{"act":"click","check":"[2] gone","commit":null,"label":"Dismiss","target":2}]}"#;

impl Model for Sorted {
    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        self.0.lock().unwrap().push(request);
        Ok(ModelResponse { content: ANSWER.into(), ..Default::default() })
    }
    fn name(&self) -> &str {
        "sorted"
    }
}

fn page() -> Observation {
    let node = |id: u32, role: &str, name: &str| PageNode { id, role: role.into(), name: name.into(), x: 5.0, y: 10.0 * id as f64, w: 40.0, h: 8.0, ..Default::default() };
    Observation { url: "https://shop.example/".into(), page: Some(PageMap { nodes: vec![node(1, "dialog", "Sign in and save"), node(2, "button", "Dismiss")] }), ..look() }
}

#[test]
fn an_answer_in_the_alphabets_order_is_carried_out_and_shown_to_the_model_as_it_wrote_it() {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Box::new(Sorted(asked.clone())));
    let mut task = Task::new("find a red kettle");
    task.mode = Mode::Dom;
    let id = agent.start(task, Profile::default());
    let step = agent.step(&id, page()).unwrap();
    assert!(matches!(step.actions[..], [Action { kind: crate::action::Kind::Click { .. }, .. }]), "{:?}", step.actions);
    let done = ActionResult { id: step.actions[0].id.clone(), ok: true, ..Default::default() };
    agent.step(&id, Observation { results: vec![done], ..page() }).unwrap();

    let asked = asked.lock().unwrap();
    let parts = asked[0].schema["properties"].as_object().unwrap();
    assert!(parts.contains_key("analysis") && parts.contains_key("then") && !parts.contains_key("actions"), "{parts:?}");
    let shown: Vec<&str> = asked[1].messages.iter().filter(|message| message.role == Role::Assistant).map(|message| message.text.as_str()).collect();
    assert_eq!(shown, [ANSWER]);
}

/// A part of the reply that the instructions called by a name the form does not have would be asked for twice, and given once.
#[test]
fn the_instructions_name_the_parts_of_a_reply_as_its_form_does() {
    for mode in [Mode::Image, Mode::Dom, Mode::Hybrid] {
        let mut task = Task::new("find a red kettle");
        task.mode = mode;
        task.tabs = true;
        task.tools.push(crate::tools::Tool { id: "notes".into(), title: "Notes".into(), description: "Reads the notes.".into(), kind: crate::resource::ResourceKind::App, reaches: Vec::new() });
        let told = prompt::system_prompt(&task, &Profile::default(), &Config::default(), true);
        for part in ["- \"analysis\": ", "- \"then\": ", "its kind in \"act\"", "\"then\" empty"] {
            assert!(told.contains(part), "{part}");
        }
        for own in ["\"observation\"", "\"actions\"", "\"kind\""] {
            assert!(!told.contains(own), "{own} in the instructions of {mode:?}");
        }
    }
}
