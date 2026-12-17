//! The Key Vault in a run (the app's docs/diary-memory-keys.md §6.4): a call of a key's tool is a click on the field
//! and the typing of the part by its reference, held to the key's sites and asked about as the person chose; the model
//! never reads the value.

use super::*;
use crate::keys::{KeyAsk, KeyEntry, KeyKind};
use crate::vault::Vault;

fn visa(ask: KeyAsk) -> KeyEntry {
    KeyEntry {
        name: "personal_visa".into(),
        label: "Personal Visa".into(),
        kind: KeyKind::Card,
        parts: KeyKind::Card.parts().iter().map(|part| part.to_string()).collect(),
        sites: vec!["shop.example".into()],
        ask,
        ..KeyEntry::default()
    }
}

/// A run that pays: its tools are the key's, and its page is `url`.
fn paying(ask: KeyAsk) -> (Agent, String, std::sync::Arc<std::sync::Mutex<Vec<Vec<crate::ports::Message>>>>) {
    let reply = r#"{"status":"working","message":"Typing the card number.","actions":[],
        "tool":{"id":"key-personal_visa","argumentsJson":"{\"part\":\"number\",\"x\":10,\"y\":20}"},"tools":null}"#;
    let (model, calls) = crate::testing::Recording::new(reply);
    let agent = Agent::new(Config { max_stale: 100, unchecked_actions: 30, ..Config::default() }, model);
    let keys = vec![visa(ask)];
    let mut task = Task::new("Pay for the order");
    task.tools = crate::keys::tools(&keys);
    let profile = Profile::new("The person is Jane.").with_vault(Vault { keys, ..Vault::default() });
    let id = agent.start(task, profile);
    (agent, id, calls)
}

fn at(url: &str) -> Observation {
    Observation { url: url.into(), ..look() }
}

fn typed(step: &Step) -> Vec<String> {
    step.actions
        .iter()
        .filter_map(|action| match &action.kind {
            Kind::Type { vault: Some(key), text, secret } => {
                assert!(text.is_empty() && *secret, "a key's typing carries no text: {action:?}");
                Some(key.clone())
            }
            _ => None,
        })
        .collect()
}

#[test]
fn a_key_s_call_is_a_click_and_its_typing_asked_about_each_time_on_its_own_site() {
    let (agent, id, calls) = paying(KeyAsk::EveryTime);
    let step = agent.step(&id, at("https://pay.shop.example/checkout")).unwrap();
    assert!(typed(&step).is_empty(), "held until the person answers: {:?}", step.actions);
    assert_eq!(step.questions.len(), 1);
    let question = &step.questions[0];
    assert_eq!(question.vault.as_deref(), Some("key:personal_visa.number"));
    assert!(question.text.contains("Personal Visa (number), kept in your Key Vault, on pay.shop.example"), "{}", question.text);
    agent.answer_decided(&id, &question.id, "yes", Some(true)).unwrap();
    let step = agent.step(&id, at("https://pay.shop.example/checkout")).unwrap();
    assert_eq!(typed(&step), ["key:personal_visa.number"]);
    assert!(step.questions.is_empty());
    // What the browser did is reported with the next look, and the run counts the key as typed.
    let results = step.actions.iter().map(|action| ActionResult { id: action.id.clone(), ok: true, ..Default::default() }).collect();
    let step = agent.step(&id, Observation { results, ..at("https://pay.shop.example/checkout") }).unwrap();
    assert_eq!(agent.keys_typed(&id), ["personal_visa"]);
    // Every time: the next use is asked about again.
    assert!(typed(&step).is_empty() && step.questions.len() == 1, "{:?} {:?}", step.actions, step.questions);
    let calls = calls.lock().unwrap();
    assert!(calls[0][0].text.contains("key-personal_visa: Key · Personal Visa"), "the tool is in the catalog");
}

#[test]
fn a_key_is_not_typed_off_its_sites_and_one_never_asked_about_is_typed_at_once() {
    let (agent, id, calls) = paying(KeyAsk::EveryTime);
    let step = agent.step(&id, at("https://evil.example/pay")).unwrap();
    assert!(typed(&step).is_empty() && step.questions.is_empty(), "refused before anyone is asked");
    assert!(step.dropped.iter().any(|line| line.contains("may be used only on shop.example")), "{:?}", step.dropped);
    agent.step(&id, at("https://evil.example/pay")).unwrap();
    assert!(calls.lock().unwrap()[1].last().unwrap().text.contains("this page is evil.example"), "the model is told why");
    let (agent, id, _) = paying(KeyAsk::Never);
    let step = agent.step(&id, at("https://shop.example/checkout")).unwrap();
    assert_eq!(typed(&step), ["key:personal_visa.number"]);
    assert!(step.questions.is_empty());
}
