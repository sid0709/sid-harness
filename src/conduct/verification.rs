//! Auto mode observes the same tab without sending input, repeating a
//! submission, or spending planner calls while a person is using the page.
use super::{Journey, RunBrowser};
use crate::{
    mission::{RunCommand, Told},
    observe::Observation,
    run::{Agent, Step},
    skill::verification::{Check, Verification, detect},
    task::{Autonomy, StopReason},
};
use serde_json::json;
use std::{
    sync::mpsc::{Receiver, RecvTimeoutError},
    time::{Duration, Instant},
};

/// How often the page is looked at while the person's hand is at work on it (`watch_hand`).
#[cfg(not(test))]
const HAND_LOOK_EVERY: Duration = Duration::from_secs(2);
#[cfg(test)]
const HAND_LOOK_EVERY: Duration = Duration::from_millis(20);
/// How long a page the person's hand is awaited on is watched before their own word is waited for instead.
const HAND_WATCH: Duration = Duration::from_secs(600);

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
        commands: &Receiver<RunCommand>,
        message: &str,
        journey: &mut Journey,
    ) -> Result<Option<RunCommand>, String> {
        let Some(handle) = agent.session(id) else {
            return Err("Session ended.".into());
        };
        let _waiting = crate::ending::waiting(message);
        let (auto, watch) = {
            let s = handle.lock().unwrap();
            let on_its_own = s.task.autonomy == Autonomy::Auto;
            let known = self
                .initial
                .is_some_and(|c| s.task.skill(c.skill).is_some());
            (on_its_own && known, on_its_own && !known)
        };
        if watch {
            return watch_hand(agent, id, browser, commands, message, journey);
        }
        let told = journey.hand_told.take().is_some_and(|told| told == message);
        let start = Instant::now();
        let provider = self.initial.map(|c| c.skill).unwrap_or("unknown");
        let mut paused = told || !auto || self.initial.is_none_or(|c| c.check != Check::Checking);
        if paused && !told {
            browser.tell(Told::Paused(message.into()));
        }
        agent.diagnostic(
            id,
            json!({"phase":"verification.wait","provider":provider,"auto":auto}),
        );
        let mut attempts = 0;
        let mut failures = 0;
        loop {
            browser.check()?;
            // Long waits leave control with the person. Do not poll forever.
            if !auto || start.elapsed() >= Duration::from_secs(180) || failures >= 3 {
                if !paused {
                    browser.tell(Told::Paused(message.into()));
                }
                let reason = if !auto {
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
                        "phase": "verification.manual", "provider": provider, "reasonCode": reason,
                        "observations": attempts, "elapsedMs": start.elapsed().as_millis(),
                    }),
                );
                let command = commands.recv().map_err(|_| "Stopped.".to_string())?;
                browser.tell(Told::Resumed);
                return Ok(Some(command));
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
                {
                    let mut s = handle.lock().unwrap();
                    if s.awaiting
                        .as_ref()
                        .is_some_and(|a| a.hand && a.stop.reason == StopReason::Captcha)
                    {
                        s.awaiting = None;
                        s.wait_over = false;
                        s.forget_plan();
                        s.notes.push("The verification prompt cleared. Inspect the current page before continuing. Never repeat a previous submission without checking its result.".into());
                    }
                }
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
            if !paused
                && (start.elapsed() >= Duration::from_secs(8)
                    || detect(&obs).is_some_and(|c| c.check == Check::Interactive))
            {
                browser.tell(Told::Paused(message.into()));
                paused = true;
            }
        }
    }
}

/// The person's hand on a page whose check no skill of the run reads (a challenge of no known provider, a code, a
/// sign-in), in auto mode: the page is looked at quietly every `HAND_LOOK_EVERY`, and the run goes on by itself once a
/// look is one it must answer (`Agent::waiting_unchanged`: the page left, or moved on and settled and the checker may be
/// asked whether the person is done, which `hand_done` decides with no driving model), or once a word comes from the
/// person. The pause is told once for the whole wait (`Journey::hand_told`), and its end when a step no longer waits
/// (`resumed`). After `HAND_WATCH`, or three looks that failed, the person's word is waited for, as before. A run of
/// 2026-12-21 waited for the person's word after they had passed an image challenge that was a field of a form: the
/// challenge was no provider's, and the run only went on when they told it to.
fn watch_hand(
    agent: &Agent,
    id: &str,
    browser: &mut dyn RunBrowser,
    commands: &Receiver<RunCommand>,
    message: &str,
    journey: &mut Journey,
) -> Result<Option<RunCommand>, String> {
    if journey.hand_told.as_deref() != Some(message) {
        browser.tell(Told::Paused(message.into()));
        agent.diagnostic(
            id,
            json!({"phase":"verification.wait","provider":"unknown","auto":false,"watch":true}),
        );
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
                json!({"phase":"verification.manual","provider":"unknown","reasonCode":reason,
                    "elapsedMs":start.elapsed().as_millis()}),
            );
            let command = commands.recv().map_err(|_| "Stopped.".to_string())?;
            journey.hand_told = None;
            browser.tell(Told::Resumed);
            return Ok(Some(command));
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
