use super::*;
use crate::{
    memories::{Keeping, MAX_MEMORIES, suggested::NotKept},
    mission::Suggested,
    ports::{Decision, Verdicts},
    testing::Sure,
};

/// The clients of the keeper's tests, with a decision model that is this sure of what it is asked.
#[derive(Clone)]
struct Judges {
    writes: Writes,
    sure: f64,
}

impl Clients for Judges {
    fn client(&self, model: &str) -> Box<dyn Model + Send + Sync> {
        self.writes.client(model)
    }
    fn driver(&self, model: &str) -> Box<dyn Model + Send + Sync> {
        self.writes.driver(model)
    }
    fn summarizer(&self, model: &str, timeout: Duration) -> Box<dyn Model + Send + Sync> {
        self.writes.summarizer(model, timeout)
    }
    fn keyed(&self, model: &str, effort: &str) -> OpenRouter {
        self.writes.keyed(model, effort)
    }
    fn openrouter(&self) -> bool {
        false
    }
    fn decisions(&self, model: &str) -> Decisions {
        self.writes.decisions(model)
    }
    fn decider(&self, model: &str) -> Box<dyn Decider + Send + Sync> {
        Box::new(Judge { name: model.into(), sure: self.sure, asked: self.writes.asked.clone() })
    }
    fn router(&self, model: &str) -> Box<dyn Decider + Send + Sync> {
        self.writes.router(model)
    }
    fn drawer(&self) -> Result<Drawer, String> {
        self.writes.drawer()
    }
}

struct Judge {
    name: String,
    sure: f64,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Decider for Judge {
    fn decide(&self, decision: Decision) -> Result<Verdicts, Error> {
        self.asked.lock().unwrap().push(format!("{} {}", self.name, decision.rule));
        Sure::of(&[("asked1", self.sure)]).decide(decision)
    }
    fn name(&self) -> &str {
        &self.name
    }
}

/// A keeper whose writer finds "Answer in Korean.", which the person asked for with this probability, and what its models
/// were asked.
fn keeper(folder: &Path, sure: f64) -> (Keeper, Arc<Mutex<Vec<String>>>) {
    let writes = Writes::default();
    let asked = writes.asked.clone();
    let models = Models { decider: "decider".into(), ..models(None) };
    (Keeper::new(folder, "").with_models(Arc::new(Judges { writes, sure }), models), asked)
}

fn suggested(changes: &[Change]) -> &Suggested {
    match changes {
        [Change::Suggested { suggested }] => suggested,
        other => panic!("not one suggestion: {other:?}"),
    }
}

#[test]
fn a_profile_from_before_the_choice_is_asked_first_and_answers_with_no_mission_open() {
    let folder = tempfile::tempdir().unwrap();
    memories::change(folder.path(), |kept| kept.add(Kind::Fact, "Lives in Oslo.", "", Source::default(), 1)).unwrap().unwrap();
    let (keeper, asked) = keeper(folder.path(), 0.1);
    assert_eq!(keeper.keeping(), Keeping::Ask);
    let changes = keeper.suggest("m-7", &said("I read Korean best")).unwrap();
    let one = &suggested(&changes).memories[0];
    assert_eq!((one.text.as_str(), one.old.as_str(), one.words.as_str(), one.chat.as_str()), ("Answer in Korean.", "", "I read Korean best", "m-7"));
    assert_eq!(*asked.lock().unwrap(), ["driving memory_changes", "decider remember"]);
    assert_eq!(keeper.memories().len(), 1, "nothing is kept without a yes");

    // The Memory tab: a keeper with no models lists what waits and answers it.
    let tab = Keeper::new(folder.path(), "");
    assert_eq!(tab.suggestions(), suggested(&changes).memories);
    let answered = tab.answer_suggestion(&one.id, true, Some("Answer in Korean, and in short.")).unwrap();
    assert_eq!((answered.chat.as_str(), answered.id.as_str()), ("m-7", one.id.as_str()));
    assert!(tab.suggestions().is_empty());
    let kept = tab.memories();
    assert_eq!((kept[1].text.as_str(), kept[1].pinned), ("Answer in Korean, and in short.", true));
    assert_eq!(tab.answer_suggestion(&one.id, false, None), Err(NotKept::Gone));
}

#[test]
fn what_the_person_asked_for_is_a_line_with_undo_and_no_suggestion() {
    let folder = tempfile::tempdir().unwrap();
    let (keeper, _) = keeper(folder.path(), 0.95);
    let changes = keeper.suggest("m-7", &said("Remember to answer in Korean")).unwrap();
    let [Change::Remembered { memories }] = &changes[..] else { panic!("{changes:?}") };
    assert!(memories[0].can_undo());
    assert_eq!(keeper.memories()[0].text, "Answer in Korean.");
}

#[test]
fn a_person_who_chose_so_has_it_kept_by_itself_or_not_looked_for() {
    let folder = tempfile::tempdir().unwrap();
    let (keeper, asked) = keeper(folder.path(), 0.1);
    keeper.set_keeping(Keeping::Off).unwrap();
    assert_eq!(keeper.suggest("m-1", &said("I read Korean best")).unwrap(), []);
    assert!(asked.lock().unwrap().is_empty(), "nothing is read");
    keeper.set_keeping(Keeping::ByItself).unwrap();
    let changes = keeper.suggest("m-1", &said("I read Korean best")).unwrap();
    assert!(matches!(&changes[..], [Change::Remembered { .. }]), "{changes:?}");
    assert_eq!(*asked.lock().unwrap(), ["driving memory_changes"], "as before, with no decision");
}

/// A platform that cannot ask goes on as before in a file of before, and keeps nothing once the person is to be asked.
#[test]
fn a_platform_that_cannot_ask_keeps_by_itself_until_the_person_is_to_be_asked() {
    let folder = tempfile::tempdir().unwrap();
    let writes = Writes::default();
    let keeper = Keeper::new(folder.path(), "").with_models(Arc::new(writes.clone()), models(None));
    assert!(matches!(keeper.remember(&said("I read Korean best")), Ok(Some(Change::Remembered { .. }))));
    assert_eq!(std::fs::read_to_string(memories::path(folder.path())).unwrap().matches("keeping").count(), 0, "the file is the one of before");
    keeper.set_keeping(Keeping::Ask).unwrap();
    assert_eq!(keeper.remember(&said("I read Korean best")), Ok(None));
    assert_eq!(writes.asked.lock().unwrap().len(), 1);
}

#[test]
fn a_full_memory_vault_is_told_and_no_decision_is_asked() {
    let folder = tempfile::tempdir().unwrap();
    memories::change(folder.path(), |kept| {
        kept.memories = (0..MAX_MEMORIES).map(|at| Memory { id: format!("m-{at}"), text: format!("Fact {at}."), ..Memory::default() }).collect();
    })
    .unwrap();
    let (keeper, asked) = keeper(folder.path(), 0.1);
    let changes = keeper.suggest("m-1", &said("I read Korean best")).unwrap();
    assert_eq!(*suggested(&changes), Suggested { full: true, ..Suggested::default() });
    assert_eq!(asked.lock().unwrap().len(), 1);
}

#[test]
fn a_run_s_end_hands_back_what_is_suggested_from_a_thread_of_its_own() {
    let folder = tempfile::tempdir().unwrap();
    let snapshot = MissionSnapshot {
        lines: vec![crate::mission::Line::Person { text: "I read Korean best".into() }],
        ..MissionSnapshot::default()
    };
    let (sender, received) = mpsc::channel();
    keeper(folder.path(), 0.1).0.suggest_after_run("m-7", &snapshot, move |change| sender.send(change).unwrap());
    let change = received.recv_timeout(Duration::from_secs(10)).unwrap();
    assert_eq!(suggested(&[change]).memories[0].chat, "m-7");
    for (keeper, snapshot) in [(Keeper::new(folder.path(), ""), snapshot), (keeper(folder.path(), 0.1).0, MissionSnapshot::default())] {
        let (sender, received) = mpsc::channel::<Change>();
        keeper.suggest_after_run("m-7", &snapshot, move |change| sender.send(change).unwrap());
        assert!(received.recv_timeout(Duration::from_millis(200)).is_err(), "no model, or nothing said: nothing is looked for");
    }
}

#[test]
fn a_suggestion_too_old_leaves_the_file_as_the_next_run_ends() {
    let folder = tempfile::tempdir().unwrap();
    let (keeper, _) = keeper(folder.path(), 0.1);
    keeper.suggest("m-1", &said("I read Korean best")).unwrap();
    let file = memories::path(folder.path());
    let mut kept: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    kept["suggested"][0]["at_ms"] = 1.into();
    std::fs::write(&file, kept.to_string()).unwrap();
    assert!(keeper.suggestions().is_empty());
    keeper.set_keeping(Keeping::Off).unwrap();
    keeper.suggest("m-1", &said("Hello")).unwrap();
    assert!(!std::fs::read_to_string(&file).unwrap().contains("Korean"));
}
