//! Auto mode observes the same tab without sending input, repeating a submission, or spending
//! planner calls while the site runs its own check or a person is using the page. A check that
//! asks to be solved is handed to the model when the skill that handles it is on.
use super::{Journey, RunBrowser, inbox::Inbox};
use crate::{
    mission::{RunCommand, Told},
    observe::Observation,
    run::{Agent, Step},
    session::Awaiting,
    skill::verification::{Check, Verification, detect},
    task::{Autonomy, StopReason},
};
use serde_json::json;
use std::{
    sync::mpsc::RecvTimeoutError,
    time::{Duration, Instant},
};

/// How often the page is looked at while the person's hand is at work on it (`watch_hand`).
#[cfg(not(test))]
pub(super) const HAND_LOOK_EVERY: Duration = Duration::from_secs(2);
#[cfg(test)]
pub(super) const HAND_LOOK_EVERY: Duration = Duration::from_millis(20);
/// How long a page the person's hand is awaited on is watched before their own word is waited for instead.
const HAND_WATCH: Duration = Duration::from_secs(600);

/// The person's next word, however long it takes, or none within `limit`. Nobody looks at the page meanwhile, on which they may be typing; it
/// only keeps in mind which of its boxes are password boxes, for the look that comes after (`RunBrowser::mind_passwords`).
pub(super) fn their_word(browser: &dyn RunBrowser, commands: &Inbox<'_>, limit: Option<Duration>) -> Result<Option<RunCommand>, String> {
    let start = Instant::now();
    loop {
        let left = limit.map(|limit| limit.saturating_sub(start.elapsed()));
        match commands.recv_timeout(left.map_or(HAND_LOOK_EVERY, |left| left.min(HAND_LOOK_EVERY))) {
            Ok(command) => return Ok(Some(command)),
            Err(RecvTimeoutError::Disconnected) => return Err("Stopped.".into()),
            Err(RecvTimeoutError::Timeout) if left == Some(Duration::ZERO) => return Ok(None),
            Err(RecvTimeoutError::Timeout) => browser.mind_passwords(),
        }
    }
}

pub(super) struct Watch {
    tab: Option<u32>,
    initial: Option<Verification>,
    stable_url: Option<String>,
}

impl Watch {
    pub(super) fn new(obs: &Observation) -> Self {
        Self {
            tab: obs.tab_here(),
            initial: detect(obs).filter(Verification::blocked),
            stable_url: None,
        }
    }

    fn disabled(&self, task: &crate::task::Task, captcha: bool) -> bool {
        // A named provider always requires its own switch. The generic captcha
        // skill covers checks with no provider. Codes and sign-ins are independent.
        match self.initial {
            Some(c) => task.skill(c.skill).is_none(),
            None => captcha && task.skill(crate::skill::CAPTCHA).is_none(),
        }
    }

    fn cleared(&mut self, obs: &Observation) -> bool {
        if obs.tab_here() != self.tab
            || !obs.viewport.has_size()
            || obs.load.as_ref().is_some_and(|l| !l.drawn)
            || obs.page.as_ref().is_none_or(|p| p.nodes.is_empty())
        {
            self.stable_url = None;
            return false;
        }
        if let Some(check) = detect(obs) {
            self.stable_url = None;
            return check.check == Check::Passed
                && self
                    .initial
                    .is_none_or(|initial| initial.skill == check.skill);
        }
        // With no visible challenge to start with (an opaque frame), its
        // absence now proves nothing. Keep the manual Continue path available.
        if self.initial.is_none()
            || !(obs.url.starts_with("https://") || obs.url.starts_with("http://"))
            || obs.load.as_ref().is_some_and(|l| !l.idle)
            || obs.page.as_ref().is_none_or(|p| {
                let visible = |n: &crate::page::PageNode| {
                    n.w > 0.0 && n.h > 0.0 && !n.states.iter().any(|s| s == "hidden")
                };
                // Do not interpret a widget switching to an opaque challenge
                // frame with unrelated page text around it as progress.
                p.nodes.iter().any(|n| {
                    if n.role != "frame" || !visible(n) {
                        return false;
                    }
                    let name = n.name.to_lowercase();
                    ["captcha", "turnstile", "cloudflare"]
                        .iter()
                        .any(|s| name.contains(s))
                }) || !p
                    .nodes
                    .iter()
                    .any(|n| n.role != "frame" && !n.name.trim().is_empty() && visible(n))
            })
        {
            self.stable_url = None;
            return false;
        }
        self.stable_url.replace(obs.url.clone()).as_ref() == Some(&obs.url)
    }

    pub(super) fn wait(
        mut self,
        agent: &Agent,
        id: &str,
        browser: &mut dyn RunBrowser,
        commands: &Inbox<'_>,
        message: &str,
        journey: &mut Journey,
    ) -> Result<Option<RunCommand>, String> {
        let Some(handle) = agent.session(id) else {
            return Err("Session ended.".into());
        };
        let _waiting = crate::ending::waiting(message);
        let (autonomy, disabled, by_hand) = {
            let s = handle.lock().unwrap();
            // A model can request a handoff even when the provider skill was
            // omitted from the run. Do not turn that into an automatic watcher.
            let captcha = s.awaiting.as_ref().is_some_and(|a| a.stop.reason == StopReason::Captcha);
            (s.task.autonomy, self.disabled(&s.task, captcha), s.awaiting.as_ref().is_some_and(Awaiting::by_hand))
        };
        let auto = autonomy == Autonomy::Auto;
        // A sign-in or a code the person types is theirs whatever check stands beside it on the page, and code alone tells when it is done.
        let watch = auto && (by_hand || !disabled);
        if watch && (by_hand || self.initial.is_none()) {
            return watch_hand(agent, id, browser, commands, message, journey);
        }
        let told = journey.hand_told.take().is_some_and(|told| told == message);
        let start = Instant::now();
        let provider = self.initial.map(|c| c.skill).unwrap_or("unknown");
        let paused = told || !watch || self.initial.is_none_or(|c| c.check != Check::Checking);
        if paused && !told {
            browser.tell(Told::Paused(message.into()));
        }
        agent.diagnostic(
            id,
            json!({"phase":"verification.wait","provider":provider,"auto":auto,"autonomy":autonomy,
                "watch":watch,"managed":self.initial.is_some_and(|c| c.check == Check::Checking)}),
        );
        if paused && !told && watch {
            agent.diagnostic(id, json!({"phase":"verification.handoff","provider":provider,
                "autonomy":autonomy,"reasonCode":"interactive"}));
        }
        let mut attempts = 0;
        let mut failures = 0;
        // Ends the wait for the person's hand on a check and lets the run go on from the page
        // it now shows: the check cleared, or it now asks to be solved by the model.
        let release = |note: &str| {
            let mut s = handle.lock().unwrap();
            if s.awaiting
                .as_ref()
                .is_some_and(|a| a.hand && a.stop.reason == StopReason::Captcha)
            {
                s.awaiting = None;
                s.wait_over = false;
                s.forget_plan();
                s.notes.push(note.to_string());
            }
        };
        loop {
            browser.check()?;
            // Long waits leave control with the person. Do not poll forever.
            if !watch || start.elapsed() >= Duration::from_secs(180) || failures >= 3 {
                if !paused {
                    browser.tell(Told::Paused(message.into()));
                }
                let reason = if disabled {
                    "skill_disabled"
                } else if !auto {
                    if self.initial.is_none() {
                        "unknown_widget"
                    } else {
                        "manual_mode"
                    }
                } else if failures >= 3 {
                    "observe_error"
                } else {
                    "timeout"
                };
                agent.diagnostic(
                    id,
                    json!({
                        "phase": "verification.manual", "provider": provider, "autonomy":autonomy, "reasonCode": reason,
                        "observations": attempts, "elapsedMs": start.elapsed().as_millis(),
                    }),
                );
                let command = their_word(browser, commands, None)?;
                browser.tell(Told::Resumed);
                return Ok(command);
            }
            match commands.recv_timeout(Duration::from_millis(800)) {
                Ok(command) => {
                    if paused {
                        browser.tell(Told::Resumed);
                    }
                    return Ok(Some(command));
                }
                Err(RecvTimeoutError::Disconnected) => return Err("Stopped.".into()),
                Err(RecvTimeoutError::Timeout) => {}
            }
            browser.check()?;
            attempts += 1;
            let Ok(obs) = browser.observe(false) else {
                self.stable_url = None;
                failures += 1;
                continue;
            };
            failures = 0;
            if self.cleared(&obs) {
                release("The verification prompt cleared. Inspect the current page before continuing. Never repeat a previous submission without checking its result.");
                agent.diagnostic(
                    id,
                    json!({"phase":"verification.cleared","provider":provider,
                    "observations":attempts,"elapsedMs":start.elapsed().as_millis()}),
                );
                if paused {
                    browser.tell(Told::Resumed);
                }
                return Ok(None);
            }
            // Keep waiting quietly as long as the site visibly runs its own check. In Auto mode
            // with the skill on, a check that starts asking to be solved (or no longer says it
            // is running) is handed back to the model, which solves it, not to the person. An
            // opaque frame cannot tell us that, so retain the bounded fallback.
            let current = detect(&obs);
            let interactive = current.is_some_and(|c| c.check == Check::Interactive);
            if !paused && (interactive || (current.is_none() && start.elapsed() >= Duration::from_secs(8))) {
                release("The site's verification now asks to be solved on the page. Read the verification skill that is on if you have not, solve the check it describes (tick its box, choose the pictures or type the characters), and press its verify button. Stop for the person only if it cannot be solved.");
                agent.diagnostic(id, json!({"phase":"verification.solve","provider":provider,
                    "autonomy":autonomy,"reasonCode":if interactive { "interactive" } else { "unconfirmed" },
                    "observations":attempts,"elapsedMs":start.elapsed().as_millis()}));
                return Ok(None);
            }
        }
    }
}

/// The person's hand on a page whose check no skill of the run reads (a challenge of no known provider, a code, a
/// sign-in), in auto mode: the page is looked at quietly every `HAND_LOOK_EVERY`, and the run goes on by itself once a
/// look is one it must answer (`Agent::waiting_unchanged`: the page left, or moved on and settled and the checker may be
/// asked whether the person is done, which `hand_done` decides with no driving model), or once a word comes from the
/// person. While they type a sign-in or a code no model is asked at all: `run/by_hand.rs` tells by code when they are
/// done. The pause is told once for the whole wait (`Journey::hand_told`), and its end when a step no longer waits
/// (`resumed`). After `HAND_WATCH`, or three looks that failed, the person's word is waited for, as before. A run of
/// 2026-12-21 waited for the person's word after they had passed an image challenge that was a field of a form: the
/// challenge was no provider's, and the run only went on when they told it to.
fn watch_hand(
    agent: &Agent,
    id: &str,
    browser: &mut dyn RunBrowser,
    commands: &Inbox<'_>,
    message: &str,
    journey: &mut Journey,
) -> Result<Option<RunCommand>, String> {
    if journey.hand_told.as_deref() != Some(message) {
        browser.tell(Told::Paused(message.into()));
        agent.diagnostic(
            id,
            json!({"phase":"verification.wait","provider":"unknown","auto":true,"watch":true,
                "autonomy":Autonomy::Auto,"managed":false}),
        );
        agent.diagnostic(id, json!({"phase":"verification.handoff","provider":"unknown",
            "autonomy":Autonomy::Auto,"reasonCode":"unrecognized_or_manual_step"}));
        journey.hand_told = Some(message.to_owned());
    }
    let start = Instant::now();
    let mut failures = 0;
    loop {
        match commands.recv_timeout(HAND_LOOK_EVERY) {
            Ok(command) => {
                journey.hand_told = None;
                browser.tell(Told::Resumed);
                return Ok(Some(command));
            }
            Err(RecvTimeoutError::Disconnected) => return Err("Stopped.".into()),
            Err(RecvTimeoutError::Timeout) => {}
        }
        browser.check()?;
        if start.elapsed() >= HAND_WATCH || failures >= 3 {
            let reason = if failures >= 3 {
                "observe_error"
            } else {
                "timeout"
            };
            agent.diagnostic(
                id,
                json!({"phase":"verification.manual","provider":"unknown","autonomy":Autonomy::Auto,"reasonCode":reason,
                    "elapsedMs":start.elapsed().as_millis()}),
            );
            let command = their_word(browser, commands, None)?;
            journey.hand_told = None;
            browser.tell(Told::Resumed);
            return Ok(command);
        }
        let Ok(obs) = browser.observe(false) else {
            failures += 1;
            continue;
        };
        failures = 0;
        if !agent.waiting_unchanged(id, &obs) {
            return Ok(None);
        }
    }
}

/// Tells the end of the pause told for the person's hand (`watch_hand`) once a step no longer waits for it: the person
/// is done, or the run went another way.
pub(super) fn resumed(browser: &mut dyn RunBrowser, journey: &mut Journey, step: &Step) {
    if step.hand.is_none() && journey.hand_told.take().is_some() {
        browser.tell(Told::Resumed);
    }
}

#[cfg(test)]
mod tests;
