//! The calls of connected tools a step asks for, made one after another with no look at the page between them: nothing is done to it
//! meanwhile, and each look between two calls took a second or more that nobody read.

use super::*;

/// Makes the calls the host may make without asking, from the question `first` on. Whether any was made: the run looks at the page then.
/// A call the person is to be asked about stays open, and the step after that look asks about it.
#[allow(clippy::too_many_arguments)]
pub(super) fn make(
    agent: &Agent,
    id: &str,
    browser: &dyn RunBrowser,
    commands: &Inbox<'_>,
    asked: &mut Asked,
    tools: &dyn ToolPort,
    journey: &mut Journey,
    first: &str,
) -> Result<bool, String> {
    let mut call = first.to_owned();
    let mut made = false;
    while agent
        .resolve_approved_read(id, &call, tools, |event| {
            browser.tell(Told::Resources(vec![event.clone()]));
        })
        .map_err(|error| error.to_string())?
    {
        made = true;
        browser.check()?;
        journey.tell_files(|told| browser.tell(told));
        // What the person says meanwhile comes before the calls that are left (`Agent::next_call`).
        while let Ok(command) = commands.try_recv() {
            // What they do with the secure form is for the run's loop, which has the form: it hears it before it looks at the page again.
            if matches!(command, RunCommand::Form { .. } | RunCommand::Privately { .. }) {
                commands.put_back(command);
                return Ok(made);
            }
            apply(agent, id, command, asked, tools, browser, journey)?;
        }
        let Some(next) = agent.next_call(id) else { break };
        call = next.id;
    }
    Ok(made)
}
