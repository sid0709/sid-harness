//! The run's secure form (`engine/run/private_form.rs`), shown to the person while the run waits for something only they can type, or asked
//! them for a detail no model may read. What they type goes from the form into the page between two steps of the run, never in the middle
//! of one, and no model has a part in it. One form is up at a time. With no card for it (`Cards::secure_form`) nothing here happens at all,
//! and what they are asked for is asked as it always was.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

use super::{Inbox, RunBrowser};
use crate::action::{Action, Kind};
use crate::mission::{AskId, FormId, FormReply, FormState, RunCommand, SecureForm, Told};
use crate::observe::{ActionResult, without_fragment};
use crate::run::private_form::{FORMS_A_SITE, Made, Press, other_site, site};
use crate::run::{Agent, Question, Step, StopInfo};

use super::super::verification::HAND_LOOK_EVERY;

mod fill;
mod hand;
mod watch;
mod word;

pub(super) use hand::{Hand, Talk};
pub(super) use word::Word;

/// How often a page may have moved from under a form, one look after another, before it is taken to be gone: a page drawn anew has no form
/// for a moment.
const GONE_AFTER: u32 = 2;

/// The run's side of a wait: who runs, where, and what the person says.
pub(super) struct Desk<'a, 'c> {
    pub agent: &'a Agent,
    pub id: &'a str,
    pub browser: &'a mut dyn RunBrowser,
    pub commands: &'a Inbox<'c>,
    /// The run stopped for the person, and goes on once they gave what it stopped for.
    pub stopped: bool,
}

/// What came of waiting for the person for a moment.
enum Next {
    Said(RunCommand),
    /// Nothing: the page may be looked after.
    Quiet,
    /// Nothing, and the time is up.
    Late,
}

/// What became of the form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    /// It is up, or was never meant.
    Stays,
    /// What it asked for is given: the run goes on.
    Over,
    /// The page is the person's to fill in.
    ByHand,
    /// They do not give it.
    Skipped,
}

/// The forms of a run.
#[derive(Default)]
pub(super) struct Forms {
    on: bool,
    /// How long the person is waited for, since they last did something.
    patience: Duration,
    shown: Option<Shown>,
    /// The form as it was last told.
    told: Option<SecureForm>,
    /// How many forms there were, and how many values were typed.
    forms: u32,
    values: u32,
    /// How many forms each site was given, and the sites the person gives nothing to.
    given: HashMap<String, u32>,
    skipped: HashSet<String>,
    /// Questions that no form can be made for: their own card has them. And those that have to wait for the one that is up.
    passed: HashSet<String>,
    waiting: HashSet<String>,
    /// Where the run was when it last asked, and whether nothing else was left to do for it.
    here: String,
    waits: bool,
    /// Questions that had a form: one that was put off for a page the run handed over is asked again, and is no new one.
    asked: HashSet<String>,
}

/// A form that is up.
struct Shown {
    form: SecureForm,
    made: Made,
    /// What the run handed the page over for; none for its questions.
    stop: Option<StopInfo>,
    /// The page that asks, to which a detail typed by its key is bound.
    url: String,
    /// The keys of the user names typed for it: let go of once the form is gone from the page.
    names: Vec<String>,
    /// The keys the run has still to type.
    to_type: Vec<String>,
    /// How many looks in a row its page had no such form.
    missing: u32,
    /// How many steps of the same thing came before it.
    steps: u32,
    /// The last sign of the person.
    since: Instant,
}

impl Forms {
    /// Forms the person is waited for with as long as `wait` says; none at all without it.
    pub(super) fn new(wait: Option<Duration>) -> Self {
        Self { on: wait.is_some(), patience: wait.unwrap_or_default(), ..Self::default() }
    }

    /// Takes what the person did with the form, and gives back what is not about it.
    pub(super) fn hear(&mut self, desk: &mut Desk<'_, '_>, command: RunCommand) -> Result<Option<RunCommand>, String> {
        match command {
            RunCommand::Form { id, reply } => self.reply(desk, id, reply).map(|_| None),
            RunCommand::Privately { id } if self.on => self.privately(desk, &id).map(|()| None),
            command => Ok(Some(command)),
        }
    }

    /// Takes in a question the person would rather answer here than where a model reads it. It has its field before the run goes on.
    fn privately(&mut self, desk: &mut Desk<'_, '_>, question: &str) -> Result<(), String> {
        desk.agent.turn_private(desk.id, question);
        let (here, waits) = (self.here.clone(), self.waits);
        self.ask(desk, &here, waits)
    }

    /// Whether anything was typed into a page from a form.
    pub(super) fn has_typed(&self) -> bool {
        self.values > 0
    }

    /// Whether the run does without the answer to `question`, asked on the page at `here`: the person gives this site nothing, or was asked by
    /// it often enough. The run hears that it is not given, and the person is not asked.
    pub(super) fn refuses(&mut self, desk: &Desk<'_, '_>, question: &Question, here: &str) -> Result<bool, String> {
        if !self.on || !desk.agent.private_questions(desk.id).iter().any(|open| open.id == question.id) {
            return Ok(false);
        }
        let of = site(asked_on(question, here));
        let joins = self.shown.as_ref().is_some_and(|shown| shown.takes_questions() && site(&shown.url) == of);
        if joins || !self.is_closed_to(&of) {
            return Ok(false);
        }
        desk.agent.decline(desk.id, &question.id).map_err(|error| error.to_string())?;
        Ok(true)
    }

    /// Shows the form for the run's open private questions, or adds them to the one that is up. `waits` says that nothing else is left to do
    /// for the run: the page's button may then be pressed with it.
    pub(super) fn ask(&mut self, desk: &mut Desk<'_, '_>, here: &str, waits: bool) -> Result<(), String> {
        if !self.on {
            return Ok(());
        }
        here.clone_into(&mut self.here);
        self.waits = waits;
        let up = self.shown.as_ref().filter(|shown| shown.form.state.is_open());
        if up.is_none() {
            self.waiting.clear();
        }
        let has = |id: &String| up.is_some_and(|shown| shown.made.questions().contains(id));
        let open: Vec<Question> =
            desk.agent.private_questions(desk.id).into_iter().filter(|asked| !self.passed.contains(&asked.id) && !self.waiting.contains(&asked.id) && !has(&asked.id)).collect();
        let Some(first) = open.first() else { return Ok(()) };
        let url = asked_on(first, here).to_owned();
        let asked: Vec<Question> = open.into_iter().filter(|question| site(asked_on(question, here)) == site(&url)).collect();
        if let Some(shown) = self.shown.as_mut().filter(|shown| shown.form.state.is_open()) {
            self.waiting.extend(asked.iter().map(|question| question.id.clone()));
            if shown.takes_questions() && site(&shown.url) == site(&url) {
                let forms = if shown.made.page.is_some() { desk.forms()? } else { Vec::new() };
                if desk.agent.add_questions(desk.id, &mut shown.made, &asked, &forms) {
                    self.waiting.retain(|id| !shown.made.questions().contains(id));
                    self.show(desk);
                }
            }
            return Ok(());
        }
        let forms = if site(&url) == site(here) { desk.forms()? } else { Vec::new() };
        let Some(made) = desk.agent.form_for_questions(desk.id, &url, &asked, &forms) else {
            // Nothing private is asked for in the open: the questions have the cards they always had.
            self.passed.extend(asked.into_iter().map(|question| question.id));
            return Ok(());
        };
        let sends = waits && desk.press(&made) == Press::Goes;
        if made.questions().into_iter().fold(false, |new, question| self.asked.insert(question) || new) {
            self.count(&url);
        }
        self.put_up(desk, Shown::new(made, None, url, sends));
        Ok(())
    }

    /// Looks after the form once the run has made a step: a question answered elsewhere is not asked for any more, a page the run has left
    /// has no field for it, and one that has taken what was typed is done with it.
    pub(super) fn tidy(&mut self, desk: &mut Desk<'_, '_>, step: &Step, here: &str) -> Result<(), String> {
        let Some(shown) = self.shown.as_mut() else { return Ok(()) };
        match shown.form.state {
            FormState::ByHand | FormState::Changed if step.hand.is_none() && !desk.agent.page_is_theirs(desk.id) => self.close(desk),
            FormState::Open | FormState::NotTaken if shown.stop.is_some() && step.hand.is_none() => self.close(desk),
            FormState::Open | FormState::NotTaken if shown.stop.is_none() => {
                self.close_answered(desk);
                if self.shown.is_some() && self.is_gone(desk)? {
                    self.by_key(desk);
                }
            }
            FormState::Filled if shown.made.page.is_some() => {
                // The look before this one waited for the page: another address with no such form has taken it.
                let left = shown.is_left(here);
                if self.is_gone(desk)? || left && self.shown.as_ref().is_some_and(|shown| shown.missing > 0) {
                    self.done(desk);
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Hears what became of a step's actions: a detail typed by its key is used.
    pub(super) fn acted(&mut self, desk: &mut Desk<'_, '_>, actions: &[Action], results: &[ActionResult]) {
        let Some(shown) = self.shown.as_mut().filter(|shown| shown.form.state == FormState::Filled && !shown.to_type.is_empty()) else { return };
        let went = |action: &Action| results.iter().any(|result| result.id == action.id && result.ok);
        for action in actions.iter().filter(|action| went(action)) {
            if let Kind::Type { vault: Some(key), .. } = &action.kind {
                shown.to_type.retain(|own| own != key);
            }
        }
        if shown.to_type.is_empty() {
            self.done(desk);
        }
    }

    /// Whether this site gets no more forms.
    fn is_closed_to(&self, of: &str) -> bool {
        self.skipped.contains(of) || self.given.get(of).is_some_and(|given| *given >= FORMS_A_SITE)
    }

    fn count(&mut self, url: &str) {
        *self.given.entry(site(url)).or_default() += 1;
    }

    /// Shows a new form in the place of the one before it, whose user names it goes on with.
    fn put_up(&mut self, desk: &Desk<'_, '_>, mut shown: Shown) {
        self.forms += 1;
        shown.form.id = FormId { leg: 0, number: self.forms };
        if let Some(before) = self.shown.take() {
            shown.names.extend(before.names);
        }
        self.shown = Some(shown);
        self.show(desk);
    }

    /// Tells the form as it is now, when that is not what was told last.
    fn show(&mut self, desk: &Desk<'_, '_>) {
        if let Some(shown) = self.shown.as_mut() {
            shown.draw();
        }
        let form = self.shown.as_ref().map(|shown| shown.form.clone());
        if form != self.told {
            self.told.clone_from(&form);
            desk.browser.tell(Told::Form(form));
        }
    }

    fn turn(&mut self, desk: &Desk<'_, '_>, state: FormState) {
        if let Some(shown) = self.shown.as_mut() {
            shown.form.state = state;
        }
        self.show(desk);
    }

    /// The form goes. What was typed into the page stays hidden from every look until the run ends.
    fn close(&mut self, desk: &Desk<'_, '_>) {
        self.shown = None;
        self.show(desk);
    }

    /// What was typed was used, and the form is gone from the page: only the user name may be read there from now on, which sites show on
    /// every page and by which one account is told from another.
    fn done(&mut self, desk: &Desk<'_, '_>) {
        for name in self.shown.iter_mut().flat_map(|shown| std::mem::take(&mut shown.names)) {
            desk.browser.forget_secret(&name);
        }
        self.turn(desk, FormState::Done);
    }

    /// Takes out what was answered another way.
    fn close_answered(&mut self, desk: &Desk<'_, '_>) {
        let open: Vec<String> = desk.agent.private_questions(desk.id).into_iter().map(|question| question.id).collect();
        let Some(shown) = self.shown.as_mut().filter(|shown| shown.stop.is_none() && shown.form.state.takes_words()) else { return };
        shown.made.slots.retain(|slot| slot.question.as_ref().is_some_and(|question| open.contains(question)));
        if shown.made.slots.is_empty() { self.close(desk) } else { self.show(desk) }
    }
}

impl Shown {
    fn new(made: Made, stop: Option<StopInfo>, url: String, sends: bool) -> Self {
        let form = SecureForm { sends, ..SecureForm::default() };
        Self { form, made, stop, url, names: Vec::new(), to_type: Vec::new(), missing: 0, steps: 0, since: Instant::now() }
    }

    /// Whether the page at `here` is not the one its form was on.
    fn is_left(&self, here: &str) -> bool {
        let page = self.made.page.as_ref().map(|page| if page.page.is_empty() { &page.url } else { &page.page });
        page.is_some_and(|page| without_fragment(page) != without_fragment(here))
    }

    /// Whether another question can still join it.
    fn takes_questions(&self) -> bool {
        self.stop.is_none() && self.form.state.takes_words()
    }

    /// Writes what the person sees of `made`. The addresses are the browser's, without what follows the path, which may be nobody's to keep.
    fn draw(&mut self) {
        let form = &mut self.form;
        form.asks = self.made.questions().into_iter().map(|id| AskId { leg: 0, id }).collect();
        form.fields = self.made.slots.iter().map(|slot| slot.field.clone()).collect();
        match &self.made.page {
            Some(page) => {
                form.goes_to = path(&page.url);
                form.inside = path(&other_site(&page.page, &page.url));
                form.sends_to = path(&other_site(&page.sends_to, &page.url));
                form.button = page.button.as_ref().map(|button| button.name.clone()).unwrap_or_default();
            }
            None => {
                form.goes_to = path(&self.url);
                (form.inside, form.sends_to, form.button) = Default::default();
                form.sends = false;
            }
        }
    }
}

impl Desk<'_, '_> {
    /// Waits for the person, `left` at most, and no longer than the page may be left alone. Nobody looks at the page meanwhile; it only keeps in
    /// mind which of its boxes are password boxes.
    fn next(&mut self, left: Option<Duration>) -> Result<Next, String> {
        match self.commands.recv_timeout(left.map_or(HAND_LOOK_EVERY, |left| left.min(HAND_LOOK_EVERY))) {
            Ok(command) => Ok(Next::Said(command)),
            Err(RecvTimeoutError::Disconnected) => Err("Stopped.".into()),
            Err(RecvTimeoutError::Timeout) if left == Some(Duration::ZERO) => Ok(Next::Late),
            Err(RecvTimeoutError::Timeout) => {
                self.browser.check()?;
                self.browser.mind_passwords();
                Ok(Next::Quiet)
            }
        }
    }

    /// The forms of the page: none when it cannot say.
    fn forms(&mut self) -> Result<Vec<crate::forms::PageForm>, String> {
        let forms = self.browser.forms();
        self.browser.check()?;
        Ok(forms.unwrap_or_default())
    }

    /// Whether filling the form in may press the page's button, as the page is now.
    fn press(&mut self, made: &Made) -> Press {
        match self.browser.observe(false) {
            Ok(seen) if made.page.is_some() => self.agent.form_press(self.id, made, &seen),
            _ => Press::Stays,
        }
    }

    /// A run that stopped for the person goes on.
    fn resume(&mut self) -> Result<(), String> {
        if std::mem::take(&mut self.stopped) { self.agent.resume(self.id).map_err(|error| error.to_string()) } else { Ok(()) }
    }
}

/// The page a question was asked on.
fn asked_on<'a>(question: &'a Question, here: &'a str) -> &'a str {
    if question.page.is_empty() { here } else { &question.page }
}

/// An address up to its path.
fn path(url: &str) -> String {
    url.split(['?', '#']).next().unwrap_or_default().to_owned()
}

#[cfg(test)]
mod tests;
