//! The person and the parts of an order: what they say to them, what they see of them, and how long they are waited for.

use std::{sync::mpsc::TryRecvError, time::Instant};

use super::{Going, PATIENCE, Part, Wait};
use crate::{
    mission::{RunCommand, Told},
    words::phrase,
};

impl Going<'_> {
    pub(super) fn hear_the_person(&mut self) {
        loop {
            let command = match self.crews.inbox.fresh() {
                Ok(command) => command,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    // Nobody is there any more to answer.
                    if self.working() == 0 && !self.more_can_begin() {
                        self.parts.iter_mut().for_each(|part| part.say = None);
                    }
                    return;
                }
            };
            self.moved = Instant::now();
            match self.asks.heard(command) {
                Ok(answers) => answers.into_iter().for_each(|(at, answer)| self.say(at, answer)),
                Err(RunCommand::Continue) => {
                    for at in 0..self.parts.len() {
                        if matches!(self.parts[at].waits, Some(Wait::Word(_))) {
                            self.say(at, RunCommand::Continue);
                        }
                    }
                }
                Err(RunCommand::Message { text }) => self.hear_message(text),
                Err(command) => self.crews.inbox.hold(command),
            }
        }
    }

    /// Words of the person's: all that are at work hear them, and so does the run that gave the parts out, once this is over.
    fn hear_message(&mut self, text: String) {
        let someone_waits = self.parts.iter().any(|part| part.live && part.waits.is_some());
        for at in 0..self.parts.len() {
            let text = match &self.parts[at] {
                Part { live: false, .. } => continue,
                Part { waits: Some(_), .. } => text.clone(),
                _ => format!("The person wrote this to all the helpers at once. Take from it what concerns your part, and go on: {text}"),
            };
            self.say(at, RunCommand::Message { text });
        }
        self.crews.inbox.hold(RunCommand::Message { text });
        // One that nobody waited for may change what is to be done: the parts that have not begun would not know of it.
        if !someone_waits && self.closed.is_none() && self.more_can_begin() {
            self.closed = Some("the person wrote something meanwhile, which you read next: take it into account, and give the rest out again if they still want it.".into());
        }
    }

    /// Shows the part as it stands, when it stands otherwise than the person's list has it.
    pub(super) fn show(&mut self, at: usize) {
        let part = &mut self.parts[at];
        if part.piece == part.told {
            return;
        }
        part.told = part.piece.clone();
        let piece = part.piece.clone();
        self.tell(Told::Piece(self.piece(at), piece));
    }

    pub(super) fn show_how_it_stands(&mut self) {
        let status = phrase("{} of {} done · {} at work", &[&self.done(), &self.order.enough, &self.working()]);
        if self.paused.is_none() && self.status != status {
            self.status.clone_from(&status);
            self.tell(Told::Status(Some(status)));
        }
    }

    /// Once nothing moves without the person, says so; and lets them go when they do not come, unless something is ready that
    /// only their leave is missing for.
    pub(super) fn wait_for_the_person(&mut self) {
        let only_they_can = self.live() > 0 && self.working() == 0 && !(self.more_can_begin() && self.has_room()) && self.parts.iter().any(|part| part.say.is_some());
        if !only_they_can {
            if self.paused.take().is_some() {
                self.tell(Told::Resumed);
                self.status.clear();
            }
            return;
        }
        let waiting: Vec<usize> = (0..self.parts.len()).filter(|at| self.parts[*at].waits.is_some()).collect();
        let words: Vec<String> = waiting
            .iter()
            .filter_map(|at| match &self.parts[*at].waits {
                Some(Wait::Word(why)) => Some(format!("{}: {}", self.parts[*at].piece.title, why.trim())),
                _ => None,
            })
            .collect();
        let question = waiting.iter().find_map(|at| self.asks.of(*at)).map(str::to_owned);
        let (what, told) = match question.filter(|_| words.is_empty()) {
            Some(question) => (question.clone(), Told::Awaiting(question)),
            None => {
                let words = words.join("\n");
                (words.clone(), Told::Paused(words))
            }
        };
        if self.paused.as_ref().is_none_or(|(before, _)| *before != what) {
            let held = crate::ending::waiting(&what);
            self.paused = Some((what, held));
            self.tell(told);
        }
        if self.moved.elapsed() >= PATIENCE && !waiting.iter().any(|at| self.asks.waits_for_leave(*at)) {
            self.parts.iter_mut().for_each(|part| part.say = None);
            self.closed.get_or_insert_with(|| "all that were at work need the person, who did not come.".into());
        }
    }
}
