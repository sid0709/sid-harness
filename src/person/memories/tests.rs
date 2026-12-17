use serde_json::json;

use super::*;
use crate::resource::{MemoryUse, ResourceKind};
use crate::vault::{Field, Policy, Vault};

fn ai(day: &str, words: &str) -> Source {
    Source { by: By::Ai, day: day.into(), words: words.into() }
}

fn person() -> Source {
    Source { by: By::Person, ..Source::default() }
}

fn memory(id: &str, kind: Kind, text: &str) -> Memory {
    Memory { id: id.into(), kind, text: text.into(), ..Memory::default() }
}

#[test]
fn a_memory_is_kept_once_and_never_as_a_secret_or_as_nothing() {
    let mut memories = Memories::default();
    let id = memories.add(Kind::Preference, "  Aisle seats\n on flights.  ", "", ai("2026-12-17", "I always take an aisle seat"), 5).unwrap();
    let kept = memories.get(&id).unwrap();
    assert!(id.starts_with("m-") && id.len() == 10, "{id}");
    assert_eq!((kept.text.as_str(), kept.pinned, kept.created_ms), ("Aisle seats on flights.", false, 5), "the model's memory is one line");
    assert_eq!(memories.add(Kind::Preference, "aisle  seats on flights", "", ai("", ""), 6), Err(Refusal::Same(id.clone())));
    assert_eq!(memories.add(Kind::Fact, "Card 4242 4242 4242 4242", "", ai("", ""), 6), Err(Refusal::Secret));
    assert_eq!(memories.add(Kind::Fact, " \n ", "", person(), 6), Err(Refusal::Empty));
    let long = memories.add(Kind::Fact, &"word ".repeat(200), "", ai("", ""), 6).unwrap();
    assert_eq!(memories.get(&long).unwrap().text.chars().count(), AI_CHARS);
    let note = memories.add(Kind::Fact, "First name: Jane\nCity: Oslo", "", Source { by: By::Moved, words: "Personal/Details".into(), ..Source::default() }, 7).unwrap();
    assert_eq!(memories.get(&note).unwrap().text, "First name: Jane\nCity: Oslo", "the person's note keeps its lines");
    assert!(memories.get(&note).unwrap().pinned, "what the person wrote is pinned");
    memories.memories.resize(MAX_MEMORIES, memory("m-00000000", Kind::Fact, "filler"));
    assert_eq!(memories.add(Kind::Fact, "Something new.", "", person(), 8), Err(Refusal::Full));
}

#[test]
fn the_model_changes_and_removes_only_what_the_person_did_not_pin() {
    let mut memories = Memories::default();
    let theirs = memories.add(Kind::Instruction, "Answer in Korean.", "", ai("2026-12-16", ""), 1).unwrap();
    let mine = memories.add(Kind::Fact, "Lives in Mapo-gu, Seoul.", "", person(), 1).unwrap();
    memories.update(&theirs, None, "Answer in Korean unless I write in English.", By::Ai, "2026-12-17", 2).unwrap();
    assert_eq!(memories.get(&theirs).unwrap().source.day, "2026-12-17");
    assert!(!memories.get(&theirs).unwrap().pinned);
    assert_eq!(memories.update(&mine, None, "Lives in Busan.", By::Ai, "2026-12-17", 3), Err(Refusal::Pinned));
    assert_eq!(memories.remove(&mine, By::Ai), Err(Refusal::Pinned));
    memories.update(&theirs, Some(Kind::Preference), "Korean answers.", By::Person, "", 4).unwrap();
    let edited = memories.get(&theirs).unwrap();
    assert!(edited.pinned && edited.kind == Kind::Preference, "an edit of the person's pins it: {edited:?}");
    memories.pin(&theirs, false).unwrap();
    assert_eq!(memories.remove(&theirs, By::Ai).unwrap().text, "Korean answers.");
    assert_eq!(memories.remove("m-unknown", By::Person), Err(Refusal::Unknown));
    memories.used(&[mine.clone(), "m-other".into()], 9);
    assert_eq!((memories.get(&mine).unwrap().used, memories.get(&mine).unwrap().last_used_ms), (1, 9));
}

#[test]
fn a_site_is_kept_as_the_site_a_person_names() {
    assert_eq!(site_name("https://www.shop.example.co.uk/cart"), "example.co.uk");
    assert_eq!(site_name("Pay.Shop.Example"), "shop.example");
    assert_eq!(site_name("  "), "");
    let mut memories = Memories::default();
    let id = memories.add(Kind::Preference, "Fast delivery only.", "www.shop.example", ai("", ""), 1).unwrap();
    assert_eq!(memories.get(&id).unwrap().site, "shop.example");
}

#[test]
fn the_memory_vault_is_kept_in_its_file_and_a_change_of_nothing_writes_nothing() {
    let folder = tempfile::tempdir().unwrap();
    assert!(load(folder.path()).automatic, "a new Memory Vault keeps memories by itself");
    let unchanged = change(folder.path(), |memories| memories.get("m-none").is_some()).unwrap();
    assert!(!unchanged && !path(folder.path()).exists());
    let id = change(folder.path(), |memories| memories.add(Kind::Instruction, "Ask before paying.", "", person(), 3)).unwrap().unwrap();
    change(folder.path(), |memories| memories.automatic = false).unwrap();
    let kept = load(folder.path());
    assert_eq!((kept.memories.len(), kept.automatic, kept.memories[0].id.as_str()), (1, false, id.as_str()));
    std::fs::write(path(folder.path()), "not json").unwrap();
    assert_eq!(load(folder.path()), Memories::default(), "an unreadable file is an empty Memory Vault");
}

#[test]
fn the_block_tells_instructions_then_preferences_then_facts_each_with_its_reference() {
    assert_eq!(block(&[], "https://shop.example/"), (String::new(), Vec::new()));
    let memories = vec![
        memory("m-3", Kind::Fact, "Lives in Mapo-gu, Seoul."),
        Memory { site: "shop.example".into(), ..memory("m-2", Kind::Preference, "Fast delivery only.") },
        memory("m-1", Kind::Instruction, "Ask before any purchase over 100,000 won."),
        memory("m-4", Kind::Fact, "Shoe size 270.\nWide feet."),
    ];
    let (text, shown) = block(&memories, "");
    let at = |part: &str| text.find(part).unwrap_or_else(|| panic!("{part}: {text}"));
    assert!(at("Instructions:") < at("Preferences:") && at("Preferences:") < at("Facts:"), "{text}");
    assert!(text.contains("- Ask before any purchase over 100,000 won. [memory:m-1]\n"), "{text}");
    assert!(text.contains("- (on shop.example) Fast delivery only. [memory:m-2]"), "{text}");
    assert!(text.contains("- Shoe size 270.\n  Wide feet. [memory:m-4]"), "a memory of many lines keeps them: {text}");
    assert_eq!(shown.len(), 4);
}

#[test]
fn past_the_budget_the_pinned_then_the_site_in_view_then_the_most_used_are_told() {
    let filler = "x".repeat(PROMPT_CHARS / 3);
    let memories = vec![
        Memory { used: 9, ..memory("m-used", Kind::Fact, &filler) },
        Memory { site: "shop.example".into(), ..memory("m-site", Kind::Preference, &filler) },
        Memory { pinned: true, ..memory("m-pinned", Kind::Fact, &filler) },
        memory("m-new", Kind::Instruction, &filler),
    ];
    let (text, shown) = block(&memories, "https://pay.shop.example/checkout");
    assert_eq!(shown, ["m-pinned", "m-site"], "{text}");
    assert!(text.ends_with("2 more memories are not shown, for room."), "{text}");
    let (_, elsewhere) = block(&memories, "");
    assert_eq!(elsewhere, ["m-pinned", "m-used"]);
}

#[test]
fn a_run_reads_the_memories_in_its_vault_and_reports_their_use_by_reference() {
    let vault = Vault {
        fields: vec![Field::new("nickname", "Nickname", "Jay", Policy::Fill, false)],
        memories: vec![memory("m-1a2b3c4d", Kind::Preference, "Aisle seats on flights.")],
        ..Vault::default()
    };
    let only = Vault { memories: vault.memories.clone(), ..Vault::default() };
    assert!(!only.is_empty() && only.has_readable_memory());
    let block = vault.prompt_block();
    assert!(block.find("Aisle seats on flights.").unwrap() < block.find("Details of the person").unwrap(), "{block}");
    assert_eq!(vault.memory("memory:m-1a2b3c4d").map(|m| m.id.as_str()), Some("m-1a2b3c4d"));
    let uses = vec![
        json!({"id": "memory:m-1a2b3c4d", "purpose": "choose", "relatedId": null}),
        json!({"id": "memory:m-gone", "purpose": "choose", "relatedId": null}),
    ];
    let events = MemoryUse::events(uses, &vault, |_| false, |_| None, "run", 3, 0);
    assert_eq!(events.len(), 1, "a reference to no memory is left out");
    assert_eq!((events[0].kind, events[0].id.as_str(), events[0].title.as_str()), (ResourceKind::Memory, "memory:m-1a2b3c4d", "Aisle seats on flights."));
}
