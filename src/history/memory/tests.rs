use super::*;
use crate::action::{Action, Kind};
use crate::page::Written;

fn turn(n: u32, img: bool) -> Turn {
    Turn {
        number: n,
        text: format!("step {n} text"),
        images: if img { vec![format!("img{n}")] } else { vec![] },
        answer: format!("{{\"n\":{n}}}"),
        summary: format!("step {n}: did a thing"),
        person: Vec::new(),
        read: Vec::new(),
        skills: Vec::new(),
        guides: Vec::new(),
        map: None,
        returned: Vec::new(),
    }
}

/// A page that stays as it was is told once: its map stands with the step it was sent with, until the page has another or that step is
/// folded away.
#[test]
fn a_map_stands_where_it_was_sent_while_it_tells_the_page() {
    let page = |name: &str, held: &str| {
        // Of kinds in no order that would have them folded as cards alike.
        let role = |id: u32| ["textbox", "checkbox", "combobox", "link", "button"][((id * id + id / 3 + 4) % 5) as usize];
        let node = |id: u32| crate::page::PageNode { id, role: role(id).into(), name: format!("Bed {id} of {name}, as it is on the plan"), value: if id == 7 { held.into() } else { String::new() }, w: 9.0, h: 9.0, ..Default::default() };
        crate::page::PageMap { nodes: (1..=40).map(node).collect() }.written(&Default::default())
    };
    let (garden, planted, shed) = (page("the garden", ""), page("the garden", "roses"), page("the shed", ""));
    let as_it_was = |step: u32| Some(Stands { step, changed: None });
    let mapped = |n: u32, map: &Written| Turn { text: format!("Step {n}\nNote: x\n"), map: Some(SentMap::new("The map:".into(), map.clone())), ..turn(n, false) };
    let mut memory = Memory::default();
    assert_eq!(memory.stands(&garden), None);
    memory.record(mapped(1, &garden));
    assert_eq!(memory.stands(&garden), as_it_was(1));
    memory.record(turn(2, false));
    assert_eq!(memory.stands(&garden), as_it_was(1), "found past a step that pointed to it");
    assert_eq!(memory.history(0)[0].text, format!("Step 1\nNote: x\nThe map:\n{}\n", garden.text));
    // One bed holds something else: the map still tells the rest, and is not let go for it.
    let changed = memory.stands(&planted).and_then(|stands| stands.changed).unwrap();
    assert!(changed.ends_with("~ textbox[7] \"Bed 7 of the garden, as it is on the plan\" value=\"roses\" @0,0 9x9"), "{changed}");
    assert_eq!(memory.stands(&garden), as_it_was(1));
    // It is paid for on top of the budget, and brings no fold with it.
    let mut large = Memory::default();
    let mut long = Written::default();
    long.text = "a line of the page\n".repeat(4000);
    large.record(mapped(1, &long));
    large.record(turn(2, false));
    assert_eq!(large.fold_count(1, 200, 0.5), 0);
    assert!(large.estimate() > 18_000);
    // Another page: the old map is let go.
    assert_eq!(memory.stands(&shed), None);
    assert_eq!(memory.history(0)[0].text, "Step 1\nNote: x\n");
    assert_eq!(memory.stands(&garden), None);
    // Folded away with its step, it is sent anew; and it is never written to disk.
    memory.record(mapped(3, &shed));
    let taken_up: Memory = serde_json::from_str(&serde_json::to_string(&memory).unwrap()).unwrap();
    assert_eq!(taken_up.clone().stands(&shed), None);
    memory.fold_to(0);
    assert_eq!(memory.stands(&shed), None);
    // A page that was misread is let go, whatever it is.
    memory.record(mapped(4, &shed));
    memory.let_go();
    assert_eq!(memory.stands(&shed), None);
}

/// The map of a page the run has left stays where it was sent when more was said since than it is long: without it all of that would be
/// new to the provider. It tells no page any more, counts as a part of its turn, and goes with it.
#[test]
fn a_map_that_much_was_said_after_stays_in_its_place_until_its_turn_is_folded() {
    let map = |text: &str| {
        let mut map = Written::default();
        map.text = text.into();
        map
    };
    let mapped = |n: u32, held: &str| Turn { map: Some(SentMap::new("The map:".into(), map(held))), ..turn(n, false) };
    let mut memory = Memory::default();
    memory.record(mapped(1, "an empty tab"));
    memory.record(big(2, 500));
    let before = memory.history(0);
    let tokens = memory.fold_count(1, 0, 0.5);
    memory.let_go();
    let after = memory.history(0);
    assert_eq!(before.iter().map(|m| &m.text).collect::<Vec<_>>(), after.iter().map(|m| &m.text).collect::<Vec<_>>());
    assert_eq!(memory.stands(&map("an empty tab")), None, "it is of no page now");
    assert_eq!((memory.kept_tokens(), tokens), (0, 1), "it is paid for as its turn is");
    // The page after it stands for itself, and goes with its turn's text left as it is.
    memory.record(mapped(3, "a page"));
    assert_eq!(memory.stands(&map("a page")), Some(Stands { step: 3, changed: None }));
    memory.let_go();
    assert_eq!(memory.history(0)[4].text, "step 3 text");
    let folds = memory.folds();
    memory.fold();
    assert!(memory.folds() > folds && memory.history(0).iter().all(|message| !message.text.contains("an empty tab")));
}

/// A turn of about `tokens` tokens.
fn big(n: u32, tokens: usize) -> Turn {
    Turn { text: "x".repeat(tokens * 4), ..turn(n, false) }
}

#[test]
fn history_keeps_images_only_on_the_newest_turns() {
    let mut memory = Memory::default();
    memory.record(turn(1, true));
    memory.record(turn(2, true));
    memory.record(turn(3, true));
    let messages = memory.history(1);
    // Two messages (user, assistant) per turn, no folded block.
    assert_eq!(messages.len(), 6);
    assert!(messages[0].images.is_empty());
    assert!(messages[0].text.contains("Screenshot no longer kept."));
    assert_eq!(messages[4].images, vec!["img3".to_string()]);

    memory.release_images(1);
    assert!(memory.history(1)[4].images == vec!["img3".to_string()]);
    // The older turns' images are gone from memory, so even asking for more finds none.
    let kept: usize = memory.history(5).iter().filter(|m| !m.images.is_empty()).count();
    assert_eq!(kept, 1);
}

#[test]
fn folding_moves_the_oldest_turn_to_a_line() {
    let mut memory = Memory::default();
    memory.record(turn(1, false));
    memory.record(turn(2, false));
    memory.fold();
    assert_eq!(memory.len(), 1);
    let messages = memory.history(0);
    assert!(messages[0].text.starts_with("Earlier in this run"));
    assert!(messages[0].text.contains("step 1: did a thing"));
}

#[test]
fn compaction_folds_the_oldest_turns_when_over_budget() {
    let mut memory = Memory::default();
    for n in 1..=10 {
        // Each turn's text is a few hundred characters, so ~100 tokens.
        memory.record(big(n, 100));
    }
    assert!(memory.budget_used() > 200);
    // Keep at most 3 turns and stay under a small budget.
    let folded = memory.compact_if_over(3, 150, 1.0);
    assert!(memory.len() <= 3);
    assert!(memory.budget_used() <= 150 || memory.len() == 1);
    assert_eq!(folded, 10 - memory.len());
    // A run under budget is left alone.
    let mut small = Memory::default();
    small.record(turn(1, false));
    assert_eq!(small.compact_if_over(3, 10_000, 0.5), 0);
    assert_eq!(small.len(), 1);
}

/// With big turns eight never fit the budget, and a fold that stops just under it is passed
/// again by the next step: a fold at every step, and the prompt's start changing each time.
#[test]
fn a_fold_goes_down_to_the_headroom_so_the_next_ones_wait() {
    let mut memory = Memory::default();
    let mut folds = 0;
    let mut at = Vec::new();
    for n in 1..=40 {
        memory.record(big(n, 1000));
        let folded = memory.compact_if_over(8, 10_000, 0.5);
        if folded > 0 {
            folds += 1;
            at.push(n);
        }
        assert!(memory.len() >= 1);
    }
    // Down to 5000 tokens each time, then four to five steps' growth before the next: at most
    // one fold in five steps, where a fold to just under the budget would make one in two.
    assert!(folds <= 8, "{folds} folds, at steps {at:?}");
    let mut tight = Memory::default();
    let mut tight_folds = 0;
    for n in 1..=40 {
        tight.record(big(n, 1000));
        if tight.compact_if_over(8, 10_000, 1.0) > 0 {
            tight_folds += 1;
        }
    }
    assert!(tight_folds > folds, "{tight_folds} against {folds}");
}

#[test]
fn the_providers_count_corrects_the_estimate_a_little_at_a_time() {
    let mut memory = Memory::default();
    memory.record(big(1, 1000));
    let estimate = memory.estimate();
    assert_eq!(memory.budget_used(), estimate);
    // The provider counted a third more than four characters a token.
    memory.calibrate(estimate, (estimate as f64 * 1.33) as u64);
    let learnt = memory.budget_used();
    assert!((learnt as f64 / estimate as f64 - 1.33).abs() < 0.01, "{learnt} against {estimate}");
    // Another count at the same rate leaves it be; a wild one moves it halfway, within range.
    memory.calibrate(estimate, (estimate as f64 * 1.33) as u64);
    assert!((memory.budget_used() as f64 - learnt as f64).abs() <= 2.0);
    memory.calibrate(estimate, 100_000 * estimate as u64);
    assert!(memory.budget_used() > learnt && memory.budget_used() as f64 <= estimate as f64 * 2.17, "{}", memory.budget_used());
    // No count teaches nothing.
    let before = memory.budget_used();
    memory.calibrate(0, 5);
    memory.calibrate(5, 0);
    assert_eq!(memory.budget_used(), before);
}

#[test]
fn a_summary_takes_the_place_of_the_lines_and_the_persons_words_stay() {
    let mut memory = Memory::default();
    for n in 1..=4 {
        let mut t = turn(n, false);
        if n == 2 {
            t.person = vec!["use my work email".to_string()];
        }
        memory.record(t);
    }
    memory.fold();
    assert_eq!(memory.folded_lines().len(), 1);
    let folded = memory.fold_into_summary(2, "Applying to Acme; name and email are filled in.".to_string());
    assert_eq!(folded, 2);
    assert_eq!(memory.len(), 1);
    assert!(memory.folded_lines().is_empty(), "the summary holds the lines before it");
    assert_eq!(memory.person(), ["use my work email"]);
    let first = &memory.history(0)[0].text;
    assert!(first.starts_with("Earlier in this run"), "{first}");
    assert!(first.contains("Applying to Acme; name and email are filled in."), "{first}");
    assert!(first.contains("word for word") && first.contains("- use my work email"), "{first}");
    assert_eq!(memory.summary(), Some("Applying to Acme; name and email are filled in."));
    // Asking for more turns than there are folds what there is.
    assert_eq!(memory.fold_into_summary(9, "All done.".to_string()), 1);
    assert!(memory.is_empty());
}

#[test]
fn the_persons_words_are_kept_newest_first_when_there_are_too_many() {
    let mut memory = Memory::default();
    for n in 1..=4 {
        let mut t = turn(n, false);
        t.person = vec![format!("{n}: {}", "w".repeat(MAX_PERSON_CHARS / 2))];
        memory.record(t);
    }
    for _ in 0..4 {
        memory.fold();
    }
    let kept: Vec<&str> = memory.person().iter().map(|text| &text[..2]).collect();
    assert_eq!(kept, ["4:"], "{kept:?}");
}

#[test]
fn a_memory_written_to_disk_and_read_back_is_the_same_without_its_pictures() {
    let mut memory = Memory::default();
    memory.record(turn(1, true));
    memory.record(turn(2, false));
    memory.fold();
    memory.calibrate(100, 130);
    let again: Memory = serde_json::from_str(&serde_json::to_string(&memory).unwrap()).unwrap();
    assert_eq!(again.len(), 1);
    assert_eq!(again.folded_lines(), memory.folded_lines());
    assert_eq!(again.budget_used(), memory.budget_used());
    let mut with_picture = Memory::default();
    with_picture.record(turn(1, true));
    let back: Memory = serde_json::from_str(&serde_json::to_string(&with_picture).unwrap()).unwrap();
    assert!(back.history(5).iter().all(|m| m.images.is_empty()));
}

#[test]
fn a_summary_line_names_the_step_and_its_actions() {
    let actions = vec![
        Action::new("a", Kind::Click { x: 10.0, y: 20.0, modifiers: String::new() }),
        Action::new("b", Kind::Type { text: "hello".into(), secret: false, vault: None }),
        Action::new("c", Kind::Type { text: "pw".into(), secret: true, vault: None }),
    ];
    let line = summary_line(4, "  Filling the form.  ", &actions);
    assert_eq!(line, "step 4: Filling the form. [click at 10,20; type \"hello\"; type [2 secret characters]]");
    assert_eq!(summary_line(5, "Waiting.", &[]), "step 5: Waiting.");
}
