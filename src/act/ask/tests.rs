use super::*;
use crate::page::{PageMap, PageNode};
use crate::profile::Profile;
use crate::run::Config;
use crate::task::Task;
use crate::testing::{Replying, Sure, look};

const REPLY: &str = r#"{"status":"working","message":"Looking.","observation":"The page lists an author with the same surname as the person in my notes, so she is confirmed as a co-author.","memo":"The person in my notes is the first one.","actions":[{"kind":"wait","ms":100}]}"#;

/// What the model is sent at its second look, when the decision model reads what it said at the first as these probabilities.
fn second_look(supported: f64, conflated: f64) -> String {
    let (model, seen) = Replying::new(REPLY);
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, model).with_decider(Sure::of(&[(ASK_SUPPORTED, supported), (ASK_CONFLATED, conflated)]));
    let mut task = Task::new("find the author");
    task.mode = crate::task::Mode::Dom;
    let id = agent.start(task, Profile::default());
    let page = || {
        let mut obs = look(false, &[]);
        obs.url = "https://example.test/".to_string();
        obs.page = Some(PageMap { nodes: vec![PageNode { id: 1, role: "heading".into(), name: "A Person".into(), ..Default::default() }] });
        obs
    };
    agent.step(&id, page()).unwrap();
    agent.step(&id, page()).unwrap();
    let seen = seen.lock().unwrap();
    seen[1].clone()
}

#[test]
fn a_report_the_decision_model_says_takes_two_things_for_one_is_told_to_the_model_at_its_next_look() {
    let text = second_look(0.9, 0.9);
    assert!(text.contains("treating two different things as one") && text.contains("co-author"), "{text}");
}

/// A decision model that answers none of what it is asked.
struct Mute;

impl Decider for Mute {
    fn decide(&self, _: Decision) -> Result<Verdicts, Error> {
        Ok(Verdicts::default())
    }

    fn name(&self) -> &str {
        "mute"
    }
}

/// A report that was asked about and not answered is no report the page bears out: the audit could not be made. One that was not asked
/// about, since the model reported nothing, leaves only the cause to read.
#[test]
fn an_audit_without_an_answer_about_the_report_could_not_be_made() {
    assert!(ask_audit(&Mute, "", "", "", "The page lists an author.", None).is_err());
    let audited = ask_audit(&Mute, "", "", "", "", None).unwrap();
    assert_eq!((audited.supported, audited.conflated, audited.cause), (None, 0.0, None));
}

/// Of a page the audit has read, only the lines that have something of what is said now are given.
#[test]
fn of_a_page_read_before_the_lines_that_matter_are_given() {
    let map = "VIEW y=0..910 of 41535\nlink[3] href=https://list.example/828/tower \"Main page\" @84,14 140x38\ncell[90] \"828 m\"\ncell[91] \"Harbour Tower\"\ncell[92] \"Garden Tower\"\ntext[93] \"All of the towers\"";
    let lines = audit_lines(map, "The list gives Harbour Tower 828 m.");
    let given: Vec<&str> = lines.lines().skip(1).collect();
    assert_eq!(given, ["cell[90] \"828 m\"", "cell[91] \"Harbour Tower\""], "{lines}");
    // However much of the page fits, it is no more than its measure.
    let long = "cell[1] \"Harbour Tower, 828 m\"\n".repeat(2_000);
    assert!(audit_lines(&long, "Harbour Tower 828").len() < AUDIT_LINES_BYTES + 400);
    assert!(audit_lines(map, "").contains("read whole"));
}

/// Answers the audit once it is let go, and says of what was said that the page does not bear it out.
struct Late(std::sync::Mutex<std::sync::mpsc::Receiver<()>>);

impl Decider for Late {
    fn decide(&self, decision: Decision) -> Result<Verdicts, Error> {
        if decision.rule != "audit" {
            return Err(Error::new(crate::ports::ErrorKind::Other, "not asked here"));
        }
        let _ = self.0.lock().unwrap().recv_timeout(std::time::Duration::from_secs(5));
        let answers = decision.questions.keys().map(|key| (key.clone(), crate::ports::Answer { probability: Some(if key == ASK_SUPPORTED { 0.01 } else { 0.0 }), ..Default::default() })).collect();
        Ok(Verdicts { answers, ..Default::default() })
    }

    fn name(&self) -> &str {
        "late"
    }
}

/// A look does not wait for the check of the look before; the end of the run does, and does not go out on what it finds wrong.
#[test]
fn a_check_that_is_late_holds_up_no_look_and_lets_no_end_go_out_on_a_doubt() {
    struct Then(std::sync::Mutex<Vec<&'static str>>);
    impl crate::ports::Model for Then {
        fn complete(&self, _: crate::ports::ModelRequest) -> Result<crate::ports::ModelResponse, Error> {
            Ok(crate::ports::ModelResponse { content: self.0.lock().unwrap().remove(0).into(), ..Default::default() })
        }
        fn name(&self) -> &str {
            "then"
        }
    }
    const DONE: &str = r#"{"status":"done","message":"Found.","observation":"","answer":"She is the author.","source":[],"actions":[]}"#;
    let (let_go, held) = std::sync::mpsc::channel();
    let agent = Agent::new(Config { max_stale: 100, ..Config::default() }, Box::new(Then(std::sync::Mutex::new(vec![REPLY, DONE, DONE])))).with_decider(Box::new(Late(std::sync::Mutex::new(held))));
    let mut task = Task::new("find the author");
    task.mode = crate::task::Mode::Dom;
    let id = agent.start(task, Profile::default());
    let page = || {
        let mut obs = look(false, &[]);
        obs.page = Some(PageMap { nodes: vec![PageNode { id: 1, role: "heading".into(), name: "A Person".into(), ..Default::default() }] });
        obs
    };
    agent.step(&id, page()).unwrap();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(400));
        let_go.send(()).unwrap();
    });
    let held = agent.step(&id, page()).unwrap();
    assert_eq!((held.status, held.message.as_str()), (crate::run::Status::Working, "Checking what was read once more."));
    let session = agent.session(&id).unwrap();
    assert!(session.lock().unwrap().notes.iter().any(|note| note.contains("could not find what you wrote there")));
}

#[test]
fn a_report_the_page_does_not_bear_out_is_told_and_one_it_does_is_not() {
    assert!(second_look(0.05, 0.0).contains("could not find what you wrote there"));
    assert!(!second_look(0.9, 0.05).contains("A check of your last observation"));
}
