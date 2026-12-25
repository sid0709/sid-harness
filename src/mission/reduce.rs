//! A mission's changes applied to its snapshot, one after another. It is pure, so a host, a store that reads its
//! log back and a test get the same snapshot from the same changes. It keeps what the app's agent panel did with
//! a run's events (Sid 1.50, `sidebar/events.rs`, `ask.rs`, `draft.rs`): the same line of work twice in a row shows
//! once, a plain question closes when its run ends while a question for a detail stays open for the person, and a
//! draft the page confirmed takes the run's answer.

use super::protocol::{
    Ask, AskId, AskKind, AskState, Change, Draft, DraftNote, DraftState, Ending, Fact, How, Line, MissionEvent,
    MissionSnapshot, Offer, OfferId, OfferState, RunState, Source,
};
use super::{MadeFile, Piece, PieceId};
use crate::{learn::Proposal, run::Question};

/// How many characters of the first request the title keeps.
const TITLE_CHARS: usize = 100;

impl MissionSnapshot {
    /// Applies one change. Whether it was applied: a change numbered at or below the last one is a repeat.
    pub fn apply(&mut self, event: &MissionEvent) -> bool {
        if event.seq <= self.seq {
            return false;
        }
        self.seq = event.seq;
        self.updated_ms = event.at_ms;
        match &event.change {
            Change::Begun { goal } => self.begin(goal, event.at_ms),
            Change::Said { text } => {
                self.lines.push(Line::Person { text: text.clone() });
                self.told();
            }
            Change::Given { files, alone } => self.lines.push(Line::Given { files: files.clone(), alone: *alone }),
            Change::Step { text } => self.step(text),
            Change::Note { text, detail } => self.lines.push(Line::Note { text: text.clone(), detail: detail.clone() }),
            Change::Status { status } => self.status.clone_from(status),
            Change::Resources { events } => {
                let shown = events.iter().filter(|event| event.purpose.is_none());
                self.lines.extend(shown.map(|event| Line::Resource { event: event.clone() }));
                self.resources.extend(events.iter().cloned());
            }
            Change::Plan { plan } => self.plan = Some(plan.clone()),
            Change::Asked { question } => self.asked(question, event.at_ms),
            Change::Awaiting { ask } => {
                self.run = RunState::Awaiting { ask: ask.clone() };
                for waited in self.asks.iter_mut().filter(|waited| waited.id == *ask) {
                    waited.waited = true;
                }
            }
            Change::Answered { ask, said, card } => self.answered(ask, said, card),
            Change::Skipped { ask } => {
                if let Some(open) = self.open_ask_mut(ask) {
                    open.state = AskState::Skipped;
                }
            }
            Change::Unclear { unclear, waits } => self.ask_round(unclear, *waits, event.at_ms),
            Change::Picked { round, picks } => self.picked(round, picks),
            Change::Reopened { round, why } => self.reopen(round, *why),
            Change::Reached { reached } => self.reached = Some(*reached),
            Change::Form { form } => self.form.clone_from(form),
            Change::Handoff { message } => {
                self.run = RunState::Handoff { message: message.clone() };
                if !message.is_empty() {
                    self.lines.push(Line::Sid { text: message.clone() });
                }
            }
            Change::Resumed => self.told(),
            Change::TakenOver => self.taken = self.run.is_running(),
            Change::GivenBack => self.taken = false,
            Change::Offered { proposals } => self.offered(proposals),
            Change::Kept { offer, kept } => {
                if let Some(open) = self.offers.iter_mut().find(|open| open.id == *offer && open.state == OfferState::Open) {
                    open.state = if *kept { OfferState::Kept } else { OfferState::Declined };
                }
            }
            Change::Fact { question } => self.fact(question, event.at_ms),
            Change::FactAnswered { question, yes, saved } => {
                if let Some(fact) = self.facts.iter_mut().rev().find(|fact| fact.question == *question && fact.answered.is_none()) {
                    fact.answered = Some(*yes);
                    fact.saved.clone_from(saved);
                }
            }
            Change::Picture { path } => self.lines.push(Line::Picture { path: path.clone() }),
            Change::File { file } => self.made(file),
            Change::Crew { crew } => self.lines.push(Line::Crew { crew: crew.clone() }),
            Change::Piece { id, piece } => self.piece(*id, piece),
            Change::Draft { note } => self.draft(note),
            Change::Finished { answered, text, sources } => self.finish(*answered, text, sources, event.at_ms),
            Change::Stopped { message } => self.stop(message, event.at_ms),
            Change::Remembered { memories } => {
                if !memories.is_empty() {
                    self.lines.push(Line::Remembered { memories: memories.clone() });
                }
            }
            Change::Forgotten { memory } => {
                for line in &mut self.lines {
                    if let Line::Remembered { memories } = line {
                        for kept in memories.iter_mut().filter(|kept| kept.id == *memory) {
                            kept.undone = true;
                        }
                    }
                }
            }
            Change::Suggested { suggested } => self.suggest(suggested),
            Change::SuggestionClosed { suggestion, kept } => self.close_suggestion(suggestion, *kept, event.at_ms),
        }
        true
    }

    /// The open question `id`, or none when it is answered, skipped or closed.
    pub fn open_ask(&self, id: &AskId) -> Option<&Ask> {
        self.asks.iter().find(|ask| ask.id == *id && ask.state == AskState::Open)
    }

    fn open_ask_mut(&mut self, id: &AskId) -> Option<&mut Ask> {
        self.asks.iter_mut().find(|ask| ask.id == *id && ask.state == AskState::Open)
    }

    fn begin(&mut self, goal: &str, at_ms: u64) {
        self.leg += 1;
        self.run = RunState::Working;
        self.ended = None;
        self.status = None;
        self.suggested = None;
        // A run with no plan of its own would show the stages of the run before it as its own.
        self.plan = None;
        self.reached = None;
        self.started_at_ms = Some(at_ms);
        if self.title.is_empty() {
            self.title = title(goal);
        }
        self.lines.push(Line::Person { text: goal.to_owned() });
        self.begin_from_round();
    }

    /// The person told the run something: a run that waited for them goes on.
    fn told(&mut self) {
        if self.run.is_waiting() {
            self.run = RunState::Working;
            self.no_round_waits();
        }
    }

    fn step(&mut self, text: &str) {
        if !matches!(self.lines.last(), Some(Line::Step { text: last }) if last == text) {
            self.lines.push(Line::Step { text: text.to_owned() });
        }
    }

    pub(super) fn asked(&mut self, question: &Question, at_ms: u64) {
        let id = AskId { leg: self.leg, id: question.id.clone() };
        if self.asks.iter().any(|ask| ask.id == id) {
            return;
        }
        let kind = AskKind::of(question);
        self.asks.push(Ask {
            id: id.clone(),
            question: question.clone(),
            kind,
            state: AskState::Open,
            waited: false,
            asked_ms: at_ms,
        });
        self.lines.push(Line::Ask { ask: id });
    }

    /// An answer to a question no longer open changes nothing.
    fn answered(&mut self, id: &AskId, said: &str, card: &str) {
        let Some(open) = self.open_ask_mut(id) else {
            return;
        };
        open.state = AskState::Answered { card: card.to_owned() };
        self.lines.push(Line::Person { text: said.to_owned() });
        self.told();
    }

    fn offered(&mut self, proposals: &[Proposal]) {
        let leg = self.leg;
        let mut ids = Vec::new();
        for proposal in proposals {
            let id = OfferId { leg, id: proposal.id.clone() };
            if !self.offers.iter().any(|offer| offer.id == id) {
                self.offers.push(Offer { id: id.clone(), proposal: proposal.clone(), state: OfferState::Open });
                ids.push(id);
            }
        }
        if !ids.is_empty() {
            self.lines.push(Line::Offer { ids });
        }
    }

    /// The yes-or-no card takes the place of the plain question of the run that asked the same.
    fn fact(&mut self, question: &str, at_ms: u64) {
        let leg = self.leg;
        let replaced = self.asks.iter_mut().filter(|ask| {
            ask.id.leg == leg
                && ask.state == AskState::Open
                && !ask.kind.is_decision()
                && !ask.kind.is_detail()
                && ask.question.text == question
        });
        for ask in replaced {
            ask.state = AskState::Closed;
        }
        self.facts.push(Fact { question: question.to_owned(), answered: None, saved: String::new(), asked_ms: at_ms });
        self.lines.push(Line::Fact { question: question.to_owned() });
    }

    /// The files the run made and its answer names stand right under the answer: the first line of one that was made over and over is
    /// far above it, and was not found there.
    fn files_under(&mut self, answer: &str) {
        let since = self.lines.iter().rposition(|line| matches!(line, Line::Took { .. })).map_or(0, |at| at + 1);
        let of_run = self.lines.split_off(since);
        let (named, others): (Vec<Line>, Vec<Line>) = of_run.into_iter().partition(|line| matches!(line, Line::File { file } if file.is_named_in(answer)));
        self.lines.extend(others.into_iter().chain(named));
    }

    /// A file made anew in the same run stands where it stood, as it is now.
    fn made(&mut self, file: &MadeFile) {
        let since = self.lines.iter().rposition(|line| matches!(line, Line::Took { .. })).map_or(0, |at| at + 1);
        let known = self.lines[since..].iter_mut().find_map(|line| match line {
            Line::File { file: known } if known.path == file.path => Some(known),
            _ => None,
        });
        match known {
            Some(known) => known.clone_from(file),
            None => self.lines.push(Line::File { file: file.clone() }),
        }
    }

    /// The crews of a run are counted anew by each run: a piece is of the last crew of its number.
    fn piece(&mut self, id: PieceId, piece: &Piece) {
        self.lines.iter_mut().rev().any(|line| match line {
            Line::Crew { crew } => crew.take(id, piece),
            _ => false,
        });
    }

    fn draft(&mut self, note: &DraftNote) {
        let shown = self.lines.iter().rposition(|line| matches!(line, Line::Draft { draft } if draft.state.is_open()));
        let draft = match note {
            DraftNote::Writing { answer } => {
                Draft { answer: answer.clone(), url: String::new(), title: String::new(), state: DraftState::Writing }
            }
            DraftNote::Checking { answer, url, title } => {
                Draft { answer: answer.clone(), url: url.clone(), title: title.clone(), state: DraftState::Checking }
            }
            DraftNote::Withdrawn => {
                if let Some(index) = shown {
                    self.lines.remove(index);
                    if let Some(confirmed) = self.confirmed.as_mut()
                        && *confirmed > index
                    {
                        *confirmed -= 1;
                    }
                }
                return;
            }
            DraftNote::Settled { checked } => {
                if let Some(index) = shown
                    && let Line::Draft { draft } = &mut self.lines[index]
                {
                    draft.state = if *checked { DraftState::Confirmed } else { DraftState::Unconfirmed };
                    self.confirmed = checked.then_some(index);
                }
                return;
            }
        };
        match shown {
            Some(index) => self.lines[index] = Line::Draft { draft },
            None => self.lines.push(Line::Draft { draft }),
        }
    }

    /// The run ended. Its answer goes into the draft the page confirmed, or is said, unless the chat just said it.
    fn finish(&mut self, answered: bool, text: &str, sources: &[Source], at_ms: u64) {
        if !self.run.is_running() {
            return;
        }
        let confirmed = self.confirmed.take().filter(|_| answered);
        self.end_run();
        let into_draft = confirmed.is_some_and(|index| match self.lines.get_mut(index) {
            Some(Line::Draft { draft }) if draft.state == DraftState::Confirmed => {
                draft.answer = text.to_owned();
                true
            }
            _ => false,
        });
        // Questions for the person are no answer: the card says them, and they stand on no page.
        let asking = self.ended_asking();
        let repeated = matches!(self.lines.last(), Some(Line::Sid { text: last } | Line::Step { text: last }) if last == text);
        if !into_draft && !repeated && !asking {
            self.lines.push(Line::Sid { text: text.to_owned() });
        }
        if !sources.is_empty() && !asking {
            self.lines.push(Line::Sources { sources: sources.to_vec() });
        }
        self.files_under(text);
        if !answered {
            self.not_started();
        }
        let how = if answered { How::Done } else { How::Failed };
        self.took(how, at_ms);
        self.ended = Some(Ending { how, text: text.to_owned() });
    }

    /// The run was stopped; a mission with no run going on has nothing to stop.
    fn stop(&mut self, message: &str, at_ms: u64) {
        if !self.run.is_running() {
            return;
        }
        self.end_run();
        self.lines.push(Line::Sid { text: message.to_owned() });
        self.took(How::Stopped, at_ms);
        self.ended = Some(Ending { how: How::Stopped, text: message.to_owned() });
    }

    /// What every end of a run does. The run's plain questions and decisions go with it; a question for a detail
    /// stays, since the person may still answer it and the task then goes on, and so does a card of several, whose
    /// answer begins the next run. No draft is left being checked.
    fn end_run(&mut self) {
        self.run = RunState::Idle;
        self.status = None;
        self.form = None;
        self.taken = false;
        let leg = self.leg;
        let closing = |ask: &&Ask| ask.id.leg == leg && ask.state == AskState::Open && !ask.kind.is_detail() && !self.on_open_round(&ask.id);
        let closing: Vec<AskId> = self.asks.iter().filter(closing).map(|ask| ask.id.clone()).collect();
        for ask in self.asks.iter_mut().filter(|ask| closing.contains(&ask.id)) {
            ask.state = AskState::Closed;
        }
        for line in &mut self.lines {
            match line {
                Line::Draft { draft } if draft.state.is_open() => draft.state = DraftState::Stopped,
                Line::Crew { crew } => crew.end(),
                _ => {}
            }
        }
        self.confirmed = None;
    }

    /// The line that says how long the run took, once per run.
    fn took(&mut self, how: How, at_ms: u64) {
        if let Some(started) = self.started_at_ms.take() {
            self.lines.push(Line::Took { millis: at_ms.saturating_sub(started), how });
        }
    }
}

/// The first request in one line of at most [`TITLE_CHARS`] characters, with a mark when there is more.
fn title(goal: &str) -> String {
    let headline = goal.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut letters = headline.chars();
    let mut title: String = letters.by_ref().take(TITLE_CHARS).collect();
    if letters.next().is_some() {
        title.push('…');
    }
    title
}
