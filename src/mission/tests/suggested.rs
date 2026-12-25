//! The Memory Vault's suggestions in a mission (the app's docs/agent-asks.md §6): the window as the snapshot has it, and what
//! the person's word on it comes to, through a keeper's Memory Vault as a platform answers them.

use std::path::{Path, PathBuf};

use super::{FakeVault, Script, scratch};
use crate::{
    memories::{
        self, Memories,
        suggested::{NotKept, Op},
    },
    mission::{
        Change, Effects, Intent, Keeper, KeptDetail, KeptFact, MissionHost, MissionStore, MissionVault, Refusal, SuggestedMemory, Suggested,
        intend,
    },
};

/// A platform whose Memory Vault stands in a folder.
struct Vault(Keeper);

impl MissionVault for Vault {
    fn answer_detail(&mut self, _about: &str, _question: &str, _text: &str, _private: bool) -> Result<Option<KeptDetail>, String> {
        Ok(None)
    }

    fn answer_fact(&mut self, _question: &str, _yes: bool) -> KeptFact {
        KeptFact::default()
    }

    fn keep_answer(&mut self, _title: &str, _text: &str) {}

    fn answer_suggestion(&mut self, suggestion: &str, keep: bool, text: Option<&str>) -> Result<(), NotKept> {
        self.0.answer_suggestion(suggestion, keep, text).map(|_| ())
    }

    fn stop_suggesting(&mut self, shown: &[String]) -> Result<(), NotKept> {
        self.0.stop_suggesting(shown)
    }
}

/// A Memory Vault in which these sentences wait, under the ids `s-1`, `s-2` and on, and the window that asks about them.
fn waiting(name: &str, texts: &[&str]) -> (PathBuf, Vault, Suggested) {
    let folder = scratch(name);
    // All of one run, and so of one time: the newest would stand first.
    let at_ms = now();
    let one = |(at, text): (usize, &&str)| serde_json::json!({"id": format!("s-{}", at + 1), "op": "add", "kind": "fact", "text": text, "chat": "m-1", "at_ms": at_ms});
    let file = serde_json::json!({"automatic": false, "keeping": "ask", "suggested": texts.iter().enumerate().map(one).collect::<Vec<_>>()});
    let kept: Memories = serde_json::from_value(file).unwrap();
    memories::change(&folder, |memories| *memories = kept).unwrap();
    let vault = Vault(Keeper::new(&folder, ""));
    let shown = Suggested { memories: vault.0.suggestions(), ..Suggested::default() };
    (folder, vault, shown)
}

fn now() -> u64 {
    crate::diary::millis(crate::tools::clock::local_now())
}

fn kept(folder: &Path) -> Vec<String> {
    memories::load(folder).memories.into_iter().map(|memory| memory.text).collect()
}

fn word(suggestion: &str, keep: bool, text: Option<&str>) -> Intent {
    Intent::Remember { suggestion: suggestion.into(), keep, text: text.map(Into::into) }
}

fn ids(shown: &Option<Suggested>) -> Vec<&str> {
    shown.iter().flat_map(|shown| &shown.memories).map(|one| one.id.as_str()).collect()
}

#[test]
fn a_yes_keeps_it_a_no_lets_it_go_and_the_window_says_so() {
    let (folder, mut vault, shown) = waiting("suggested-answered", &["Likes tea.", "Likes rain.", "Likes figs."]);
    let mut script = Script::new();
    script.begun("Book a table").change(Change::Finished { answered: true, text: "Booked.".into(), sources: Vec::new() });
    script.change(Change::Suggested { suggested: shown });
    assert_eq!(ids(&script.mission.suggested), ["s-1", "s-2", "s-3"]);
    let lines = script.mission.lines.len();

    let yes = intend(&script.mission, word("s-1", true, None), &mut vault);
    assert_eq!(yes, Effects { changes: vec![Change::SuggestionClosed { suggestion: "s-1".into(), kept: true }], ..Effects::default() });
    script.changes(yes.changes);
    assert_eq!((ids(&script.mission.suggested), script.mission.suggested.as_ref().unwrap().kept_ms), (vec!["s-2", "s-3"], Some(script.at_ms)));
    let no = intend(&script.mission, word("s-2", false, None), &mut vault);
    script.changes(no.changes);
    let own = intend(&script.mission, word("s-3", true, Some("Likes dried figs.")), &mut vault);
    script.changes(own.changes);
    assert_eq!(kept(&folder), ["Likes tea.", "Likes dried figs."]);
    assert!(ids(&script.mission.suggested).is_empty());
    assert_eq!(script.mission.suggested.as_ref().unwrap().kept_ms, Some(script.at_ms), "a view says that it was saved");
    assert_eq!(script.mission.lines.len(), lines, "a suggestion is no line of the chat");
    let again = intend(&script.mission, word("s-1", true, None), &mut vault);
    assert_eq!(again.refused, Some(Refusal::NotOpen));
}

#[test]
fn words_that_cannot_be_kept_leave_the_window_and_say_why() {
    let (folder, mut vault, shown) = waiting("suggested-refused", &["Likes tea."]);
    let mut script = Script::new();
    script.begun("Book a table").change(Change::Suggested { suggested: shown });
    let effects = intend(&script.mission, word("s-1", true, Some("Card 4242 4242 4242 4242")), &mut vault);
    assert!(effects.changes.is_empty());
    assert!(matches!(&effects.refused, Some(Refusal::Vault { note }) if note.contains("Key Vault")), "{:?}", effects.refused);
    assert!(kept(&folder).is_empty());
    // Answered in another window of the profile meanwhile.
    vault.0.answer_suggestion("s-1", true, None).unwrap();
    let effects = intend(&script.mission, word("s-1", false, None), &mut vault);
    assert_eq!(effects.refused, Some(Refusal::NotOpen));
    script.changes(effects.changes);
    assert_eq!(script.mission.suggested, None, "the window closes");
    assert_eq!(kept(&folder), ["Likes tea."]);
}

#[test]
fn the_window_stands_until_the_next_request_and_the_suggestion_waits_on() {
    let (_, vault, shown) = waiting("suggested-next", &["Likes tea."]);
    let mut script = Script::new();
    script.begun("Book a table").change(Change::Finished { answered: true, text: "Booked.".into(), sources: Vec::new() });
    script.change(Change::Suggested { suggested: Suggested { secret: true, ..Suggested::default() } });
    script.change(Change::Suggested { suggested: shown.clone() });
    assert_eq!(script.mission.suggested, Some(Suggested { secret: true, ..shown }));
    script.change(Change::SuggestionClosed { suggestion: "s-other".into(), kept: true });
    assert_eq!(script.mission.suggested.as_ref().unwrap().kept_ms, None, "a word on another chat's suggestion");
    script.begun("And a taxi");
    assert_eq!(script.mission.suggested, None);
    assert_eq!(vault.0.suggestions().len(), 1, "it waits in the Memory Vault");
}

#[test]
fn whoever_wants_no_more_suggestions_turns_down_those_that_stand() {
    let (folder, mut vault, shown) = waiting("suggested-stop", &["Likes tea.", "Likes rain."]);
    let mut script = Script::new();
    assert_eq!(intend(&script.mission, Intent::StopSuggesting, &mut vault).refused, Some(Refusal::NotOpen));
    script.begun("Book a table").change(Change::Suggested { suggested: Suggested { stop: true, ..shown } });
    assert!(script.mission.suggested.as_ref().unwrap().stop);
    let effects = intend(&script.mission, Intent::StopSuggesting, &mut vault);
    assert_eq!(effects.changes.len(), 2);
    script.changes(effects.changes);
    assert_eq!(script.mission.suggested, None);
    assert_eq!(vault.0.keeping(), memories::Keeping::Off);
    assert!(vault.0.suggestions().is_empty() && kept(&folder).is_empty());
}

#[test]
fn a_platform_that_never_suggests_closes_what_it_is_sent() {
    let mut script = Script::new();
    let one = SuggestedMemory { id: "s-1".into(), op: Op::Add, text: "Likes tea.".into(), ..SuggestedMemory::default() };
    script.begun("Book a table").change(Change::Suggested { suggested: Suggested { memories: vec![one], ..Suggested::default() } });
    let effects = intend(&script.mission, word("s-1", true, None), &mut FakeVault::default());
    assert_eq!((effects.refused, effects.changes.len()), (Some(Refusal::NotOpen), 1));
}

/// What a person did not want kept is not kept in another form: not in the mission's log either, which is only added to.
#[test]
fn a_suggestion_turned_down_is_in_nothing_kept_of_its_mission() {
    let (_, mut vault, shown) = waiting("suggested-log", &["Likes tea."]);
    let root = scratch("suggested-log-missions");
    let mut host = MissionHost::new(Some(MissionStore::new(&root)));
    let id = host.open();
    host.record(&id, Change::Begun { goal: "Book a table".into() });
    host.record(&id, Change::Suggested { suggested: shown });
    let read = |id: &str| MissionStore::new(&root).load(id).unwrap().unwrap();
    assert_eq!(ids(&read(&id).suggested), ["s-1"], "it is still asked when the chat is opened again");
    host.intend(&id, word("s-1", false, None), &mut vault).unwrap();
    assert_eq!(read(&id).suggested, None);
    for entry in std::fs::read_dir(root.join(&id)).unwrap() {
        assert!(!std::fs::read_to_string(entry.unwrap().path()).unwrap().contains("tea"));
    }
}

#[test]
fn an_intent_and_a_snapshot_of_before_are_read_as_they_were() {
    let intent: Intent = serde_json::from_str(r#"{"kind":"remember","suggestion":"s-1","keep":true}"#).unwrap();
    assert_eq!(intent, word("s-1", true, None));
    let snapshot = serde_json::to_value(crate::mission::MissionSnapshot::default()).unwrap();
    assert!(snapshot.get("suggested").is_none());
    assert_eq!(serde_json::from_value::<crate::mission::MissionSnapshot>(snapshot).unwrap().suggested, None);
}
