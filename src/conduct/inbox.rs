//! What the person says to a run, in the order it is to be heard. The run's loop takes it up between its steps. A tool that
//! goes on for long (`workers`) takes it up while it works, uses what is meant for it, and holds the rest for the loop, which
//! then hears it as it was said.

use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    sync::mpsc::{Receiver, RecvError, RecvTimeoutError, TryRecvError},
    time::{Duration, Instant},
};

use crate::{mission::RunCommand, sealed::Sealed};

pub(super) struct Inbox<'a> {
    commands: &'a Receiver<RunCommand>,
    held: RefCell<VecDeque<RunCommand>>,
    /// The questions whose asker is gone, by their ids: what they asked.
    orphaned: RefCell<HashMap<String, String>>,
    /// The details the person gave privately, by their keys.
    private: RefCell<Vec<(String, Sealed)>>,
}

impl<'a> Inbox<'a> {
    pub(super) fn new(commands: &'a Receiver<RunCommand>) -> Self {
        Self { commands, held: RefCell::default(), orphaned: RefCell::default(), private: RefCell::default() }
    }

    pub(super) fn try_recv(&self) -> Result<RunCommand, TryRecvError> {
        loop {
            let command = match self.held.borrow_mut().pop_front() {
                Some(command) => command,
                None => self.commands.try_recv()?,
            };
            if let Some(command) = self.meant(command) {
                return Ok(command);
            }
        }
    }

    pub(super) fn recv(&self) -> Result<RunCommand, RecvError> {
        loop {
            match self.try_recv() {
                Ok(command) => return Ok(command),
                Err(TryRecvError::Disconnected) => return Err(RecvError),
                Err(TryRecvError::Empty) => {}
            }
            if let Some(command) = self.meant(self.commands.recv()?) {
                return Ok(command);
            }
        }
    }

    pub(super) fn recv_timeout(&self, wait: Duration) -> Result<RunCommand, RecvTimeoutError> {
        let until = Instant::now() + wait;
        loop {
            match self.try_recv() {
                Ok(command) => return Ok(command),
                Err(TryRecvError::Disconnected) => return Err(RecvTimeoutError::Disconnected),
                Err(TryRecvError::Empty) => {}
            }
            let left = until.saturating_duration_since(Instant::now());
            if let Some(command) = self.meant(self.commands.recv_timeout(left)?) {
                return Ok(command);
            }
        }
    }

    /// What was said since, past what is held.
    pub(super) fn fresh(&self) -> Result<RunCommand, TryRecvError> {
        self.commands.try_recv()
    }

    /// Whether the person said something that the run's loop has not taken up yet.
    pub(super) fn brings_something(&self) -> bool {
        let mut held = self.held.borrow_mut();
        if held.is_empty() && let Ok(command) = self.commands.try_recv() {
            held.push_back(command);
        }
        !held.is_empty()
    }

    /// Keeps `command` for the run's loop.
    pub(super) fn hold(&self, command: RunCommand) {
        self.held.borrow_mut().push_back(command);
    }

    /// Gives back `command`, which was just taken up: it is the next that is heard.
    pub(super) fn put_back(&self, command: RunCommand) {
        self.held.borrow_mut().push_front(command);
    }

    /// Whoever asked the question `id` is gone, and the person may still answer it: the run hears the answer with what it is
    /// an answer to.
    pub(super) fn orphan(&self, id: String, asked: String) {
        self.orphaned.borrow_mut().insert(id, asked);
    }

    /// The details the person gave the run privately, by their keys, for the browsers of what it gives out (`workers`).
    pub(super) fn private(&self) -> Vec<(String, Sealed)> {
        self.private.borrow().clone()
    }

    /// Keeps a detail the person typed in the run's secure form with them.
    pub(super) fn keep(&self, key: String, words: Sealed) {
        self.private.borrow_mut().push((key, words));
    }

    /// The command as the run's loop is to hear it: none for one that tells it nothing.
    fn meant(&self, command: RunCommand) -> Option<RunCommand> {
        let orphaned = self.orphaned.borrow();
        match command {
            RunCommand::Answer { id, text, allow } => Some(match orphaned.get(&id) {
                Some(asked) => {
                    let said = match (text.trim(), allow) {
                        ("", Some(true)) => "yes",
                        ("", _) => "no",
                        (said, _) => said,
                    };
                    RunCommand::Message { text: format!("{said} (my answer to: {asked})") }
                }
                None => RunCommand::Answer { id, text, allow },
            }),
            RunCommand::Skip { id } => (!orphaned.contains_key(&id)).then_some(RunCommand::Skip { id }),
            RunCommand::Privately { id } => (!orphaned.contains_key(&id)).then_some(RunCommand::Privately { id }),
            // One given privately is kept for the browser to type, whoever asked for it.
            RunCommand::Private { id, key, label, value } => {
                self.private.borrow_mut().push((key.clone(), value.clone()));
                Some(RunCommand::Private { id, key, label, value })
            }
            command => Some(command),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::mpsc, thread};

    use super::*;

    fn message(text: &str) -> RunCommand {
        RunCommand::Message { text: text.into() }
    }

    #[test]
    fn what_was_held_is_heard_first_and_in_the_order_it_was_said() {
        let (say, heard) = mpsc::channel();
        let inbox = Inbox::new(&heard);
        for text in ["one", "two", "three"] {
            say.send(message(text)).unwrap();
        }
        // A tool that works long takes up what comes, and puts off what is not for it.
        assert_eq!(inbox.fresh(), Ok(message("one")));
        inbox.hold(message("one"));
        assert_eq!(inbox.fresh(), Ok(message("two")), "what is held is not given to the tool again");
        inbox.hold(message("two"));
        assert_eq!(inbox.try_recv(), Ok(message("one")));
        assert_eq!(inbox.recv(), Ok(message("two")));
        assert_eq!(inbox.recv_timeout(Duration::ZERO), Ok(message("three")));
        assert_eq!(inbox.try_recv(), Err(TryRecvError::Empty));
        assert_eq!(inbox.recv_timeout(Duration::from_millis(5)), Err(RecvTimeoutError::Timeout));
        // What is held is still heard when the person can say no more.
        inbox.hold(message("four"));
        drop(say);
        assert_eq!(inbox.recv(), Ok(message("four")));
        assert_eq!((inbox.try_recv(), inbox.recv()), (Err(TryRecvError::Disconnected), Err(RecvError)));
        assert_eq!(inbox.recv_timeout(Duration::from_secs(5)), Err(RecvTimeoutError::Disconnected));
    }

    #[test]
    fn what_is_waiting_to_be_heard_is_seen_and_stays_first() {
        let (say, heard) = mpsc::channel();
        let inbox = Inbox::new(&heard);
        assert!(!inbox.brings_something());
        say.send(message("one")).unwrap();
        say.send(message("two")).unwrap();
        assert!(inbox.brings_something() && inbox.brings_something());
        assert_eq!((inbox.try_recv(), inbox.try_recv()), (Ok(message("one")), Ok(message("two"))));
        assert!(!inbox.brings_something());
    }

    #[test]
    fn what_is_put_back_is_heard_next() {
        let (say, heard) = mpsc::channel();
        let inbox = Inbox::new(&heard);
        inbox.hold(message("one"));
        inbox.hold(message("two"));
        say.send(message("three")).unwrap();
        let one = inbox.try_recv().unwrap();
        inbox.put_back(one);
        for text in ["one", "two", "three"] {
            assert_eq!(inbox.try_recv(), Ok(message(text)));
        }
    }

    #[test]
    fn a_wait_ends_with_what_is_said_meanwhile() {
        let (say, heard) = mpsc::channel();
        let speaker = thread::spawn(move || {
            thread::sleep(Duration::from_millis(30));
            say.send(RunCommand::Skip { id: "gone".into() }).unwrap();
            say.send(RunCommand::Continue).unwrap();
        });
        let inbox = Inbox::new(&heard);
        inbox.orphan("gone".into(), "Which size?".into());
        assert_eq!(inbox.recv(), Ok(RunCommand::Continue), "a question let go whose asker is gone tells the run nothing");
        speaker.join().unwrap();
    }

    #[test]
    fn an_answer_to_a_question_whose_asker_is_gone_is_heard_with_the_question() {
        let (say, heard) = mpsc::channel();
        let inbox = Inbox::new(&heard);
        inbox.orphan("1.2.q1".into(), "North shop: which size?".into());
        let answer = |id: &str, text: &str, allow| RunCommand::Answer { id: id.into(), text: text.into(), allow };
        let private = RunCommand::Private { id: "1.2.q1".into(), key: "card".into(), label: "Card".into(), value: "1".into() };
        for command in [answer("1.2.q1", "Medium", None), answer("1.2.q1", "", Some(true)), answer("1.2.q1", "", Some(false)), answer("q4", "Blue", None), private.clone()] {
            say.send(command).unwrap();
        }
        let said = || inbox.try_recv().unwrap();
        assert_eq!(said(), message("Medium (my answer to: North shop: which size?)"));
        assert_eq!(said(), message("yes (my answer to: North shop: which size?)"));
        assert_eq!(said(), message("no (my answer to: North shop: which size?)"));
        assert_eq!(said(), answer("q4", "Blue", None), "the run's own questions are answered as ever");
        assert_eq!(said(), private, "and no private word becomes a message");
        assert_eq!(inbox.private(), [("card".to_owned(), "1".into())]);
    }
}
