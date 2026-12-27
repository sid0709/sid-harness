//! A site made up for the tests: pages with a form, a browser that fills them in from its own store of private words, and a person who does
//! something when the run tells them something.

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::action::{Action, Kind};
use crate::conduct::{Journey, RunBrowser, execution};
use crate::forms::{After, FieldKind, Filling, FormButton, FormField, FormFill, PageForm};
use crate::mission::{FormReply, FormState, RunCommand, SecureForm, Told};
use crate::observe::{ActionResult, Observation};
use crate::page::{PageMap, PageNode};
use crate::ports::{Browser, Decision, Error, ToolPort};
use crate::profile::Profile;
use crate::resource::ResourceKind;
use crate::run::{Agent, Config};
use crate::secrets::Secrets;
use crate::task::{Autonomy, Mode, Task};
use crate::testing::{self, Reads, Sequenced};
use crate::tools::Tool;

pub const HOME: &str = "https://permits.example/renew";

/// What a page shows.
#[derive(Clone, Default)]
pub struct Shows {
    pub url: String,
    pub says: String,
    pub forms: Vec<PageForm>,
}

impl Shows {
    pub fn new(url: &str, says: &str, forms: &[PageForm]) -> Self {
        Self { url: url.into(), says: says.into(), forms: forms.to_vec() }
    }
}

/// What the page does once its form was sent.
pub enum Then {
    Gone(Shows),
    /// The same form again, with nothing in it.
    Again,
    Next(Shows),
    Lost(Shows),
}

#[derive(Default)]
pub struct State {
    pub now: Shows,
    pub then: VecDeque<Then>,
    /// How far filling comes, when it does not come through.
    pub fills: VecDeque<Filling>,
    pub secrets: Secrets,
    /// What was typed into which field, by its name, and whether the button was pressed with it.
    pub filled: Vec<(Vec<(String, String)>, bool)>,
    pub told: Vec<Told>,
    pub acted: Vec<Action>,
    pub looks: usize,
    pub asked_forms: usize,
}

type Person = Box<dyn FnMut(&Told, &mut State) -> Option<RunCommand> + Send>;

#[derive(Clone)]
pub struct Site {
    pub state: Arc<Mutex<State>>,
    person: Arc<Mutex<Person>>,
    say: Arc<Mutex<Option<mpsc::Sender<RunCommand>>>>,
}

impl Browser for Site {
    fn observe(&mut self, _: bool) -> Result<Observation, Error> {
        let mut state = self.state.lock().unwrap();
        state.looks += 1;
        let mut nodes = vec![node(1, "text", &state.now.says, "")];
        for form in &state.now.forms {
            nodes.extend(form.fields.iter().map(|field| node(field.id as u32, "textbox", &field.name, &"x".repeat(field.holds))));
            nodes.extend(form.button.iter().map(|button| node(button.id as u32, "button", &button.name, "")));
        }
        // Each page has a picture of its own, by which a run sees that it moved on.
        let mut look = testing::look(!state.now.forms.is_empty(), &[]);
        (look.url, look.title, look.page) = (state.now.url.clone(), "A page".into(), Some(PageMap { nodes }));
        state.secrets.scrub(&mut look);
        Ok(look)
    }

    fn act(&mut self, actions: &[Action]) -> Result<Vec<ActionResult>, Error> {
        let mut state = self.state.lock().unwrap();
        state.acted.extend(actions.iter().cloned());
        for action in actions {
            let at = action.target.as_ref().map_or(0, |target| u64::from(target.id));
            if let Kind::Click { .. } = action.kind
                && state.now.forms.iter().any(|form| form.button.as_ref().is_some_and(|button| button.id == at))
                && let Some(Then::Gone(shows)) = state.then.pop_front()
            {
                state.now = shows;
            }
        }
        Ok(actions.iter().map(|action| ActionResult { id: action.id.clone(), ok: true, proved: true, ..Default::default() }).collect())
    }
}

fn node(id: u32, role: &str, name: &str, value: &str) -> PageNode {
    let (y, kind) = (10.0 * f64::from(id % 100), if role == "textbox" { "text" } else { "" });
    PageNode { id, role: role.into(), name: name.into(), value: value.into(), kind: kind.into(), x: 5.0, y, w: 55.0, h: 8.0, ..Default::default() }
}

impl RunBrowser for Site {
    fn tell(&self, told: Told) {
        let said = {
            let mut state = self.state.lock().unwrap();
            state.told.push(told.clone());
            (self.person.lock().unwrap())(&told, &mut state)
        };
        if let (Some(command), Some(say)) = (said, self.say.lock().unwrap().as_ref()) {
            say.send(command).unwrap();
        }
    }
    fn check(&self) -> Result<(), String> {
        Ok(())
    }
    fn wait(&self, _: Duration) -> Result<(), String> {
        thread::sleep(Duration::from_millis(1));
        Ok(())
    }
    fn open(&mut self, url: &str) -> Result<(), Error> {
        self.state.lock().unwrap().now.url = url.into();
        Ok(())
    }
    fn shows(&self, url: &str) -> bool {
        self.state.lock().unwrap().now.url == url
    }
    fn hide_cursor(&self) {}
    fn release_pickers(&mut self) {}
    fn keep_secret(&self, key: &str, value: &str) {
        self.state.lock().unwrap().secrets.set(BTreeMap::from([(key.to_owned(), value.to_owned())]));
    }
    fn forget_secret(&self, key: &str) {
        self.state.lock().unwrap().secrets.forget(key);
    }
    fn forms(&mut self) -> Result<Vec<PageForm>, String> {
        let mut state = self.state.lock().unwrap();
        state.asked_forms += 1;
        Ok(state.now.forms.clone())
    }
    fn fill_form(&mut self, fill: &FormFill) -> Result<Filling, String> {
        let mut state = self.state.lock().unwrap();
        let outcome = state.fills.pop_front().unwrap_or(if fill.press { Filling::Pressed } else { Filling::Filled });
        if outcome == Filling::Changed {
            return Ok(outcome);
        }
        let words: Vec<(u64, String)> = fill.values.iter().map(|(field, key)| (*field, state.secrets.get(key).expect("words the browser holds"))).collect();
        let mut typed = Vec::new();
        for field in state.now.forms.iter_mut().flat_map(|form| &mut form.fields) {
            if let Some((_, words)) = words.iter().find(|(id, _)| *id == field.id) {
                field.holds = if matches!(outcome, Filling::NotTaken { .. }) { 0 } else { words.chars().count() };
                typed.push((field.name.clone(), words.clone()));
            }
        }
        state.filled.push((typed, fill.press));
        Ok(outcome)
    }
    fn after_form(&mut self, sent: &PageForm, _: Duration) -> Result<After, String> {
        let mut state = self.state.lock().unwrap();
        match state.then.pop_front().expect("what comes after the form") {
            Then::Gone(shows) => {
                state.now = shows;
                Ok(After::Gone)
            }
            Then::Again => {
                state.now.forms.iter_mut().flat_map(|form| &mut form.fields).for_each(|field| field.holds = 0);
                let form = state.now.forms.iter().find(|form| form.id == sent.id).cloned().expect("the form");
                Ok(After::Again { form })
            }
            Then::Next(shows) => {
                state.now = shows;
                Ok(After::Next { form: state.now.forms[0].clone() })
            }
            Then::Lost(shows) => {
                state.now = shows;
                Err("the page went away".into())
            }
        }
    }
    fn focus_survey(&mut self, _: Vec<f64>) {}
}

/// The connected tools of a run. All but the post are read without a question.
struct Connected;
impl ToolPort for Connected {
    fn approved_read(&self, tool: &Tool) -> bool {
        tool.title != "Post"
    }
    fn call(&self, tool: &Tool, _: Value) -> Result<String, String> {
        Ok(format!("{} answered", tool.title))
    }
}

/// A run on the site, before it is played.
pub struct Run {
    pub autonomy: Autonomy,
    /// How long the person is waited for with a form; none in a run that shows none.
    pub form_wait: Option<Duration>,
    pub state: State,
    pub replies: Vec<&'static str>,
    pub decides: Vec<(&'static str, &'static [&'static str])>,
    /// What its connected tools are called.
    pub tools: Vec<&'static str>,
}

/// What a run came to.
pub struct Played {
    pub result: Result<String, String>,
    pub state: State,
    /// What the driving model was sent, and what the decision model was asked.
    pub calls: Vec<String>,
    pub asked: Vec<Decision>,
}

impl Run {
    pub fn on(now: Shows, then: Vec<Then>, replies: &[&'static str]) -> Self {
        let state = State { now, then: then.into(), ..State::default() };
        Self { autonomy: Autonomy::Ask, form_wait: Some(Duration::from_secs(60)), state, replies: replies.to_vec(), decides: Vec::new(), tools: Vec::new() }
    }

    pub fn deciding(mut self, decides: &[(&'static str, &'static [&'static str])]) -> Self {
        self.decides = decides.to_vec();
        self
    }

    /// Plays it to its end, with `person` there: what they do when they are told something.
    pub fn play(self, person: impl FnMut(&Told, &mut State) -> Option<RunCommand> + Send + 'static) -> Played {
        let (model, calls) = Sequenced::new(&self.replies);
        let met: &[&str] = &["0.97"];
        let plain: (&str, &[&str]) = ("reply", &["other"]);
        let decides: Vec<_> = ["r1", "s0", "supported", "matches"].into_iter().map(|key| (key, met)).chain([plain]).chain(self.decides).collect();
        let (decider, asked) = Reads::of(&decides);
        let agent = Agent::new(Config { answer_waits: true, stop_passes: 0, ..Config::default() }, model).with_decider(decider);
        let mut task = Task::new("Renew the permit").with_autonomy(self.autonomy);
        // The page in words and as a picture, as the app runs.
        task.mode = Mode::Hybrid;
        task.tools = self.tools.iter().map(|title| Tool { id: title.to_lowercase(), title: (*title).into(), description: String::new(), kind: ResourceKind::App, reaches: Vec::new() }).collect();
        let id = agent.start(task, Profile::default());
        let (say, commands) = mpsc::channel();
        let site = Site { state: Arc::new(Mutex::new(self.state)), person: Arc::new(Mutex::new(Box::new(person))), say: Arc::new(Mutex::new(Some(say))) };
        let (mut browser, form_wait) = (site.clone(), self.form_wait);
        let running = thread::spawn(move || {
            let mut journey = Journey::default();
            journey.form_wait = form_wait;
            execution::run(&agent, &id, &mut browser, &commands, &Connected, &mut journey)
        });
        let start = Instant::now();
        while !running.is_finished() {
            assert!(start.elapsed() < Duration::from_secs(20), "the run does not end: {:#?}", site.state.lock().unwrap().told);
            thread::sleep(Duration::from_millis(2));
        }
        let result = running.join().unwrap();
        *site.say.lock().unwrap() = None;
        let state = std::mem::take(&mut *site.state.lock().unwrap());
        Played { result, state, calls: calls.lock().unwrap().clone(), asked: asked.lock().unwrap().clone() }
    }
}

impl Played {
    /// The forms as they were told, one after another.
    pub fn forms(&self) -> Vec<Option<SecureForm>> {
        self.state.told.iter().filter_map(|told| if let Told::Form(form) = told { Some(form.clone()) } else { None }).collect()
    }

    /// The same, by number and state.
    pub fn states(&self) -> Vec<Option<(u32, FormState)>> {
        self.forms().into_iter().map(|form| form.map(|form| (form.id.number, form.state))).collect()
    }

    pub fn paused(&self) -> (usize, usize) {
        let count = |fits: fn(&Told) -> bool| self.state.told.iter().filter(|told| fits(told)).count();
        (count(|told| matches!(told, Told::Paused(_))), count(|told| matches!(told, Told::Resumed)))
    }

    /// Whether the driving model was sent nothing between the look it stopped at and the page at `url`.
    pub fn saw_nothing_before(&self, url: &str) -> bool {
        self.calls.len() > 1 && self.calls[1..].iter().all(|call| call.contains(&format!("({url})")))
    }

    /// Whether what the run planned in its step `number` went out.
    pub fn did(&self, number: u32) -> bool {
        self.state.acted.iter().any(|action| action.id.starts_with(&format!("s{number}a")))
    }

    /// Whether a model was given these words, in whatever it was sent.
    pub fn was_told(&self, words: &str) -> bool {
        self.calls.iter().any(|call| call.contains(words)) || self.asked.iter().any(|asked| format!("{asked:?}").contains(words))
    }
}

pub fn field(id: u64, kind: FieldKind, name: &str) -> FormField {
    FormField { id, kind, name: name.into(), required: true, masked: matches!(kind, FieldKind::Password | FieldKind::NewPassword), boxes: 1, ..FormField::default() }
}

pub fn form(id: u64, url: &str, fields: &[FormField], button: &str) -> PageForm {
    PageForm { id, url: url.into(), fields: fields.to_vec(), button: Some(FormButton { id: 90 + id, name: button.into() }), ..PageForm::default() }
}

/// The person fills in the fields of `form` by their names, as it stands.
pub fn fills(form: &SecureForm, words: &[(&str, &str)]) -> Option<RunCommand> {
    let values = form.fields.iter().filter_map(|field| words.iter().find(|(name, _)| *name == field.name).map(|(_, words)| (field.id.clone(), (*words).into()))).collect();
    Some(RunCommand::Form { id: form.id, reply: FormReply::Fill { values } })
}

pub fn replies(form: &SecureForm, reply: FormReply) -> Option<RunCommand> {
    Some(RunCommand::Form { id: form.id, reply })
}

/// The form `told` shows, when it can be filled in.
pub fn open(told: &Told) -> Option<&SecureForm> {
    match told {
        Told::Form(Some(form)) if form.state.takes_words() => Some(form),
        _ => None,
    }
}
