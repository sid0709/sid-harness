use std::cell::RefCell;

use super::*;
use crate::memories::{MAX_MEMORIES, Memory, path};
use crate::ports::{Decision, Error, ErrorKind, ModelRequest, ModelResponse, Part, Verdicts};
use crate::testing::{Never, Sure};

const DAY: u64 = 24 * 60 * 60 * 1_000;

/// A writer that finds these changes, and keeps what it was sent.
struct Finds {
    reply: String,
    sent: RefCell<Vec<ModelRequest>>,
}

impl Finds {
    /// `changes` as the writer's reply lists them.
    fn new(changes: serde_json::Value) -> Self {
        Finds { reply: serde_json::json!({ "changes": changes }).to_string(), sent: RefCell::new(Vec::new()) }
    }

    fn facts(texts: &[&str]) -> Self {
        Finds::new(texts.iter().map(|text| add(text)).collect())
    }
}

impl Model for Finds {
    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        self.sent.borrow_mut().push(request);
        Ok(ModelResponse { content: self.reply.clone(), ..Default::default() })
    }

    fn name(&self) -> &str {
        "finds"
    }
}

/// A decision model that keeps what it is asked, and says no to all of it.
#[derive(Default)]
struct SaysNo(RefCell<Vec<Decision>>);

impl Decider for SaysNo {
    fn decide(&self, decision: Decision) -> Result<Verdicts, Error> {
        self.0.borrow_mut().push(decision);
        Ok(Verdicts::default())
    }

    fn name(&self) -> &str {
        "says no"
    }
}

/// A decision model that cannot be asked, as where the person has none.
struct NoDecider;

impl Decider for NoDecider {
    fn decide(&self, _decision: Decision) -> Result<Verdicts, Error> {
        Err(Error::new(ErrorKind::Other, "there is no key"))
    }

    fn name(&self) -> &str {
        ""
    }
}

fn add(text: &str) -> serde_json::Value {
    serde_json::json!({"op": "add", "id": null, "kind": "fact", "text": text, "site": null})
}

fn said(text: &str) -> Vec<Said> {
    vec![Said { person: true, text: text.into() }]
}

fn run<'a>(said: &'a [Said], chat: &'a str, now_ms: u64) -> Run<'a> {
    Run { said, chat, today: "2026-12-25", now_ms }
}

/// What a run in which the person said `text` in `chat` at `now_ms` came to, with nothing asked for.
fn ran(folder: &Path, finds: &Finds, text: &str, chat: &str, now_ms: u64) -> Weighed {
    weigh(folder, finds, &SaysNo::default(), &run(&said(text), chat, now_ms)).unwrap()
}

fn yes(folder: &Path, id: &str, text: Option<&str>) -> Result<Suggestion, NotKept> {
    answer(folder, id, true, text, "2026-12-26", 9)
}

fn no(folder: &Path, id: &str) -> Result<Suggestion, NotKept> {
    answer(folder, id, false, None, "2026-12-26", 9)
}

fn texts(waiting: &[Waiting]) -> Vec<&str> {
    waiting.iter().map(|one| one.suggestion.text.as_str()).collect()
}

/// A memory of the person's vault: theirs (pinned), or one the writer kept.
fn has(folder: &Path, text: &str, by: By) -> String {
    change(folder, |kept| kept.add(Kind::Fact, text, "", Source { by, ..Source::default() }, 1)).unwrap().unwrap()
}

#[test]
fn what_the_person_said_on_the_way_waits_and_is_kept_only_after_a_yes() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    let weighed = ran(folder, &Finds::facts(&["Name: Robin Reed."]), "Book a table on Friday. My name is Robin Reed.", "m-7", 5);
    assert_eq!((weighed.done.len(), texts(&weighed.suggested)), (0, vec!["Name: Robin Reed."]));
    let kept = load(folder);
    assert!(kept.memories.is_empty(), "nothing is kept without a yes");
    assert_eq!((kept.keeping(), kept.automatic), (Keeping::Ask, false), "an older Sid keeps nothing by itself either");
    let one = &kept.waiting(5)[0].suggestion;
    assert_eq!((one.op, one.of.as_str(), one.chat.as_str(), one.at_ms), (Op::Add, "", "m-7", 5));
    assert_eq!(one.words, "Book a table on Friday. My name is Robin Reed.", "their own request stands under it");
    assert!(one.id.starts_with("s-") && one.id.len() == 10, "{}", one.id);

    assert_eq!(yes(folder, &one.id, None).unwrap().text, "Name: Robin Reed.");
    let kept = load(folder);
    let memory = &kept.memories[0];
    assert_eq!((memory.text.as_str(), memory.pinned, memory.source.by), ("Name: Robin Reed.", false, By::Ai));
    assert_eq!((memory.source.day.as_str(), memory.source.words.as_str()), ("2026-12-26", one.words.as_str()));
    assert!(kept.waiting(9).is_empty());
    assert_eq!(yes(folder, &one.id, None), Err(NotKept::Gone), "it is answered once");
}

#[test]
fn what_the_person_asked_to_remember_or_forget_is_done_at_once_and_the_rest_waits() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    let seats = has(folder, "Window seats.", By::Ai);
    let finds = Finds::new(serde_json::json!([
        add("Likes tea."),
        add("Name: Robin Reed."),
        {"op": "remove", "id": seats, "kind": null, "text": null, "site": null},
    ]));
    let words = said("Remember that I like tea and forget the window seats. I am Robin Reed.");
    let decider = Sure::of(&[("asked1", 0.95), ("asked2", 0.4), ("asked3", 0.9)]);
    let weighed = weigh(folder, &finds, decider.as_ref(), &run(&words, "m-1", 5)).unwrap();
    let done: Vec<(How, &str)> = weighed.done.iter().map(|one| (one.how, one.text.as_str())).collect();
    assert_eq!(done, [(How::Added, "Likes tea."), (How::Removed, "Window seats.")]);
    assert_eq!(texts(&weighed.suggested), ["Name: Robin Reed."]);
    let kept: Vec<String> = load(folder).memories.into_iter().map(|memory| memory.text).collect();
    assert_eq!(kept, ["Likes tea."]);
}

#[test]
fn the_decision_model_is_asked_once_and_only_when_there_is_something_to_suggest() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    let seats = has(folder, "Window seats.", By::Ai);
    let words = said("I always sit at the aisle. I am Robin.");
    let nothing = weigh(folder, &Finds::facts(&[]), &Never, &run(&words, "m-1", 5)).unwrap();
    assert_eq!(nothing, Weighed::default());
    let known = weigh(folder, &Finds::facts(&["window seats"]), &Never, &run(&words, "m-1", 5)).unwrap();
    assert_eq!(known, Weighed::default(), "what is kept already is no suggestion");

    let finds = Finds::new(serde_json::json!([
        add("Name: Robin."),
        {"op": "update", "id": seats, "kind": null, "text": "Aisle seats.", "site": null},
    ]));
    let decider = SaysNo::default();
    weigh(folder, &finds, &decider, &run(&words, "m-1", 5)).unwrap();
    let asked = decider.0.borrow();
    assert_eq!((asked.len(), asked[0].rule), (1, "remember"));
    let questions: Vec<&str> = asked[0].questions.values().map(|question| question.instructions.as_str()).collect();
    assert!(questions[0].contains("\"Name: Robin.\""), "{questions:?}");
    assert!(questions[1].contains("\"Window seats.\"") && questions[1].contains("\"Aisle seats.\""), "{questions:?}");
    assert!(matches!(&asked[0].state[..], [Part::Text(state)] if state.ends_with("- The person: I always sit at the aisle. I am Robin.\n")), "{:?}", asked[0].state);
}

#[test]
fn without_a_decision_model_everything_is_suggested() {
    let folder = tempfile::tempdir().unwrap();
    let words = said("Remember that I like tea");
    let weighed = weigh(folder.path(), &Finds::facts(&["Likes tea."]), &NoDecider, &run(&words, "m-1", 5)).unwrap();
    assert_eq!((weighed.done.len(), texts(&weighed.suggested)), (0, vec!["Likes tea."]));
    assert!(load(folder.path()).memories.is_empty());
}

/// The writer, its prompt and the form of its reply are those of a Memory Vault that keeps by itself.
#[test]
fn the_writer_is_sent_what_it_is_sent_when_it_keeps_by_itself() {
    let (first, second) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    for folder in [&first, &second] {
        change(folder.path(), |kept| kept.memories.push(Memory { id: "m-1".into(), text: "Window seats.".into(), ..Memory::default() })).unwrap();
    }
    let words = vec![Said { person: true, text: "I like tea".into() }, Said { person: false, text: "Which one?".into() }];
    let (by_itself, asks) = (Finds::facts(&["Likes tea."]), Finds::facts(&["Likes tea."]));
    writer::remember(first.path(), &by_itself, &words, "2026-12-25", 5).unwrap();
    weigh(second.path(), &asks, &SaysNo::default(), &run(&words, "m-1", 5)).unwrap();
    let sent = |finds: &Finds| -> Vec<String> { finds.sent.borrow().iter().map(|request| format!("{request:?}")).collect() };
    assert_eq!(sent(&asks), sent(&by_itself));
    assert_eq!(sent(&asks).len(), 1);
}

#[test]
fn the_opposite_of_a_memory_is_a_change_to_it_and_one_the_person_wrote_is_left_alone() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    let (seats, city) = (has(folder, "Window seats.", By::Ai), has(folder, "Lives in Oslo.", By::Person));
    let finds = Finds::new(serde_json::json!([
        {"op": "update", "id": seats, "kind": "preference", "text": "Aisle seats.", "site": null},
        {"op": "update", "id": city, "kind": null, "text": "Lives in Rome.", "site": null},
        {"op": "remove", "id": city, "kind": null, "text": null, "site": null},
    ]));
    let weighed = ran(folder, &finds, "I sit at the aisle now, and live in Rome", "m-1", 5);
    assert_eq!(texts(&weighed.suggested), ["Aisle seats."]);
    let Waiting { suggestion, old } = &weighed.suggested[0];
    assert_eq!((suggestion.op, suggestion.of.as_str(), old.as_str()), (Op::Update, seats.as_str(), "Window seats."));
    yes(folder, &suggestion.id, None).unwrap();
    let kept = load(folder);
    let memory = kept.get(&seats).unwrap();
    assert_eq!((memory.text.as_str(), memory.kind, memory.pinned), ("Aisle seats.", Kind::Preference, false));
    assert_eq!(kept.get(&city).unwrap().text, "Lives in Oslo.");
}

#[test]
fn a_memory_is_forgotten_after_a_yes_and_stays_after_a_no() {
    for keep in [true, false] {
        let folder = tempfile::tempdir().unwrap();
        let folder = folder.path();
        let seats = has(folder, "Window seats.", By::Ai);
        let finds = Finds::new(serde_json::json!([{"op": "remove", "id": seats, "kind": null, "text": null, "site": null}]));
        let weighed = ran(folder, &finds, "I do not care where I sit any more", "m-1", 5);
        let Waiting { suggestion, old } = &weighed.suggested[0];
        assert_eq!((suggestion.op, suggestion.text.as_str(), old.as_str()), (Op::Remove, "Window seats.", "Window seats."));
        answer(folder, &suggestion.id, keep, None, "2026-12-26", 9).unwrap();
        assert_eq!(load(folder).get(&seats).is_none(), keep);
    }
}

#[test]
fn what_the_person_wrote_in_its_place_is_checked_as_in_settings_and_is_theirs() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    has(folder, "Likes tea.", By::Person);
    let id = ran(folder, &Finds::facts(&["Name: Robin."]), "I am Robin", "m-1", 5).suggested[0].suggestion.id.clone();
    assert_eq!(yes(folder, &id, Some("Card 4242 4242 4242 4242")), Err(NotKept::Refused(Refusal::Secret)));
    assert_eq!(yes(folder, &id, Some("  ")), Err(NotKept::Refused(Refusal::Empty)));
    assert!(matches!(yes(folder, &id, Some("likes tea")), Err(NotKept::Refused(Refusal::Same(_)))));
    assert_eq!(load(folder).waiting(9).len(), 1, "it still waits after words that cannot be kept");
    yes(folder, &id, Some(" Name: Robin Reed. ")).unwrap();
    let kept = load(folder);
    let memory = kept.memories.last().unwrap();
    assert_eq!((memory.text.as_str(), memory.pinned, memory.source.by), ("Name: Robin Reed.", true, By::Person));

    let seats = has(folder, "Window seats.", By::Ai);
    let finds = Finds::new(serde_json::json!([{"op": "update", "id": seats, "kind": null, "text": "Aisle seats.", "site": null}]));
    let id = ran(folder, &finds, "I sit at the aisle now", "m-1", 6).suggested[0].suggestion.id.clone();
    yes(folder, &id, Some("Aisle seats at the front.")).unwrap();
    let kept = load(folder);
    assert_eq!(kept.get(&seats).map(|memory| (memory.text.as_str(), memory.pinned)), Some(("Aisle seats at the front.", true)));
}

/// What a person did not want kept is not kept in another form.
#[test]
fn a_sentence_turned_down_is_nowhere_in_the_folder_and_is_not_suggested_again() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    let words = "I am Robin Reed and I want a table";
    let id = ran(folder, &Finds::facts(&["Name: Robin Reed."]), words, "m-1", 5).suggested[0].suggestion.id.clone();
    no(folder, &id).unwrap();
    for entry in std::fs::read_dir(folder).unwrap() {
        let text = std::fs::read_to_string(entry.unwrap().path()).unwrap_or_default().to_lowercase();
        assert!(!text.contains("robin") && !text.contains("reed"), "{text}");
    }
    assert_eq!(load(folder).declined.len(), 1);
    assert!(!std::fs::read_to_string(path(folder)).unwrap().contains(&std::fs::read_to_string(folder.join("memories.key")).unwrap()), "the key is not beside the hashes");

    assert!(ran(folder, &Finds::facts(&["name:  robin reed"]), words, "m-2", 6).suggested.is_empty(), "the same sentence");
    let other = ran(folder, &Finds::facts(&["They are called Robin Reed."]), words, "m-2", 7);
    assert_eq!(texts(&other.suggested), ["They are called Robin Reed."], "the same thing in other words can be");
    let decider = Sure::of(&[("asked1", 0.95)]);
    let asked = said("Do remember that I am Robin Reed");
    let weighed = weigh(folder, &Finds::facts(&["Name: Robin Reed."]), decider.as_ref(), &run(&asked, "m-3", 8)).unwrap();
    assert_eq!(weighed.done.len(), 1, "who asks for it now has changed their mind");
    assert!(load(folder).declined.is_empty());
}

#[test]
fn what_looks_like_a_secret_is_told_and_not_suggested() {
    for text in ["Card 4242 4242 4242 4242.", "Their card is [redacted]."] {
        let folder = tempfile::tempdir().unwrap();
        let finds = Finds::facts(&[text]);
        let weighed = weigh(folder.path(), &finds, &Never, &run(&said("My card is 4242 4242 4242 4242"), "m-1", 5)).unwrap();
        assert_eq!(weighed, Weighed { secret: true, ..Weighed::default() }, "{text}");
        assert!(!path(folder.path()).exists(), "nothing of it is written");
    }
}

#[test]
fn a_full_memory_vault_says_so_when_something_is_found_and_when_it_is_kept() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    let fill = |count: usize| {
        change(folder, |kept| {
            kept.memories = (0..count).map(|at| Memory { id: format!("m-{at}"), text: format!("Fact {at}."), ..Memory::default() }).collect();
        })
        .unwrap()
    };
    fill(MAX_MEMORIES);
    let weighed = weigh(folder, &Finds::facts(&["Likes tea."]), &Never, &run(&said("I like tea"), "m-1", 5)).unwrap();
    assert_eq!(weighed, Weighed { full: true, ..Weighed::default() });
    fill(MAX_MEMORIES - 1);
    let id = ran(folder, &Finds::facts(&["Likes tea."]), "I like tea", "m-1", 5).suggested[0].suggestion.id.clone();
    fill(MAX_MEMORIES);
    assert_eq!(yes(folder, &id, None), Err(NotKept::Refused(Refusal::Full)));
    fill(3);
    assert!(yes(folder, &id, None).is_ok(), "it waited until there was room");
}

#[test]
fn a_suggestion_waits_thirty_days_and_leaves_the_file_when_they_are_over() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    ran(folder, &Finds::facts(&["Likes tea."]), "I like tea", "m-1", DAY);
    let end = DAY * (1 + DAYS);
    let_go(folder, end - 1).unwrap();
    let id = load(folder).waiting(end - 1)[0].suggestion.id.clone();
    assert!(load(folder).waiting(end).is_empty(), "too old, though the file still has it");
    assert_eq!(answer(folder, &id, true, None, "2027-01-24", end), Err(NotKept::Gone));
    let_go(folder, end).unwrap();
    assert!(!std::fs::read_to_string(path(folder)).unwrap().contains("tea"));
}

#[test]
fn what_waits_already_waits_once_and_the_last_word_on_a_memory_is_the_one_that_waits() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    let first = ran(folder, &Finds::facts(&["Likes tea."]), "I like tea", "m-1", 5).suggested.remove(0).suggestion;
    let again = ran(folder, &Finds::facts(&["likes tea"]), "Tea is what I like", "m-2", 6).suggested.remove(0).suggestion;
    assert_eq!((again.id.as_str(), again.chat.as_str(), again.at_ms), (first.id.as_str(), "m-2", 6), "one suggestion, where it was last said");
    let seats = has(folder, "Window seats.", By::Ai);
    let changes = |text: &str| Finds::new(serde_json::json!([{"op": "update", "id": seats, "kind": null, "text": text, "site": null}]));
    ran(folder, &changes("Aisle seats."), "The aisle, please", "m-2", 7);
    ran(folder, &changes("Any seat."), "Any seat will do", "m-2", 8);
    assert_eq!(texts(&load(folder).waiting(8)), ["Any seat.", "likes tea"], "the newest first");
}

#[test]
fn a_suggestion_whose_memory_the_person_edited_or_deleted_waits_no_more() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    let seats = has(folder, "Window seats.", By::Ai);
    let finds = Finds::new(serde_json::json!([{"op": "update", "id": seats, "kind": null, "text": "Aisle seats.", "site": null}]));
    let id = ran(folder, &finds, "The aisle, please", "m-1", 5).suggested[0].suggestion.id.clone();
    change(folder, |kept| kept.update(&seats, None, "Window seats by the wing.", By::Person, "", 6)).unwrap().unwrap();
    assert!(load(folder).waiting(7).is_empty());
    assert_eq!(yes(folder, &id, Some("Aisle seats at the front.")), Err(NotKept::Gone));
    assert_eq!(load(folder).get(&seats).unwrap().text, "Window seats by the wing.");
}

#[test]
fn after_three_windows_turned_down_in_a_row_the_person_is_offered_to_stop() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    let mut at = 0;
    let mut window = |texts: &[&str]| {
        at += 1;
        ran(folder, &Finds::facts(texts), "I said something", "m-1", at)
    };
    let first = window(&["Likes tea.", "Likes rain."]);
    for one in &first.suggested {
        no(folder, &one.suggestion.id).unwrap();
    }
    assert_eq!(load(folder).turned_down, 1, "a window with two counts once");
    let second = window(&["Likes figs."]);
    assert!(!second.stop);
    no(folder, &second.suggested[0].suggestion.id).unwrap();
    let third = window(&["Likes snow."]);
    assert!(!third.stop);
    no(folder, &third.suggested[0].suggestion.id).unwrap();
    let fourth = window(&["Likes fog."]);
    assert!(fourth.stop);
    yes(folder, &fourth.suggested[0].suggestion.id, None).unwrap();
    assert!(!window(&["Likes wind."]).stop, "a yes ends the row");
}

#[test]
fn whoever_wants_no_more_suggestions_gets_none_and_keeps_what_is_there() {
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path();
    has(folder, "Lives in Oslo.", By::Person);
    ran(folder, &Finds::facts(&["Likes rain."]), "I like rain", "m-1", 4);
    let shown = ran(folder, &Finds::facts(&["Likes tea."]), "I like tea", "m-1", 5).suggested[0].suggestion.id.clone();
    stop(folder, &[shown, "s-unknown".into()], 6).unwrap();
    let kept = load(folder);
    assert_eq!((kept.keeping(), kept.automatic, kept.memories.len(), kept.turned_down), (Keeping::Off, false, 1, 0));
    assert_eq!(texts(&kept.waiting(6)), ["Likes rain."], "what they were not shown still waits");
    // The person chose so while the writer read.
    let late = ran(folder, &Finds::facts(&["Likes figs."]), "I like figs", "m-1", 7);
    assert_eq!(late, Weighed::default());
}

/// Two windows of one profile: each change of the file is made under its lock, so that none is lost.
#[test]
fn two_windows_that_suggest_and_answer_at_once_lose_nothing() {
    let folder = tempfile::tempdir().unwrap();
    std::thread::scope(|scope| {
        for window in 0..4 {
            let folder = folder.path();
            scope.spawn(move || {
                for at in 0..5 {
                    let text = format!("Likes tea {window} {at}.");
                    let weighed = ran(folder, &Finds::facts(&[&text]), "I like tea", &format!("m-{window}"), 5);
                    let id = &weighed.suggested[0].suggestion.id;
                    if at % 2 == 0 { yes(folder, id, None).unwrap() } else { no(folder, id).unwrap() };
                }
            });
        }
    });
    let kept = load(folder.path());
    assert_eq!((kept.memories.len(), kept.declined.len(), kept.suggested.len()), (12, 8, 0));
}

#[test]
fn a_suggestion_this_sid_cannot_read_costs_no_memory() {
    let folder = tempfile::tempdir().unwrap();
    let file = serde_json::json!({
        "automatic": false, "keeping": "ask",
        "memories": [{"id": "m-1", "kind": "fact", "text": "Lives in Oslo."}],
        "suggested": [{"id": "s-1", "op": "of a later Sid", "text": "?"}, {"id": "s-2", "op": "add", "text": "Likes tea."}],
    });
    std::fs::write(path(folder.path()), file.to_string()).unwrap();
    let kept = load(folder.path());
    assert_eq!((kept.memories.len(), texts(&kept.waiting(0))), (1, vec!["Likes tea."]));
}

#[test]
fn every_word_that_came_to_nothing_has_words_for_the_person() {
    let refusals = [Refusal::Empty, Refusal::Secret, Refusal::Same("m-1".into()), Refusal::Full, Refusal::Unknown, Refusal::Pinned];
    let notes: Vec<&str> = refusals.into_iter().map(|why| NotKept::Refused(why).note()).chain([NotKept::Gone.note(), NotKept::File("C:/a/path".into()).note()]).collect();
    assert!(notes.iter().all(|note| note.ends_with('.') && !note.contains('/')), "{notes:?}");
}
