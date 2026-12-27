//! Private details given through the secure form, looked for afterwards in all that a run leaves (docs/agent-asks.md §11.4 in the app): what its
//! models were sent, in words and in pictures, the run's folder, the mission's record, the chat's file, the diary, the memories, and what the
//! person's side was told, as it is printed. A change that opens a gap fails here.

pub(super) mod counter;

use std::{
    path::Path,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use super::{Scripted, begin, conduct, frozen::kept::{Keeping, Kept}, scratch};
use crate::{
    change::decode_data_url,
    diary::{self, NewOrder, View},
    memories::writer::{remember, words_of_run},
    mission::{Change, FormId, FormReply, FormState, MissionHost, MissionStore, RunCommand, SecureForm, Teller, Told},
    sealed::Sealed,
    secrets::Secrets,
    task::Mode,
    testing::Replying,
    tools::clock::local_now,
};
use counter::{CODE, Counter, IN_FORM, INK, NAME, NUMBER, Office, PASSWORD, tells};

/// The request, whose person said that it is to be sent.
pub(super) const SHEET: &str = r#"{"start_url":"https://permits.example/renew","done_when":"the page confirms that the renewal was sent","requirements":["the parking permit is renewed"],"approach":["Fill in the form, then send it."],"watch_out":["A field left empty."],"allow":{"send":"auto"},"relentless":false,"show_screen":false,"summary":"Renew the parking permit"}"#;
pub(super) const SIGN_IN: &str = r#"{"status":"need_person","message":"The office wants you to sign in.","stop":{"reason":"credentials","problem":"The page asks for a sign-in.","action":"Sign in on the page."},"actions":[]}"#;
pub(super) const ASKS: &str = r#"{"status":"need_person","message":"The form needs a licence number.","question":{"text":"What is your licence number?","about":"Licence number","options":null,"private":true},"stop":{"reason":"missing_detail","problem":"The form needs a licence number.","action":"Give it in the chat."},"actions":[]}"#;
const PRESSES: &str = r#"{"status":"working","message":"Signing in.","actions":[{"kind":"click","target":4,"label":"Sign in","commit":"attest"}]}"#;
const TYPES: &str = r#"{"status":"working","message":"Filling in the number.","actions":[{"kind":"fill","entries":[{"target":3,"vault":"detail_1"}],"check":null}]}"#;
const SENDS: &str = r#"{"status":"working","message":"Sending it.","actions":[{"kind":"click","target":4,"label":"Send the renewal","commit":"send","check":"the page confirms the renewal"}]}"#;
pub(super) const SENT: &str = r#"{"status":"done","message":"The renewal is sent.","answer":"Your permit is renewed. The reference is 4-118.","source":[{"node":1,"text":"Your renewal was sent. Reference 4-118."}],"actions":[]}"#;

const MET: &[&str] = &["0.97"];
/// What the decision model says: the request is met, the button does nothing that needs leave, and the question is about the licence's field.
pub(super) const IN_ITS_FIELD: &[(&str, &[&str])] =
    &[("r1", MET), ("s0", MET), ("s1", MET), ("supported", MET), ("matches", MET), ("e1", &["nothing"]), ("reply", &["other"]), ("q1", &["Licence number"])];
/// The same, of a question that no field of the page is surely about.
const BY_ITS_KEY: &[(&str, &[&str])] = &[("r1", MET), ("s0", MET), ("s1", MET), ("supported", MET), ("matches", MET), ("e1", &["nothing"]), ("reply", &["other"])];

/// What the person does when they are told something: with the form that is up, with the page itself, or with the run.
type Person = Box<dyn FnMut(&Told, &mut Office) -> Option<Does> + Send>;

pub(super) enum Does {
    Form(FormId, FormReply),
    Says(RunCommand),
    /// Stops the run.
    Stops,
}

/// Everything they are asked for, typed into the form by the names of its fields.
pub(super) fn fills(form: &SecureForm) -> Option<Does> {
    let known = [("E-mail", NAME), ("Password", PASSWORD), ("Code", CODE), ("Licence number", NUMBER)];
    let values = form.fields.iter().filter_map(|field| known.iter().find(|(name, _)| *name == field.name).map(|(_, words)| (field.id.clone(), Sealed::from(*words)))).collect();
    Some(Does::Form(form.id, FormReply::Fill { values }))
}

/// The form that `told` shows, when it can be filled in.
pub(super) fn open(told: &Told) -> Option<&SecureForm> {
    match told {
        Told::Form(Some(form)) if form.state.takes_words() => Some(form),
        _ => None,
    }
}

/// What a run came to.
struct Left {
    result: Result<String, String>,
    office: Office,
    states: Vec<FormState>,
}

/// Plays a run at the office with its person there, as the app does: each thing it tells is recorded in its mission, and what the person does
/// with the form goes through the mission. Then looks through all that is left of it.
fn plays(name: &str, office: Office, replies: &[&str], reads: &'static [(&'static str, &'static [&'static str])], mut person: Person) -> Left {
    let goal = "Renew my parking permit";
    let kept = Kept::default();
    let mut clients = Scripted::new("act", "{}", &Arc::default());
    (clients.sheet, clients.step, clients.reads) = (SHEET, SENT, reads);
    clients.before.lock().unwrap().extend(replies.iter().map(|reply| (*reply).to_owned()));
    let (mut job, mut lines, seen, commands, runs) = begin(&format!("private-{name}"), goal, clients);
    job.options.clients = Arc::new(Keeping { inner: job.options.clients.clone(), kept: kept.clone() });
    // Read in words and seen in pictures, as the app has it.
    job.options.mode = Mode::Hybrid;
    let office = Arc::new(Mutex::new(office));
    lines.host = Box::new(Counter { cards: IN_FORM, seen: seen.clone(), office: office.clone() });
    // The mission, kept in a folder of its own beside the run's.
    let own = scratch(&format!("private-{name}-own"));
    let mut host = MissionHost::new(Some(MissionStore::new(own.join("missions"))));
    let id = host.open();
    host.record(&id, Change::Begun { goal: goal.into() });
    let host = Arc::new(Mutex::new(host));
    let (records, mission) = (host.clone(), id.clone());
    let record = move |told: &Told| {
        let mut host = records.lock().unwrap();
        let leg = host.snapshot(&mission).unwrap().leg;
        host.record(&mission, told.change(leg));
    };
    let quietly = record.clone();
    lines.teller = Teller::new(move |told| quietly(&told));
    // What the person's side is told and does, as it is printed.
    let printed = Arc::new(Mutex::new(Vec::new()));
    let states = Arc::new(Mutex::new(Vec::new()));
    let (prints, turns, page, stop) = (printed.clone(), states.clone(), office.clone(), seen.stopped.clone());
    let (fills_in, mission) = (host.clone(), id.clone());
    *seen.hears.lock().unwrap() = Some(Box::new(move |told| {
        record(told);
        prints.lock().unwrap().push(format!("{told:#?}"));
        if let Told::Form(Some(form)) = told {
            turns.lock().unwrap().push(form.state);
        }
        let does = person(told, &mut page.lock().unwrap());
        let said = match does {
            None => return,
            Some(Does::Stops) => return stop.store(true, std::sync::atomic::Ordering::Release),
            Some(Does::Says(command)) => vec![command],
            Some(Does::Form(form, reply)) => {
                let mut host = fills_in.lock().unwrap();
                // A view has the form from the mission, with the number of the run in its id.
                let leg = host.snapshot(&mission).unwrap().leg;
                let effects = host.fill_in(&mission, FormId { leg, ..form }, reply).expect("the mission");
                assert_eq!(effects.refused, None, "{:#?}", host.snapshot(&mission));
                prints.lock().unwrap().push(format!("{effects:#?}"));
                effects.commands
            }
        };
        for command in said {
            prints.lock().unwrap().push(format!("{command:?}"));
            commands.send(command).expect("the run hears the person");
        }
    }));
    let chat = job.chat.clone();
    let running = thread::spawn(move || conduct(job, &lines));
    let begun = Instant::now();
    while !running.is_finished() {
        assert!(begun.elapsed() < Duration::from_secs(60), "{name} does not end: {:#?}", seen.told.lock().unwrap());
        thread::sleep(Duration::from_millis(5));
    }
    let result = running.join().expect("a run without a fault");
    *seen.hears.lock().unwrap() = None;
    let (answered, text) = (result.is_ok(), result.clone().unwrap_or_else(|error| error));
    host.lock().unwrap().record(&id, Change::Finished { answered, text, sources: Vec::new() });

    // What is kept of the person once the run ended: their order in the diary, and what lasts of what they said.
    let (person, now) = (own.join("person"), local_now());
    std::fs::create_dir_all(&person).unwrap();
    diary::record(&person, NewOrder { text: goal, view: View::Panel, mission: &id, at: now }, &Secrets::default()).unwrap();
    let said = words_of_run(host.lock().unwrap().snapshot(&id).unwrap());
    let writer = kept.model("the memory writer", Replying::new(r#"{"changes":[]}"#).0);
    remember(&person, &writer, &said, "2026-03-02", 0).unwrap();
    std::fs::write(own.join("chat.jsonl"), chat.snapshot().iter().map(|line| line.to_json() + "\n").collect::<String>()).unwrap();

    let (words, pictures) = kept.all();
    assert!(!pictures.is_empty(), "{name}: the models see the page");
    let printed = printed.lock().unwrap().clone();
    for (what, texts) in [("a request", &words), ("what is printed", &printed), ("how it ended", &vec![format!("{result:?}"), chat.render().full])] {
        for text in texts {
            assert_eq!(tells(text), None, "{name}: in {what}: {text}");
        }
    }
    for picture in &pictures {
        assert!(!has_ink(&decode_data_url(picture).expect("a picture")), "{name}: in a picture a model was sent");
    }
    let mut files = 0;
    for folder in [&runs, &own] {
        looks_through(name, folder, &mut files);
        let _ = std::fs::remove_dir_all(folder);
    }
    assert!(files >= 5, "{name}: {files} files");
    drop(seen);
    let office = std::mem::take(&mut *office.lock().unwrap());
    let states = states.lock().unwrap().clone();
    Left { result, office, states }
}

/// Looks for private words in every file of a folder: in its words, and in its pictures, kept as files or within one.
fn looks_through(name: &str, folder: &Path, files: &mut usize) {
    for entry in std::fs::read_dir(folder).expect("a folder of the run").flatten() {
        let path = entry.path();
        if path.is_dir() {
            looks_through(name, &path, files);
            continue;
        }
        *files += 1;
        let bytes = std::fs::read(&path).unwrap();
        if image::guess_format(&bytes).is_ok() {
            assert!(!has_ink(&bytes), "{name}: in the picture {}", path.display());
            continue;
        }
        // A line's end is written as two characters in most of them.
        let text = String::from_utf8_lossy(&bytes).replace("\\n", "\n");
        assert_eq!(tells(&text), None, "{name}: in {}", path.display());
        for picture in text.match_indices("data:image/").map(|(at, _)| text[at..].split('"').next().unwrap_or_default()) {
            if let Ok(bytes) = decode_data_url(picture) {
                assert!(!has_ink(&bytes), "{name}: in a picture of {}", path.display());
            }
        }
    }
}

/// Whether a picture has the colour that private words are drawn in: pressed into a JPEG, a colour comes out a little different.
fn has_ink(picture: &[u8]) -> bool {
    let near = |one: u8, other: u8| one.abs_diff(other) < 60;
    image::load_from_memory(picture).is_ok_and(|picture| picture.to_rgb8().pixels().any(|pixel| pixel.0.iter().zip(INK).all(|(one, other)| near(*one, other))))
}

fn typed(office: &Office, words: &[&str]) {
    for words in words {
        assert!(office.typed.iter().any(|typed| typed == words), "{:?}", office.typed);
    }
}

#[test]
fn one_that_works() {
    let office = Office { codes: true, echoes: true, ..Office::default() };
    let left = plays("works", office, &[SIGN_IN, SIGN_IN, ASKS, ASKS], IN_ITS_FIELD, Box::new(|told, _| open(told).and_then(fills)));
    assert!(left.result.is_ok(), "{:?}", left.result);
    typed(&left.office, &[NAME, PASSWORD, CODE, NUMBER]);
    assert!(left.office.inked > 0, "the page did write back what it was given");
    use FormState::{Done, Filling, Open, Sent};
    assert_eq!(left.states, [Open, Filling, Sent, Open, Filling, Sent, Done, Open, Filling, Sent, Done]);
}

/// The site does not take the password and writes it into its message; the person leaves the form then, and has the run look at that page.
#[test]
fn one_that_is_refused() {
    let office = Office { refuses: 1, ..Office::default() };
    let mut waits = 0;
    let person = move |told: &Told, office: &mut Office| {
        if let Told::Paused(_) = told {
            waits += 1;
            if waits == 3 {
                office.by_hand(&[(2, NAME), (3, PASSWORD)]);
                office.sent_by_hand();
            }
            if waits > 1 {
                return Some(Does::Says(RunCommand::Continue));
            }
        }
        let form = open(told)?;
        if form.again > 0 { Some(Does::Form(form.id, FormReply::Skip)) } else { fills(form) }
    };
    let left = plays("refused", office, &[SIGN_IN, SIGN_IN, SIGN_IN, SENDS], BY_ITS_KEY, Box::new(person));
    assert!(left.result.is_ok(), "{:?}", left.result);
    assert!(left.office.inked > 0, "the page wrote the password into its message");
    assert_eq!(left.states, [FormState::Open, FormState::Filling, FormState::Sent, FormState::Open]);
    assert!(left.office.typed.iter().filter(|words| *words == PASSWORD).count() == 2);
}

/// The page shows what is typed, and the form is filled in and not sent: it stands there when the run looks, and is sent by the run.
#[test]
fn one_that_the_page_shows_in_the_clear() {
    let office = Office { open: true, buttonless: true, echoes: true, ..Office::default() };
    let left = plays("clear", office, &[SIGN_IN, SIGN_IN, PRESSES, SENDS], IN_ITS_FIELD, Box::new(|told, _| open(told).and_then(fills)));
    assert!(left.result.is_ok(), "{:?}", left.result);
    typed(&left.office, &[NAME, PASSWORD]);
    assert!(left.office.inked > 1, "it was in the clear before the run sent it, and after");
    assert_eq!(left.states, [FormState::Open, FormState::Filling, FormState::Filled, FormState::Done]);
}

/// The person types it on the page, has the page show their password, and leaves it standing there.
#[test]
fn one_by_hand_with_the_password_shown() {
    let person = |told: &Told, office: &mut Office| match told {
        Told::Form(Some(form)) if form.state == FormState::ByHand => {
            office.open = true;
            office.by_hand(&[(2, NAME), (3, PASSWORD)]);
            Some(Does::Says(RunCommand::Continue))
        }
        told => open(told).map(|form| Does::Form(form.id, FormReply::ByHand)),
    };
    let left = plays("hand", Office::default(), &[SIGN_IN, SIGN_IN, PRESSES, SENDS], IN_ITS_FIELD, Box::new(person));
    assert!(left.result.is_ok(), "{:?}", left.result);
    typed(&left.office, &[PASSWORD]);
    assert!(left.office.inked > 0, "the page showed it");
    assert_eq!(left.states, [FormState::Open, FormState::ByHand]);
}

#[test]
fn one_that_is_typed_by_its_key() {
    let office = Office { stage: counter::Stage::Renewal, echoes: true, ..Office::default() };
    let left = plays("key", office, &[ASKS, TYPES, SENDS], BY_ITS_KEY, Box::new(|told, _| open(told).and_then(fills)));
    assert!(left.result.is_ok(), "{:?}", left.result);
    typed(&left.office, &[NUMBER]);
    assert!(left.office.inked > 0, "it stood in the page's field, and in what the page said after");
    assert_eq!(left.states, [FormState::Open, FormState::Filled, FormState::Done]);
}

#[test]
fn one_that_is_stopped_halfway() {
    for (at, name) in [(FormState::Filling, "stopped-filling"), (FormState::Sent, "stopped-sent")] {
        let person = move |told: &Told, _: &mut Office| match told {
            Told::Form(Some(form)) if form.state == at => Some(Does::Stops),
            told => open(told).and_then(fills),
        };
        let left = plays(name, Office { open: true, echoes: true, ..Office::default() }, &[SIGN_IN, SIGN_IN], IN_ITS_FIELD, Box::new(person));
        assert_eq!(left.result, Err("Stopped.".to_owned()), "{name}");
        assert_eq!(left.states.last(), Some(&at));
        if at == FormState::Sent { typed(&left.office, &[PASSWORD]) } else { assert!(left.office.typed.is_empty(), "nothing is typed for a run that was stopped") }
    }
}

/// What the tests above look with does find such words, in any spelling, and such a picture.
#[test]
fn the_words_are_found_where_they_are() {
    for text in ["Quiet-Harbour-7", "QUIET HARBOUR 7", "quietharbour7", "{\"value\":\"kt 40 118\"}", "KT40118", "qx7rm2"] {
        assert!(tells(text).is_some(), "{text}");
    }
    assert_eq!(tells("Your permit is renewed. The reference is 4-118."), None);
    let mut picture = image::RgbImage::from_pixel(8, 8, image::Rgb([240, 240, 240]));
    let jpeg = |picture: &image::RgbImage| {
        let mut bytes = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 85).encode_image(picture).unwrap();
        bytes
    };
    assert!(!has_ink(&jpeg(&picture)));
    picture.pixels_mut().for_each(|pixel| pixel.0 = INK);
    assert!(has_ink(&jpeg(&picture)));
}
