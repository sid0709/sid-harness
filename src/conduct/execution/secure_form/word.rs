//! The waits of a run that is out of work, or stopped, with a form up: they end with the person's word, as ever, or with the form.

use super::*;
use crate::conduct::verification::their_word;

/// How such a wait ended.
pub(in crate::conduct::execution) enum Word {
    Said(RunCommand),
    /// Nobody came in time.
    Late,
    /// The form settled what the run waited for, and the run was told.
    Settled,
}

impl Forms {
    /// The person's next word, within `limit` when there is one, as `their_word` waits for it. What they do with the form meanwhile is
    /// carried out here.
    pub(in crate::conduct::execution) fn word(&mut self, desk: &mut Desk<'_, '_>, limit: Option<Duration>) -> Result<Word, String> {
        if !self.on {
            return Ok(their_word(desk.browser, desk.commands, limit)?.map_or(Word::Late, Word::Said));
        }
        let mut start = Instant::now();
        loop {
            let end = match desk.next(limit.map(|limit| limit.saturating_sub(start.elapsed())))? {
                Next::Late => return Ok(Word::Late),
                Next::Quiet => self.watch(desk)?,
                Next::Said(RunCommand::Form { id, reply }) => {
                    start = Instant::now();
                    self.reply(desk, id, reply)?
                }
                Next::Said(RunCommand::Privately { id }) => {
                    start = Instant::now();
                    self.privately(desk, &id)?;
                    End::Stays
                }
                Next::Said(command) => {
                    // The run goes on, and presses the page's button by itself.
                    if let Some(shown) = self.shown.as_mut().filter(|shown| shown.form.state.takes_words()) {
                        shown.form.sends = false;
                        self.show(desk);
                    }
                    return Ok(Word::Said(command));
                }
            };
            match end {
                End::Stays => {}
                // A run that stopped goes on when the person says so, and not because they left a question.
                End::Skipped if desk.stopped => {}
                End::Over | End::ByHand | End::Skipped => return Ok(Word::Settled),
            }
        }
    }
}
