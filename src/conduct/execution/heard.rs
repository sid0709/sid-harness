//! What came from the person while the run went on, taken in: their words, answers and leave.

use std::sync::mpsc::TryRecvError;

use super::*;
use crate::{mission::on_a_card, run::Step};

/// Takes what came from the person during a model call, and says whether the batch it planned still goes out. What they
/// said takes priority over it, unless they ask for just what it does: the run reads it with the next look all the same.
#[allow(clippy::too_many_arguments)]
pub(super) fn still_goes_out(
    agent: &Agent,
    id: &str,
    step: &Step,
    commands: &Inbox<'_>,
    asked: &mut Asked,
    tools: &dyn ToolPort,
    browser: &dyn RunBrowser,
    journey: &Journey,
) -> Result<bool, String> {
    let (mut heard, mut goes_out) = (false, true);
    let mut in_form = Vec::new();
    loop {
        let command = match commands.try_recv() {
            Ok(command) => command,
            Err(TryRecvError::Disconnected) if !heard => return Err("Stopped.".into()),
            Err(_) => {
                in_form.into_iter().for_each(|command| commands.hold(command));
                return Ok(goes_out);
            }
        };
        heard = true;
        // What they typed in the secure form goes into the page as it is now, before the run does anything more there.
        if matches!(command, RunCommand::Form { .. }) {
            goes_out = false;
            in_form.push(command);
            continue;
        }
        // A question goes to the form after the step, which needs nothing of it.
        if matches!(command, RunCommand::Privately { .. }) {
            in_form.push(command);
            continue;
        }
        let wish = match &command {
            RunCommand::Message { text } if goes_out && !journey.brings_files() => Some(text.clone()),
            _ => None,
        };
        // Asked while the message is taken in, which asks the decision model as well.
        goes_out = std::thread::scope(|scope| {
            let same = wish.as_deref().map(|text| scope.spawn(move || agent.asks_for_just_that(id, text, step)));
            apply(agent, id, command, asked, tools, browser, journey)?;
            Ok::<bool, String>(same.is_some_and(|same| same.join().unwrap_or(false)))
        })?;
    }
}

pub(super) fn apply(
    agent: &Agent,
    id: &str,
    command: RunCommand,
    asked: &mut Asked,
    tools: &dyn ToolPort,
    browser: &dyn RunBrowser,
    journey: &Journey,
) -> Result<(), String> {
    journey.asking.heard(&command);
    match command {
        RunCommand::Message { text } => agent.say(id, &journey.heard(&text)),
        RunCommand::Answer { id: question, text, .. } if on_a_card(&question) => agent.say_beside(id, &journey.heard(&text)),
        RunCommand::Answer {
            id: question,
            text,
            allow,
        } => {
            if let Some(allow) = allow {
                asked.permissions.remove(&question);
                if asked.tool.as_deref() == Some(&question) {
                    asked.tool = None;
                    browser.check()?;
                    return agent
                        .resolve_tool(id, &question, allow, tools, |event| {
                            browser.tell(Told::Resources(vec![event.clone()]));
                        })
                        .map_err(|error| error.to_string());
                }
            }
            let heard = agent.answer_decided(id, &question, &journey.answered(text), allow);
            if heard.is_ok() {
                for line in journey.keep_grants(agent, id) {
                    browser.tell(Told::Note {
                        text: line,
                        detail: String::new(),
                    });
                }
            }
            heard
        }
        RunCommand::Skip { id: question } => {
            asked.permissions.remove(&question);
            agent.decline(id, &question)
        }
        RunCommand::Private {
            id: question,
            key,
            label,
            value,
        } => {
            browser.keep_secret(&key, value.open());
            agent.answer_private(id, &question, &key, &label)
        }
        // A run with no form for it: the question's own card takes the answer, in private.
        RunCommand::Privately { id: question } => {
            agent.turn_private(id, &question);
            Ok(())
        }
        // The run's secure form has taken these (`secure_form.rs`).
        RunCommand::Form { .. } => Ok(()),
        RunCommand::Continue => agent.say(
            id,
            "I’m ready for you to continue. Check the page as it is now.",
        ),
    }
    .map_err(|error| error.to_string())
}
