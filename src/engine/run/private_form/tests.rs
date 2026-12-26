//! Which form the person is shown, what code checks of it, when its button may be pressed, and what the run hears of its end.

use std::sync::{Arc, Mutex};

use super::choice::{made_of, plain};
use super::checks::{grew, other_site, site, still_there};
use super::*;
use crate::forms::{CardPart, FormButton, FormField};
use crate::observe::RequiredField;
use crate::ports::{Decision, Part, QuestionKind};
use crate::testing::{Never, Reads, Replying, Sure};

const PAGE: &str = "https://permits.example/renew";

fn field(id: u64, kind: FieldKind, name: &str) -> FormField {
    FormField { id, kind, name: name.into(), masked: matches!(kind, FieldKind::Password | FieldKind::NewPassword), boxes: 1, ..FormField::default() }
}

fn form(id: u64, fields: Vec<FormField>, button: &str) -> PageForm {
    PageForm { id, url: PAGE.into(), fields, button: Some(FormButton { id: 90 + id, name: button.into() }), ..PageForm::default() }
}

fn sign_in() -> PageForm {
    form(1, vec![field(11, FieldKind::Username, "E-mail"), field(12, FieldKind::Password, "Password")], "Sign in")
}

fn join() -> PageForm {
    form(2, vec![field(21, FieldKind::Username, "E-mail"), field(22, FieldKind::NewPassword, "Choose a password")], "Join")
}

fn renewal() -> PageForm {
    form(3, vec![field(31, FieldKind::Other, "Full name"), field(32, FieldKind::Other, "Licence number")], "Send the renewal")
}

/// A page where a permit is paid for: who it is for, and a card.
fn till() -> PageForm {
    let card = |id: u64, part: CardPart, name: &str| FormField { card: Some(part), ..field(id, FieldKind::Card, name) };
    let whole = [card(52, CardPart::Holder, "Name on card"), card(53, CardPart::Number, "Card number"), card(54, CardPart::Expiry, "Expires"), card(55, CardPart::Code, "CVC")];
    form(5, std::iter::once(field(51, FieldKind::Other, "Full name")).chain(whole).collect(), "Pay 90 €")
}

fn hands_over(reason: StopReason) -> StopInfo {
    StopInfo { reason, problem: "The site asks for your sign-in.".into(), action: "Sign in on the page.".into() }
}

fn asks(id: &str, text: &str, about: &str) -> Question {
    Question { id: id.into(), text: text.into(), about: about.into(), private: true, page: PAGE.into(), ..Question::default() }
}

/// A run whose decision model answers as told, with the questions it was asked.
fn reading(answers: &[(&str, &[&str])]) -> (Agent, String, Arc<Mutex<Vec<Decision>>>) {
    let (decider, asked) = Reads::of(answers);
    let agent = Agent::new(Config { answer_waits: true, ..Config::default() }, Replying::new("{}").0).with_decider(decider);
    let id = agent.start(Task::new("renew the permit"), Profile::default());
    (agent, id, asked)
}

fn names(made: &Made) -> Vec<&str> {
    made.slots.iter().map(|slot| slot.field.name.as_str()).collect()
}

#[test]
fn the_form_that_html_marks_is_the_one_and_no_model_is_asked() {
    let agent = Agent::new(Config::default(), Replying::new("{}").0).with_decider(Box::new(Never));
    let id = agent.start(Task::new("read the orders"), Profile::default());
    let made = agent.form_for_hand(&id, &hands_over(StopReason::Credentials), &[renewal(), sign_in()]).unwrap();
    assert_eq!((made.page.as_ref().unwrap().id, names(&made)), (1, vec!["E-mail", "Password"]));
    let fields: Vec<_> = made.slots.iter().map(|slot| (slot.on_page, slot.field.private, slot.field.required, slot.field.shown)).collect();
    assert_eq!(fields, [(Some(11), false, true, false), (Some(12), true, true, false)], "a user name is read as it is typed; a password is not");
    assert!(made.questions().is_empty());
    // A code that is asked for goes into the code's field, though a sign-in stands beside it.
    let code = form(4, vec![FormField { boxes: 6, ..field(41, FieldKind::Code, "Code") }], "Verify");
    let made = agent.form_for_hand(&id, &hands_over(StopReason::VerificationCode), &[sign_in(), code]).unwrap();
    assert_eq!((names(&made), made.slots[0].field.boxes), (vec!["Code"], 6));
    // What cannot be typed is no form's.
    assert_eq!(agent.form_for_hand(&id, &hands_over(StopReason::Captcha), &[sign_in()]), None);
}

#[test]
fn of_two_forms_the_run_s_words_tell_and_what_is_not_sure_is_done_by_hand() {
    let stop = hands_over(StopReason::Credentials);
    let (agent, id, asked) = reading(&[("form", &["Join", "none"])]);
    let made = agent.form_for_hand(&id, &stop, &[sign_in(), join()]).unwrap();
    assert_eq!(names(&made), ["E-mail", "Choose a password"]);
    assert_eq!(agent.form_for_hand(&id, &stop, &[sign_in(), join()]), None, "it cannot be told");
    let asked = asked.lock().unwrap();
    let question = &asked[0].questions["form"];
    assert!(question.instructions.contains(&stop.problem) && question.options["f1"].contains("\"E-mail\", \"Password\" and the button \"Sign in\""), "{question:?}");
    // With no model to ask, it is not sure either.
    let alone = Agent::new(Config::default(), Replying::new("{}").0);
    let id = alone.start(Task::new("read the orders"), Profile::default());
    assert_eq!(alone.form_for_hand(&id, &stop, &[sign_in(), join()]), None);
}

#[test]
fn a_question_s_field_is_picked_by_its_name_and_never_by_what_a_field_holds() {
    let (agent, id, asked) = reading(&[("q1", &["Licence number"])]);
    let mut page = renewal();
    page.fields[0].holds = 8;
    let made = agent.form_for_questions(&id, PAGE, &[asks("q4", "What is your licence number?", "Licence number")], &[sign_in(), page]).unwrap();
    assert_eq!((names(&made), made.slots[0].on_page, made.questions()), (vec!["Licence number"], Some(32), vec!["q4".to_owned()]));
    assert!(made.slots[0].field.private);
    let asked = asked.lock().unwrap();
    let options = &asked[0].questions["q1"].options;
    assert!(asked[0].questions["q1"].kind == QuestionKind::Choice && options.values().all(|option| !option.contains("Full name")), "a field that holds something is none of them: {options:?}");
    assert!(options["f3"].contains("of the form with the button \"Send the renewal\""), "{options:?}");
    let [Part::Text(state)] = asked[0].state.as_slice() else { panic!("no picture is shown: {:?}", asked[0].state) };
    assert!(!state.contains(PAGE), "{state}");
}

#[test]
fn questions_of_one_form_are_asked_in_one_and_one_with_no_field_is_typed_by_its_key() {
    let questions = [asks("q1", "What is your licence number?", "Licence number"), asks("q2", "And your name on it?", "Name"), asks("q3", "Your password?", "Password")];
    let (agent, id, _) = reading(&[("q1", &["Licence number"]), ("q2", &["Full name"]), ("q3", &["\"Password\""])]);
    let forms = [renewal(), sign_in()];
    let made = agent.form_for_questions(&id, PAGE, &questions, &forms).unwrap();
    assert_eq!((names(&made), made.questions()), (vec!["Licence number", "Full name"], vec!["q1".to_owned(), "q2".to_owned()]), "the third goes into another form");
    // Nothing is sure: one field under the question's own name for each.
    let (agent, id, _) = reading(&[]);
    let made = agent.form_for_questions(&id, PAGE, &questions[..2], &forms).unwrap();
    assert_eq!((names(&made), made.page.is_none(), made.slots[0].on_page), (vec!["Licence number", "Name"], true, None));
    assert_eq!(agent.form_for_questions(&id, "http://permits.example/renew", &questions, &[]), None, "nothing private goes in the open");
    // Two questions never go into one field.
    let (agent, id, _) = reading(&[("q1", &["Licence number"]), ("q2", &["Licence number"])]);
    assert_eq!(agent.form_for_questions(&id, PAGE, &questions[..2], &forms).unwrap().questions(), ["q1"]);
}

#[test]
fn a_question_that_comes_while_the_form_is_open_joins_it_when_it_goes_the_same_way() {
    let (agent, id, _) = reading(&[("q1", &["Licence number", "Full name", "\"Password\"", "none"])]);
    let forms = [renewal(), sign_in()];
    let mut made = agent.form_for_questions(&id, PAGE, &[asks("q1", "Your licence number?", "Licence number")], &forms).unwrap();
    assert!(agent.add_questions(&id, &mut made, &[asks("q2", "Your name?", "Name")], &forms));
    assert_eq!((names(&made), made.slots[1].field.id.as_str()), (vec!["Licence number", "Full name"], "2"));
    assert!(!agent.add_questions(&id, &mut made, &[asks("q3", "Your password?", "Password")], &forms), "it goes into another form");
    assert!(!agent.add_questions(&id, &mut made, &[asks("q4", "Your PIN?", "PIN")], &forms), "it is typed by its key");
}

/// How each field stands in the form: its number, its name, whether it is private and needed, and the question it answers.
fn slots(made: &Made) -> Vec<(&str, &str, bool, bool, Option<&str>)> {
    made.slots.iter().map(|slot| (slot.field.id.as_str(), slot.field.name.as_str(), slot.field.private, slot.field.required, slot.question.as_deref())).collect()
}

/// A run asks one question at a time, and nobody gives a card in four parts.
#[test]
fn whoever_is_asked_for_a_part_of_a_card_is_asked_for_all_of_it() {
    let (agent, id, asked) = reading(&[("q1", &["Card number", "CVC", "CVC"])]);
    let number = asks("q1", "What is your card number?", "Card number");
    let mut made = agent.form_for_questions(&id, PAGE, &[number], &[till()]).unwrap();
    // In the order the page has them, and without what is no part of the card.
    let rest = [("2", "Name on card", false, false, None), ("1", "Card number", true, true, Some("q1")), ("3", "Expires", true, true, None), ("4", "CVC", true, true, None)];
    assert_eq!(slots(&made), rest);
    assert_eq!(made.slots.iter().map(|slot| slot.field.card).collect::<Vec<_>>(), [Some(CardPart::Holder), Some(CardPart::Number), Some(CardPart::Expiry), Some(CardPart::Code)]);
    // The run asks for the next part while the form is open: it is there already.
    assert!(agent.add_questions(&id, &mut made, &[asks("q2", "And the security code?", "Security code")], &[till()]));
    assert_eq!((slots(&made)[..3] == rest[..3], slots(&made)[3]), (true, ("4", "CVC", true, true, Some("q2"))));
    assert!(!agent.add_questions(&id, &mut made, &[asks("q3", "The code on the back?", "Code")], &[till()]), "it has its question");
    assert_eq!(asked.lock().unwrap().len(), 3);
    // What was answered another way is not asked for any more, and the rest goes with the last question about the card.
    let mut left = made.clone();
    left.keep_open(&["q2".into()]);
    assert_eq!(names(&left), ["Name on card", "Expires", "CVC"]);
    left.keep_open(&[]);
    assert!(left.slots.is_empty());
    made.keep_asked();
    assert_eq!(names(&made), ["Card number", "CVC"], "without its page, only what was asked for");
}

#[test]
fn a_card_that_is_asked_for_beside_something_else_comes_and_goes_by_itself() {
    let (agent, id, _) = reading(&[("q1", &["Full name", "Card number", "Full name"])]);
    let mut page = till();
    page.fields[3].holds = 5;
    let mut made = agent.form_for_questions(&id, PAGE, &[asks("q1", "Your full name?", "Name")], std::slice::from_ref(&page)).unwrap();
    assert_eq!(names(&made), ["Full name"], "nobody asked for a card");
    assert!(agent.add_questions(&id, &mut made, &[asks("q2", "Your card number?", "Card number")], std::slice::from_ref(&page)));
    assert_eq!(names(&made), ["Full name", "Card number", "Name on card", "CVC"], "what is typed already keeps its place, and a filled field is not asked for");
    made.keep_open(&["q1".into()]);
    assert_eq!(slots(&made), [("1", "Full name", true, false, Some("q1"))]);
    made.keep_open(&[]);
    // A number is never given twice: what was typed under it was for another field.
    assert!(agent.add_questions(&id, &mut made, &[asks("q3", "Your full name?", "Name")], &[page]));
    assert_eq!(slots(&made), [("5", "Full name", true, false, Some("q3"))]);
}

#[test]
fn what_a_card_may_do_without_is_not_needed() {
    let mut page = till();
    // A middle name, which HTML has a mark for and a card no part of its own.
    page.fields.push(field(56, FieldKind::Card, "Middle name"));
    page.fields[1].required = true;
    let made = made_of(&page).unwrap();
    assert_eq!(made.slots.iter().map(|slot| slot.field.required).collect::<Vec<_>>(), [false, true, true, true, true, false]);
    assert_eq!(made.slots.iter().map(|slot| slot.field.private).collect::<Vec<_>>(), [true, false, true, true, true, true], "sites show the name on a card");
}

#[test]
fn a_long_form_asks_for_what_html_marks_and_names_are_plain() {
    let mut fields: Vec<FormField> = (0..12).map(|at| field(100 + at, FieldKind::Other, &format!("Line {at}"))).collect();
    fields.push(field(200, FieldKind::Username, "E-mail"));
    fields.push(field(201, FieldKind::NewPassword, "Password"));
    let made = made_of(&form(9, fields.clone(), "Apply")).unwrap();
    assert_eq!(names(&made), ["E-mail", "Password"]);
    fields.iter_mut().for_each(|field| field.holds = 3);
    assert_eq!(made_of(&form(9, fields, "Apply")), None);
    assert_eq!(plain("  Licence\n number\u{202e}\u{200b} "), "Licence number");
    let long = plain(&"word ".repeat(20));
    assert!(long.chars().count() <= 40 && long.ends_with('…'), "{long}");
    let open = made_of(&form(9, vec![FormField { masked: false, ..field(1, FieldKind::Password, "Password") }], "Go")).unwrap();
    assert!(open.slots[0].field.shown, "the page shows what is typed there");
}

#[test]
fn a_site_is_told_by_its_address_alone() {
    assert_eq!(site("https://login.shop.example/a"), site("https://www.shop.example/"));
    assert_ne!(site("https://shop.example/"), site("https://shop.example.evil.example/"));
    assert_eq!((site("http://localhost:3000/"), site("http://127.0.0.1:3000/")), ("localhost".into(), "127.0.0.1".into()));
    assert_ne!(site("https://192.168.1.10/"), site("https://10.0.1.10/"));
    assert_eq!(other_site("https://login.shop.example/in", "https://shop.example/"), "");
    assert_eq!(other_site("", "https://shop.example/"), "");
    assert_eq!(other_site("https://collect.example/in", "https://shop.example/"), "https://collect.example/in");
    assert!(safe(&sign_in()) && !safe(&PageForm { url: "http://permits.example/".into(), ..sign_in() }));
    assert!(!safe(&PageForm { page: "http://permits.example/".into(), ..sign_in() }), "the page around it could be changed on its way");
    assert!(!safe(&PageForm { sends_to: "http://permits.example/in".into(), ..sign_in() }), "it is sent in the open");
    assert!(safe(&PageForm { sends_to: "https://collect.example/in".into(), ..sign_in() }), "the person is told where it goes");
}

#[test]
fn the_form_is_the_same_one_only_with_its_address_and_its_fields() {
    let made = made_of(&sign_in()).unwrap();
    let there = |form: PageForm, pressed: bool| still_there(&made, &[renewal(), form], pressed);
    let mut anew = sign_in();
    (anew.id, anew.fields[0].id, anew.fields[1].id) = (7, 71, 72);
    let found = there(anew, true).expect("drawn anew, it is the same");
    assert_eq!(found.slots.iter().map(|slot| slot.on_page).collect::<Vec<_>>(), [Some(71), Some(72)]);
    let mut said = sign_in();
    said.fields[0].name = "E-mail (required)".into();
    assert!(there(said, true).is_some(), "a name that says more is the same field's");
    let mut paid = sign_in();
    paid.button = Some(FormButton { id: 91, name: "Pay 90 €".into() });
    assert!(there(paid.clone(), true).is_none() && there(paid, false).is_some(), "another button is not pressed for the one that was read");
    let mut plain = sign_in();
    plain.fields[1].kind = FieldKind::Other;
    assert!(there(plain, false).is_none(), "the password box is another field");
    for url in ["https://permits.example.evil.example/renew", "http://permits.example/renew"] {
        assert!(there(PageForm { url: url.into(), ..sign_in() }, false).is_none(), "{url}");
    }
    assert!(there(PageForm { page: "https://evil.example/".into(), ..sign_in() }, false).is_none(), "it stands inside another page");
    let two = PageForm { id: 7, fields: vec![field(71, FieldKind::Username, "E-mail"), field(72, FieldKind::Password, "Password"), field(73, FieldKind::Password, "Password")], ..sign_in() };
    assert!(there(two, false).is_none(), "which of the two is not sure");
}

#[test]
fn a_private_field_that_holds_more_was_typed_in_on_the_page() {
    let before = made_of(&sign_in()).unwrap();
    let with = |user: usize, password: usize| {
        let mut now = before.clone();
        let page = now.page.as_mut().unwrap();
        (page.fields[0].holds, page.fields[1].holds) = (user, password);
        now
    };
    assert!(!grew(&before, &with(0, 0)) && !grew(&before, &with(9, 0)), "a page fills in a user name by itself");
    assert!(grew(&before, &with(0, 1)) && !grew(&with(0, 4), &with(0, 0)));
}

/// The press of the sign-in in a run of this way of taking part, whose decision model reads its button as `effect`.
fn press(autonomy: Autonomy, effect: &str, made: &Made, seen: &Observation) -> Press {
    let (decider, _) = Reads::of(&[("e1", &[effect])]);
    let agent = Agent::new(Config::default(), Replying::new("{}").0).with_decider(decider);
    let id = agent.start(Task::new("read the orders").with_autonomy(autonomy), Profile::default());
    agent.form_press(&id, made, seen)
}

#[test]
fn the_button_is_pressed_only_when_the_run_could_press_it() {
    let seen = Observation { url: PAGE.into(), ..Observation::default() };
    let made = made_of(&sign_in()).unwrap();
    assert_eq!(press(Autonomy::Ask, "nothing", &made, &seen), Press::Goes);
    assert_eq!(press(Autonomy::Ask, "create_account", &made, &seen), Press::Asks(Irreversible::CreateAccount));
    assert_eq!(press(Autonomy::Ask, "fails", &made, &seen), Press::Stays, "nobody could read it");
    assert_eq!(press(Autonomy::Auto, "fails", &made, &seen), Press::Goes, "nothing is asked of a run that may do it all");
    let mut bare = made.clone();
    bare.page.as_mut().unwrap().button = None;
    assert_eq!(press(Autonomy::Auto, "nothing", &bare, &seen), Press::Stays);
    // What the page requires and the form does not ask for keeps it from being pressed.
    let mut lacks = made.clone();
    lacks.page.as_mut().unwrap().fields.push(FormField { required: true, ..field(13, FieldKind::Other, "Branch") });
    assert_eq!(press(Autonomy::Auto, "nothing", &lacks, &seen), Press::Stays);
    let requires = |label: &str, form: &str, answered: bool| RequiredField { label: label.into(), form: form.into(), answered, ..RequiredField::default() };
    let with = |other: RequiredField| Observation { required: vec![requires("E-mail", "in", false), other], ..seen.clone() };
    assert_eq!(press(Autonomy::Auto, "nothing", &made, &with(requires("Region", "in", false))), Press::Stays, "a list of the same form is not chosen from");
    assert_eq!(press(Autonomy::Auto, "nothing", &made, &with(requires("Region", "in", true))), Press::Goes);
    assert_eq!(press(Autonomy::Auto, "nothing", &made, &with(requires("Search", "find", false))), Press::Goes, "another form's is none of its concern");
}

#[test]
fn leave_for_the_press_is_asked_once_and_the_model_is_not_told_to_press_again() {
    let agent = Agent::new(Config::default(), Replying::new("{}").0);
    let begin = || agent.start(Task::new("join the library"), Profile::default());
    let kind = Irreversible::CreateAccount;
    let id = begin();
    let question = agent.ask_press(&id, PAGE, "Join", kind).unwrap();
    assert_eq!((question.text.as_str(), question.allows), ("May the run create an account on your behalf (\"Join\")? Answer yes or no.", Some(kind)));
    assert_eq!(agent.ask_press(&id, PAGE, "Join", kind), None);
    agent.answer_decided(&id, &question.id, "Allow", Some(true)).unwrap();
    assert_eq!(agent.press_answered(&id, PAGE, kind), Some(Press::Goes));
    let words = |id: &str| {
        let session = agent.session(id).unwrap();
        let s = session.lock().unwrap();
        (s.inbox.clone(), s.notes.clone())
    };
    assert_eq!(words(&id), (vec![], vec![]));
    let id = begin();
    let question = agent.ask_press(&id, PAGE, "Join", kind).unwrap();
    agent.answer_decided(&id, &question.id, "Don't allow", Some(false)).unwrap();
    assert_eq!(agent.press_answered(&id, PAGE, kind), Some(Press::Stays));
    let (inbox, notes) = words(&id);
    assert!(inbox.is_empty() && notes[0].contains("does not allow the run to create an account"), "{notes:?}");
}

#[test]
fn the_run_hears_the_sentences_it_always_heard() {
    let agent = Agent::new(Config { answer_waits: true, ..Config::default() }, Replying::new("{}").0);
    let id = agent.start(Task::new("renew the permit"), Profile::default());
    let session = agent.session(&id).unwrap();
    let stop = hands_over(StopReason::Credentials);
    session.lock().unwrap().awaiting = Some(Awaiting::hand(stop.clone(), "Waiting.".into(), None, PAGE.into(), Typing::default()));
    agent.form_given(&id, &[]).unwrap();
    {
        let mut s = session.lock().unwrap();
        assert_eq!((s.awaiting.is_none(), std::mem::take(&mut s.notes)), (true, vec![handed_note(&stop)]));
        s.questions = vec![asks("q1", "What is your licence number?", "Licence number"), asks("q2", "Your PIN?", ""), Question { private: false, ..asks("q3", "Which day?", "") }];
        s.awaiting = Some(Awaiting::answer("q1".into(), stop.clone(), "Waiting.".into(), None));
    }
    assert_eq!(agent.private_questions(&id).iter().map(|question| question.id.as_str()).collect::<Vec<_>>(), ["q1", "q2"]);
    agent.form_given(&id, &["q1".into()]).unwrap();
    {
        let mut s = session.lock().unwrap();
        let said = "While the run waited, the person worked on the page for what you handed them: What is your licence number? Go on from what the page shows now, and do not redo what they did.";
        assert_eq!((s.awaiting.is_none(), std::mem::take(&mut s.notes)), (true, vec![said.to_owned()]));
        assert_eq!(s.questions[0].answer.as_deref(), Some("(given privately, as Licence number)"));
    }
    agent.form_by_hand(&id, &["q2".into()]).unwrap();
    {
        let mut s = session.lock().unwrap();
        let waiting = s.awaiting.take().unwrap();
        assert!(waiting.by_hand() && waiting.stop.problem == "Your PIN?", "nobody looks on: {waiting:?}");
        assert!(s.notes.is_empty() && s.inbox.is_empty());
    }
    agent.form_by_hand(&id, &["q2".into()]).unwrap();
    assert!(session.lock().unwrap().awaiting.is_none(), "it is closed");
}

/// A detail that was given for a site is typed there and nowhere else, in the words that a key of the Key Vault is refused in.
#[test]
fn what_is_typed_by_its_key_is_bound_to_the_site_it_was_given_for() {
    let reply = r#"{"status":"working","message":"Filling.","actions":[{"kind":"click","x":10,"y":10,"label":"Licence number"},{"kind":"type","text":"","vault":"detail_1"}]}"#;
    let (model, calls) = crate::testing::Recording::new(reply);
    let agent = Agent::new(Config { max_stale: 100, unchecked_actions: 30, ..Config::default() }, model).with_decider(Sure::of(&[]));
    let id = agent.start(Task::new("renew the permit"), Profile::default());
    agent.session(&id).unwrap().lock().unwrap().questions = vec![asks("q1", "What is your licence number?", "Licence number")];
    assert_eq!(agent.key_for(&id, PAGE, "q1", "Licence number").unwrap(), "detail_1");
    let at = |url: &str| Observation { url: url.into(), ..crate::testing::look(false, &[]) };
    let typed = |step: &Step| step.actions.iter().any(|action| matches!(&action.kind, Kind::Type { vault: Some(key), .. } if key == "detail_1"));
    let step = agent.step(&id, at("https://elsewhere.example/form")).unwrap();
    assert!(!typed(&step) && step.dropped.iter().any(|line| line.contains("(type): the key \"Licence number\" may be used only on permits.example")), "{:?}", step.dropped);
    let step = agent.step(&id, at(PAGE)).unwrap();
    assert!(typed(&step), "{:?} {:?}", step.actions, step.dropped);
    let calls = calls.lock().unwrap();
    let told = |at: usize| calls[at].last().unwrap().text.clone();
    assert!(told(0).contains("The person answered your question \"What is your licence number?\" privately, as their detail \"Licence number\": type it with \"vault\": \"detail_1\""), "{}", told(0));
    assert!(told(1).contains("The harness did not type \"Licence number\": it may be used only on permits.example, and this page is elsewhere.example."), "{}", told(1));
    assert_eq!(agent.key_for(&id, PAGE, "", "PIN").unwrap(), "detail_2", "each has a key of its own");
}
