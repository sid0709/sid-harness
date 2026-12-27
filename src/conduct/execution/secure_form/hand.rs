//! The form for a page the run handed over: it comes in the place of the wait for the person's hand (`conduct/verification.rs`), which they
//! can go back to at any time, and which it is when the page has no form that is surely the one.

use super::*;
use super::super::{Asked, apply};
use crate::conduct::Journey;
use crate::ports::ToolPort;
use crate::run::private_form::Press;
use crate::task::{Autonomy, Irreversible, StopReason};

/// How the wait for the person ended.
pub(in crate::conduct::execution) enum Hand {
    /// The page is theirs to fill in: they are waited for as before.
    Theirs,
    /// The run goes on, with what they said when they said something.
    Goes(Option<RunCommand>),
}

/// What the person's leave is taken in with, and the wait is told by.
pub(in crate::conduct::execution) struct Talk<'a> {
    pub asked: &'a mut Asked,
    pub tools: &'a dyn ToolPort,
    pub journey: &'a mut Journey,
    /// What the run waits for, in its words.
    pub message: &'a str,
}

/// What came of asking the person whether the page's button may be pressed.
enum Leave {
    Given(bool),
    Ended(Option<RunCommand>),
}

impl Forms {
    /// Waits for the person with a form for what the run handed the page over for (`stop`).
    pub(in crate::conduct::execution) fn hand_over(&mut self, desk: &mut Desk<'_, '_>, stop: &StopInfo, talk: &mut Talk<'_>) -> Result<Hand, String> {
        if !self.on || !matches!(stop.reason, StopReason::Credentials | StopReason::VerificationCode) {
            return Ok(Hand::Theirs);
        }
        let _waiting = crate::ending::waiting(talk.message);
        let up = self.shown.as_ref().is_some_and(|shown| shown.stop.is_some() && shown.form.state.takes_words());
        if !up {
            // They have the page already.
            if talk.journey.hand_told.is_some() {
                return Ok(Hand::Theirs);
            }
            let forms = desk.forms()?;
            let Some(made) = desk.agent.form_for_hand(desk.id, stop, &forms) else { return Ok(Hand::Theirs) };
            let url = made.page.as_ref().map(|page| page.url.clone()).unwrap_or_default();
            if self.is_closed_to(&site(&url)) {
                return Ok(Hand::Theirs);
            }
            let sends = match desk.press(&made) {
                Press::Goes => true,
                Press::Stays => false,
                Press::Asks(kind) => match ask_leave(desk, talk, &made, &url, kind, self.patience)? {
                    Leave::Given(sends) => sends,
                    Leave::Ended(command) => return Ok(goes(desk, talk, command)),
                },
            };
            pause(desk, talk);
            self.count(&url);
            self.put_up(desk, Shown::new(made, Some(stop.clone()), url, sends));
        }
        let auto = desk.agent.session(desk.id).is_some_and(|session| session.lock().unwrap().task.autonomy == Autonomy::Auto);
        loop {
            if self.shown.as_ref().is_none_or(|shown| shown.since.elapsed() >= self.patience) {
                self.close(desk);
                desk.agent.stop_waiting(desk.id).map_err(|error| error.to_string())?;
                return Ok(goes(desk, talk, None));
            }
            let end = match desk.next(None)? {
                Next::Said(RunCommand::Form { id, reply }) => self.reply(desk, id, reply)?,
                Next::Said(RunCommand::Privately { id }) => {
                    self.privately(desk, &id)?;
                    End::Stays
                }
                Next::Said(command) => {
                    self.close(desk);
                    return Ok(goes(desk, talk, Some(command)));
                }
                Next::Quiet | Next::Late => match self.watch(desk)? {
                    // In auto mode code tells when they did it on the page, and the run goes on from there by itself.
                    End::Stays if auto && desk.browser.observe(false).is_ok_and(|seen| !desk.agent.waiting_unchanged(desk.id, &seen)) => {
                        return Ok(Hand::Goes(None));
                    }
                    end => end,
                },
            };
            match end {
                End::Stays => {}
                End::ByHand => return Ok(Hand::Theirs),
                End::Over | End::Skipped => return Ok(goes(desk, talk, None)),
            }
        }
    }
}

/// Tells the wait, once for the whole of it.
fn pause(desk: &Desk<'_, '_>, talk: &mut Talk<'_>) {
    if talk.journey.hand_told.as_deref() != Some(talk.message) {
        desk.browser.tell(Told::Paused(talk.message.to_owned()));
        talk.journey.hand_told = Some(talk.message.to_owned());
    }
}

/// The wait is over.
fn goes(desk: &Desk<'_, '_>, talk: &mut Talk<'_>, command: Option<RunCommand>) -> Hand {
    if talk.journey.hand_told.take().is_some() {
        desk.browser.tell(Told::Resumed);
    }
    Hand::Goes(command)
}

/// Asks the person's leave for what the page's button does, before they are asked for anything private: with the card every such press is
/// asked about with.
fn ask_leave(desk: &mut Desk<'_, '_>, talk: &mut Talk<'_>, made: &Made, url: &str, kind: Irreversible, patience: Duration) -> Result<Leave, String> {
    let button = made.page.as_ref().and_then(|page| page.button.as_ref()).map(|button| button.name.clone()).unwrap_or_default();
    let Some(question) = desk.agent.ask_press(desk.id, url, &button, kind) else { return Ok(Leave::Given(false)) };
    talk.asked.permissions.insert(question.id.clone());
    desk.browser.tell(Told::Question(question.clone()));
    pause(desk, talk);
    let start = Instant::now();
    loop {
        match desk.next(Some(patience.saturating_sub(start.elapsed())))? {
            Next::Quiet => {}
            Next::Late => {
                desk.agent.stop_waiting(desk.id).map_err(|error| error.to_string())?;
                return Ok(Leave::Ended(None));
            }
            Next::Said(command) if matches!(&command, RunCommand::Answer { id, .. } if *id == question.id) => {
                apply(desk.agent, desk.id, command, talk.asked, talk.tools, &*desk.browser, talk.journey)?;
                // An answer that is neither yes nor no is the run's to read.
                return Ok(desk.agent.press_answered(desk.id, url, kind).map_or(Leave::Ended(None), |press| Leave::Given(press == Press::Goes)));
            }
            Next::Said(command) => return Ok(Leave::Ended(Some(command))),
        }
    }
}
