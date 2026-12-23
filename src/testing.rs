//! Fakes for the tests: a model that answers with one fixed reply and keeps what it was told, a
//! decider that is sure of some answers, and looks at a plain page.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use crate::change;
use crate::observe::{ActionResult, Observation, Viewport};
use crate::ports::{Answer, Decider, Decision, Error, Model, ModelRequest, ModelResponse, Verdicts};

/// Answers every call with the same reply, and keeps the text of the last message of each call.
pub(crate) struct Replying {
    reply: String,
    pub seen: Arc<Mutex<Vec<String>>>,
}

impl Replying {
    /// The model, and the texts it will be sent, to read after the run.
    pub fn new(reply: &str) -> (Box<Replying>, Arc<Mutex<Vec<String>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        (Box::new(Replying { reply: reply.to_string(), seen: seen.clone() }), seen)
    }
}

impl Model for Replying {
    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        self.seen.lock().unwrap().push(request.messages.last().map(|m| m.text.clone()).unwrap_or_default());
        Ok(ModelResponse { content: self.reply.clone(), ..Default::default() })
    }

    fn name(&self) -> &str {
        "replying"
    }
}

/// Answers every call with the same reply, and keeps every message of every call, to read what
/// the history held at each step.
pub(crate) struct Recording {
    reply: String,
    pub calls: Arc<Mutex<Vec<Vec<crate::ports::Message>>>>,
}

impl Recording {
    pub fn new(reply: &str) -> (Box<Recording>, Arc<Mutex<Vec<Vec<crate::ports::Message>>>>) {
        let calls = Arc::new(Mutex::new(Vec::new()));
        (Box::new(Recording { reply: reply.to_string(), calls: calls.clone() }), calls)
    }
}

impl Model for Recording {
    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        self.calls.lock().unwrap().push(request.messages);
        Ok(ModelResponse { content: self.reply.clone(), ..Default::default() })
    }

    fn name(&self) -> &str {
        "recording"
    }
}

/// Answers each call with the next reply of a list, the last one again once they run out, and
/// keeps the text of the last message of each call.
pub(crate) struct Sequenced {
    replies: Vec<String>,
    calls: Arc<Mutex<usize>>,
    pub seen: Arc<Mutex<Vec<String>>>,
}

impl Sequenced {
    pub fn new(replies: &[&str]) -> (Box<Sequenced>, Arc<Mutex<Vec<String>>>) {
        let [first, _] = Sequenced::two(replies);
        first
    }

    /// Two models that answer in turn from the one list, whichever is asked, each with the texts it is sent.
    pub fn two(replies: &[&str]) -> [(Box<Sequenced>, Arc<Mutex<Vec<String>>>); 2] {
        let calls = Arc::new(Mutex::new(0));
        [(), ()].map(|()| {
            let seen = Arc::new(Mutex::new(Vec::new()));
            (Box::new(Sequenced { replies: replies.iter().map(|r| r.to_string()).collect(), calls: calls.clone(), seen: seen.clone() }), seen)
        })
    }
}

impl Model for Sequenced {
    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
        self.seen.lock().unwrap().push(request.messages.last().map(|m| m.text.clone()).unwrap_or_default());
        let mut calls = self.calls.lock().unwrap();
        let reply = self.replies[(*calls).min(self.replies.len() - 1)].clone();
        *calls += 1;
        Ok(ModelResponse { content: reply, ..Default::default() })
    }

    fn name(&self) -> &str {
        "sequenced"
    }
}

/// Answers each yes/no question with the probability set for its key, and no to the rest.
pub(crate) struct Sure(BTreeMap<String, f64>);

impl Sure {
    pub fn of(answers: &[(&str, f64)]) -> Box<Sure> {
        Box::new(Sure(answers.iter().map(|(key, p)| (key.to_string(), *p)).collect()))
    }
}

/// A decision model that must never be asked.
pub(crate) struct Never;

impl Decider for Never {
    fn decide(&self, _decision: Decision) -> Result<Verdicts, Error> {
        panic!("the decision model was asked")
    }

    fn name(&self) -> &str {
        "never"
    }
}

/// A decision model that reads every reply as one option: it answers every choice question with that option, sure of it, and
/// every yes/no question no.
pub(crate) struct Chooses(String);

impl Chooses {
    pub fn of(option: &str) -> Box<Chooses> {
        Box::new(Chooses(option.to_string()))
    }
}

impl Decider for Chooses {
    fn decide(&self, decision: Decision) -> Result<Verdicts, Error> {
        use crate::ports::QuestionKind;
        let answers = decision
            .questions
            .iter()
            .map(|(key, question)| {
                let answer = match question.kind {
                    QuestionKind::Choice => Answer { choice: Some(self.0.clone()), probabilities: BTreeMap::from([(self.0.clone(), 0.97)]), ..Default::default() },
                    QuestionKind::YesNo => Answer { probability: Some(0.0), ..Default::default() },
                };
                (key.clone(), answer)
            })
            .collect();
        Ok(Verdicts { answers, ..Default::default() })
    }

    fn name(&self) -> &str {
        "chooses"
    }
}

/// Answers each question by its key, with the next of the answers given for that key each time it is asked, and the last of them from then
/// on: a choice with an option, named by its key or by words its text holds, and a yes/no question with a probability. A key it was given
/// nothing for is answered with the option of nothing, or no. Keeps every decision it was asked for.
pub(crate) struct Reads {
    answers: BTreeMap<String, Vec<String>>,
    times: Mutex<BTreeMap<String, usize>>,
    pub asked: Arc<Mutex<Vec<Decision>>>,
}

impl Reads {
    pub fn of(answers: &[(&str, &[&str])]) -> (Box<Reads>, Arc<Mutex<Vec<Decision>>>) {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let answers = answers.iter().map(|(key, given)| (key.to_string(), given.iter().map(|answer| answer.to_string()).collect())).collect();
        (Box::new(Reads { answers, times: Mutex::default(), asked: asked.clone() }), asked)
    }
}

impl Decider for Reads {
    fn decide(&self, decision: Decision) -> Result<Verdicts, Error> {
        use crate::ports::QuestionKind;
        self.asked.lock().unwrap().push(decision.clone());
        let mut times = self.times.lock().unwrap();
        let mut answers = BTreeMap::new();
        for (key, question) in &decision.questions {
            let given = self.answers.get(key).filter(|given| !given.is_empty());
            let time = times.entry(key.clone()).or_default();
            let nothing = if question.options.contains_key("nothing") { "nothing" } else { "none" };
            let said = given.map(|given| given[(*time).min(given.len() - 1)].as_str()).unwrap_or(nothing);
            *time += 1;
            if said == "fails" {
                return Err(Error::new(crate::ports::ErrorKind::Server, "the decision model is down"));
            }
            let answer = match question.kind {
                QuestionKind::YesNo => Answer { probability: Some(said.parse().unwrap_or(0.0)), ..Default::default() },
                QuestionKind::Choice => {
                    let named = question.options.keys().find(|option| *option == said);
                    let worded = || question.options.iter().find(|(_, text)| text.contains(said)).map(|(option, _)| option);
                    let option = named.or_else(worded).cloned().unwrap_or_else(|| panic!("no option of {key:?} is {said:?}: {:?}", question.options));
                    Answer { choice: Some(option.clone()), probabilities: BTreeMap::from([(option, 0.9)]), ..Default::default() }
                }
            };
            answers.insert(key.clone(), answer);
        }
        Ok(Verdicts { answers, ..Default::default() })
    }

    fn name(&self) -> &str {
        "reads"
    }
}

/// Answers as `Sure` does, and keeps the wording of every question it was asked, and what
/// state each decision showed it (how many pictures, and its texts joined).
pub(crate) struct Asked {
    sure: Sure,
    pub questions: Arc<Mutex<Vec<String>>>,
    pub states: Arc<Mutex<Vec<(usize, String)>>>,
}

impl Asked {
    pub fn of(answers: &[(&str, f64)]) -> (Box<Asked>, Arc<Mutex<Vec<String>>>) {
        let (asked, questions, _) = Self::recording(answers);
        (asked, questions)
    }

    /// The decider, the questions it is asked, and the states it is shown.
    pub fn recording(answers: &[(&str, f64)]) -> (Box<Asked>, Arc<Mutex<Vec<String>>>, Arc<Mutex<Vec<(usize, String)>>>) {
        let questions = Arc::new(Mutex::new(Vec::new()));
        let states = Arc::new(Mutex::new(Vec::new()));
        (Box::new(Asked { sure: *Sure::of(answers), questions: questions.clone(), states: states.clone() }), questions, states)
    }
}

impl Decider for Asked {
    fn decide(&self, decision: Decision) -> Result<Verdicts, Error> {
        use crate::ports::Part;
        self.questions.lock().unwrap().extend(decision.questions.values().map(|q| q.instructions.clone()));
        let images = decision.state.iter().filter(|part| matches!(part, Part::Image(_))).count();
        let texts = decision.state.iter().filter_map(|part| if let Part::Text(text) = part { Some(text.as_str()) } else { None }).collect::<Vec<_>>().join("\n");
        self.states.lock().unwrap().push((images, texts));
        self.sure.decide(decision)
    }

    fn name(&self) -> &str {
        "asked"
    }
}

impl Decider for Sure {
    fn decide(&self, decision: Decision) -> Result<Verdicts, Error> {
        let answers = decision
            .questions
            .keys()
            .map(|key| (key.clone(), Answer { probability: Some(self.0.get(key).copied().unwrap_or(0.0)), ..Default::default() }))
            .collect();
        Ok(Verdicts { answers, ..Default::default() })
    }

    fn name(&self) -> &str {
        "sure"
    }
}

/// A look at an 80x60 page, plain or with a dark mark, with these actions reported done.
pub(crate) fn look(mark: bool, done: &[&str]) -> Observation {
    Observation {
        screenshot: change::test_screenshot(80, 60, mark),
        viewport: Viewport { width: 80, height: 60, page_width: 80.0, page_height: 60.0, ..Default::default() },
        results: done.iter().map(|id| ActionResult { id: id.to_string(), ok: true, ..Default::default() }).collect(),
        ..Default::default()
    }
}

/// A folder of a test's own, taken away with it.
pub(crate) struct Folder(std::path::PathBuf);

impl Folder {
    pub(crate) fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("sid-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a folder for the test");
        Self(folder)
    }

    pub(crate) fn path(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
