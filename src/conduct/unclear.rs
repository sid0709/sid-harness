//! What a run asks the person before it has done anything, when their request can be read in two ways, and the answers to pick from when it
//! stops for a choice only they can make (`start::clarify`; docs/agent-asks.md §5 in the app).
//!
//! No run waits for either. Whether the request is unclear is judged on a thread of its own, beside the reading of it, and is looked at
//! twice: before the page is opened, and before the first action that does something. Then the run ends with the questions, as one that
//! needs the person does, and their answer begins the next. After that first action nobody is asked: the run has begun with one of the
//! readings. The answers for a stop are written while the run waits, and come to the person if it still does.

use std::{
    cell::Cell,
    sync::{
        Arc, Mutex, PoisonError,
        mpsc::{self, Receiver, TryRecvError},
    },
    thread,
};

use crate::{
    action::Kind,
    chat::Chat,
    clarify::{self, Seen, Unclear},
    memories,
    mission::{Reached, RunCommand, Teller, Told},
    observe::without_fragment,
    run::{Status, Step},
    task::{Autonomy, StopReason, Task},
};

use super::{
    execution::stopped_on_fact,
    host::RunHost,
    inbox::Inbox,
    options::{Clients, RunOptions},
    steps::in_view,
};

/// The page a request is about, as far as the person's tab tells: the one in view as they ask, or, for an answer, the one that was in view
/// when they asked what it answers.
#[derive(Default)]
pub(super) struct About {
    pub(super) page: Option<(String, String)>,
    /// Its address when it is not the page in view any more, for a run that starts on it to go back to.
    pub(super) back: Option<String>,
}

/// The page the request is about; none for a scheduled run, which has no person at its tab.
pub(super) fn about(host: &dyn RunHost, options: &RunOptions, chat: &Chat, answering: bool) -> About {
    if options.unattended.is_some() {
        return About::default();
    }
    let shown = in_view(host);
    let was = answering.then(|| chat.asked_on()).flatten().filter(|(address, _)| address.starts_with("http"));
    let Some(was) = was else { return About { page: shown, back: None } };
    let there = shown.as_ref().is_some_and(|(address, _)| without_fragment(address) == without_fragment(&was.0));
    if there { About { page: shown, back: None } } else { About { back: Some(was.0.clone()), page: Some(was) } }
}

/// What a run may ask its person of what they meant, and what it asked. By itself it asks nothing, as a piece of a task worked on beside
/// others.
#[derive(Default)]
pub(super) struct Asking {
    /// What is unclear, while it is being judged or not looked at yet.
    judged: Option<Receiver<Unclear>>,
    /// The page the request was sent from.
    page: (String, String),
    /// The person said something to the run since: they are not asked what they meant.
    heard: Cell<bool>,
    /// What the run ended with.
    asked: Option<Unclear>,
    writer: Option<Writer>,
    /// Whether how far the run comes is told, and how far it came.
    tells: bool,
    reached: Option<Reached>,
}

/// Writes the answers for a stop.
struct Writer {
    clients: Arc<dyn Clients>,
    model: String,
    seen: Seen,
    teller: Teller,
}

/// The answers for a stop being written. When this goes, the run went on or ended, and they come to nobody.
pub(super) struct Writing(Option<Arc<Mutex<bool>>>);

impl Asking {
    /// What a run on `task` may ask. Nobody is there to answer a scheduled run, and a person who handed the decisions over is not asked.
    /// `request` is what they asked with the files they handed over, `conversation` the chat before it as its sheet is told it.
    pub(super) fn of(host: &dyn RunHost, options: &RunOptions, task: &Task, request: &str, conversation: &str, about: &About, answering: bool, teller: &Teller) -> Self {
        let asks = host.cards().unclear && options.unattended.is_none() && task.autonomy != Autonomy::Auto;
        let writer = asks.then(|| {
            let page = about.page.clone();
            let site = page.as_ref().map_or("", |(address, _)| address);
            Writer {
                clients: options.clients.clone(),
                model: options.reader().to_owned(),
                teller: teller.clone(),
                seen: Seen {
                    request: request.to_owned(),
                    conversation: conversation.to_owned(),
                    profile: options.profile.facts.clone(),
                    memories: memories::block(&options.profile.vault.memories, site).0,
                    // As the sheet is told them (`steps::read`).
                    tools: task.tools.iter().filter(|tool| tool.id != crate::tools::clock::TOOL_ID).cloned().collect(),
                    language: options.language.clone(),
                    page,
                },
            }
        });
        Self { page: about.page.clone().unwrap_or_default(), writer, tells: asks || (answering && options.unattended.is_none()), ..Self::default() }
    }

    /// Has the request judged, on a thread of its own. When it cannot be, nobody is asked.
    pub(super) fn judge(&mut self, options: &RunOptions) {
        let Some(writer) = &self.writer else { return };
        let (sent, judged) = mpsc::channel();
        let (model, decider, seen) = (writer.clients.client(&writer.model), options.decider(), writer.seen.clone());
        thread::spawn(move || match clarify::unclear(&*model, &*decider, &seen) {
            Ok(Some(unclear)) => {
                let _ = sent.send(unclear);
            }
            Ok(None) => {}
            Err(error) => eprintln!("Sid: whether the request is clear could not be told: {error}"),
        });
        self.judged = Some(judged);
    }

    /// The request is answered in words, which can ask by themselves, or drawn.
    pub(super) fn never_mind(&mut self) {
        self.judged = None;
    }

    /// The person told the run something. A yes or no to what the run asked leave for says nothing of what they meant.
    pub(super) fn heard(&self, command: &RunCommand) {
        if !matches!(command, RunCommand::Answer { allow: Some(_), .. }) {
            self.heard.set(true);
        }
    }

    /// Whether the run ends now with its questions, before a page is opened for it.
    pub(super) fn asks_first(&mut self, said: &Inbox<'_>) -> bool {
        self.asked = self.unclear(said);
        self.asked.is_some()
    }

    /// Whether it ends with them instead of carrying out `step`, the next it planned. Once a step does something it is too late.
    pub(super) fn asks_instead_of(&mut self, step: &Step, said: &Inbox<'_>) -> bool {
        if step.status != Status::Working || step.awaiting.is_some() || step.hand.is_some() {
            // It ends, or waits for the person for something else.
            self.judged = None;
            return false;
        }
        if step.actions.is_empty() && !step.waiting_for_tool {
            return false;
        }
        self.asked = self.unclear(said);
        if step.waiting_for_tool || step.actions.iter().any(|action| does(&action.kind)) {
            self.judged = None;
        }
        self.asked.is_some()
    }

    /// What is unclear, when that is known by now and the person said nothing since.
    fn unclear(&mut self, said: &Inbox<'_>) -> Option<Unclear> {
        let judged = self.judged.as_ref()?;
        if self.heard.get() {
            self.judged = None;
            return None;
        }
        if said.brings_something() {
            return None;
        }
        match judged.try_recv() {
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.judged = None;
                None
            }
            Ok(unclear) => {
                self.judged = None;
                Some(unclear)
            }
        }
    }

    /// Whether the run ended with its questions.
    pub(super) fn asks(&self) -> bool {
        self.asked.is_some()
    }

    /// What the run ended with, and the page the request was sent from.
    pub(super) fn take_asked(&mut self) -> Option<(Unclear, (String, String))> {
        self.asked.take().map(|unclear| (unclear, self.page.clone()))
    }

    /// Tells how far the run came, once: until it did something the person can still answer otherwise.
    pub(super) fn came_to(&mut self, reached: Reached, tell: impl Fn(Told)) {
        if self.tells && self.reached != Some(reached) && self.reached != Some(Reached::Acted) {
            self.reached = Some(reached);
            tell(Told::Reached(reached));
        }
    }

    /// `step` goes out.
    pub(super) fn goes_out(&mut self, step: &Step, tell: impl Fn(Told)) {
        if step.actions.iter().any(|action| does(&action.kind)) {
            self.came_to(Reached::Acted, tell);
        }
    }

    /// Has the answers written for the choice that `step` stops for, on `page`. The person is shown them if the run still waits then.
    pub(super) fn answers_for(&self, step: &Step, page: &(String, String)) -> Writing {
        let stop = step.stop.as_ref().filter(|stop| step.status == Status::NeedPerson && stop.reason == StopReason::Decision);
        let (Some(writer), Some(stop), None) = (&self.writer, stop, stopped_on_fact(step)) else {
            return Writing(None);
        };
        let waits = Arc::new(Mutex::new(true));
        let model = writer.clients.client(&writer.model);
        let mut seen = writer.seen.clone();
        if !page.0.is_empty() {
            seen.page = Some(page.clone());
        }
        let (teller, problem, action, still) = (writer.teller.clone(), stop.problem.clone(), stop.action.clone(), waits.clone());
        thread::spawn(move || {
            let unclear = clarify::choices(&*model, &seen, &problem, &action);
            // Held while it is told, so that the run does not go on in between.
            let still = still.lock().unwrap_or_else(PoisonError::into_inner);
            if *still {
                teller.tell(Told::Unclear { unclear, waits: true });
            }
        });
        Writing(Some(waits))
    }
}

impl Drop for Writing {
    fn drop(&mut self) {
        if let Some(waits) = &self.0 {
            *waits.lock().unwrap_or_else(PoisonError::into_inner) = false;
        }
    }
}

/// Whether an action does something, where the others go somewhere and look: a press, typed words, a file sent or taken, a request that
/// can change something.
fn does(kind: &Kind) -> bool {
    match kind {
        Kind::Navigate { .. }
        | Kind::Back
        | Kind::Forward
        | Kind::Reload { .. }
        | Kind::Stop
        | Kind::Scroll { .. }
        | Kind::Hover { .. }
        | Kind::Wait { .. }
        | Kind::Find { .. }
        | Kind::Read
        | Kind::ReadPages { .. }
        | Kind::ReadDocument { .. }
        | Kind::Search { .. }
        | Kind::Survey
        | Kind::Recall { .. }
        | Kind::Skill { .. }
        | Kind::SwitchTab { .. }
        | Kind::NewTab { .. } => false,
        Kind::Eval { write, allowed, .. } => *write || !allowed.is_empty(),
        _ => true,
    }
}

#[cfg(test)]
mod tests;
