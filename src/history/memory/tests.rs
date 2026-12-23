use super::*;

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
        map: None,
        returned: Vec::new(),
    }
}

/// A page that stays as it was is told once: its map stands with the step it was sent with, until the page has another or that step is
/// folded away.
#[test]
fn a_map_stands_where_it_was_sent_while_the_page_stays_as_it_was() {
    let mapped = |n: u32, map: Option<&str>| Turn { text: format!("Step {n}\n{}\nNote: x", crate::prompt::MAP_NOT_KEPT), map: map.map(str::to_owned), ..turn(n, false) };
    let mut memory = Memory::default();
    assert_eq!(memory.stands("the garden"), None);
    memory.record(mapped(1, Some("the garden")));
    assert_eq!(memory.stands("the garden"), Some(1));
    memory.record(turn(2, false));
    assert_eq!(memory.stands("the garden"), Some(1), "found past a step that pointed to it");
    let told = memory.history(0);
    assert_eq!(told[0].text, "Step 1\nthe garden\nNote: x");
    // It is paid for on top of the budget, and brings no fold with it.
    let mut large = Memory::default();
    large.record(mapped(1, Some(&"a line of the page\n".repeat(4000))));
    large.record(turn(2, false));
    assert_eq!(large.fold_count(1, 200, 0.5, 0), 0);
    assert!(large.estimate(0) > 18_000);
    // Another page: the old map is let go.
    assert_eq!(memory.stands("the shed"), None);
    assert!(memory.history(0)[0].text.contains(crate::prompt::MAP_NOT_KEPT));
    assert_eq!(memory.stands("the garden"), None);
    // Folded away with its step, it is sent anew; and it is never written to disk.
    memory.record(mapped(3, Some("the shed")));
    let taken_up: Memory = serde_json::from_str(&serde_json::to_string(&memory).unwrap()).unwrap();
    assert_eq!(taken_up.clone().stands("the shed"), None);
    memory.fold_to(0);
    assert_eq!(memory.stands("the shed"), None);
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
    assert!(memory.budget_used(0) > 200);
    // Keep at most 3 turns and stay under a small budget.
    let folded = memory.compact_if_over(3, 150, 1.0, 0);
    assert!(memory.len() <= 3);
    assert!(memory.budget_used(0) <= 150 || memory.len() == 1);
    assert_eq!(folded, 10 - memory.len());
    // A run under budget is left alone.
    let mut small = Memory::default();
    small.record(turn(1, false));
    assert_eq!(small.compact_if_over(3, 10_000, 0.5, 0), 0);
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
        let folded = memory.compact_if_over(8, 10_000, 0.5, 1_000);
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
        if tight.compact_if_over(8, 10_000, 1.0, 1_000) > 0 {
            tight_folds += 1;
        }
    }
    assert!(tight_folds > folds, "{tight_folds} against {folds}");
}

#[test]
fn the_providers_count_corrects_the_estimate_a_little_at_a_time() {
    let mut memory = Memory::default();
    memory.record(big(1, 1000));
    let estimate = memory.estimate(0);
    assert_eq!(memory.budget_used(0), estimate);
    // The provider counted a third more than four characters a token.
    memory.calibrate(estimate, (estimate as f64 * 1.33) as u64);
    let learnt = memory.budget_used(0);
    assert!((learnt as f64 / estimate as f64 - 1.33).abs() < 0.01, "{learnt} against {estimate}");
    // Another count at the same rate leaves it be; a wild one moves it halfway, within range.
    memory.calibrate(estimate, (estimate as f64 * 1.33) as u64);
    assert!((memory.budget_used(0) as f64 - learnt as f64).abs() <= 2.0);
    memory.calibrate(estimate, 100_000 * estimate as u64);
    assert!(memory.budget_used(0) > learnt && memory.budget_used(0) as f64 <= estimate as f64 * 2.17, "{}", memory.budget_used(0));
    // No count teaches nothing.
    let before = memory.budget_used(0);
    memory.calibrate(0, 5);
    memory.calibrate(5, 0);
    assert_eq!(memory.budget_used(0), before);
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
    assert_eq!(again.budget_used(0), memory.budget_used(0));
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
