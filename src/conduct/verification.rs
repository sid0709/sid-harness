//! Auto mode observes the same tab without sending input, repeating a
//! submission, or spending planner calls while a person is using the page.
use super::RunBrowser;
use crate::{
    mission::{RunCommand, Told},
    observe::Observation,
    run::Agent,
    skill::verification::{Check, Verification, detect},
    task::{Autonomy, StopReason},
};
use serde_json::json;
use std::{
    sync::mpsc::{Receiver, RecvTimeoutError},
    time::{Duration, Instant},
};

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
    ) -> Result<Option<RunCommand>, String> {
        let Some(handle) = agent.session(id) else {
            return Err("Session ended.".into());
        };
        let _waiting = crate::ending::waiting(message);
        let auto = {
            let s = handle.lock().unwrap();
            s.task.autonomy == Autonomy::Auto
                && self
                    .initial
                    .is_some_and(|c| s.task.skill(c.skill).is_some())
        };
        let start = Instant::now();
        let provider = self.initial.map(|c| c.skill).unwrap_or("unknown");
        let mut paused = !auto || self.initial.is_none_or(|c| c.check != Check::Checking);
        if paused {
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

#[cfg(test)]
mod tests;
