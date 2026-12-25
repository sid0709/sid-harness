//! What the parts of an order say: what each does, what it asks, that it waits for the person, and how it ended.

use std::time::Instant;

use serde_json::json;

use super::{Going, Over, Said, UNDONE, UNDONE_AT_FIRST, Wait, line};
use crate::{
    conduct::workers::asks::Asked,
    mission::{PieceState, RunCommand, Told},
    run::Question,
};

impl Going<'_> {
    pub(super) fn hear(&mut self, (at, said): (usize, Said)) {
        self.moved = Instant::now();
        match said {
            Said::Told(told) => self.hear_told(at, told),
            Said::Over(over) => self.hear_over(at, *over),
        }
        self.show(at);
    }

    fn hear_told(&mut self, at: usize, told: Told) {
        match told {
            Told::Progress(text) | Told::Action(text) | Told::Note { text, .. } => self.parts[at].piece.said = line(&text),
            Told::Question(question) => self.ask(at, question),
            Told::Awaiting(_) => self.waits(at, Wait::Answer),
            // A part that stops with something ready for the person's leave waits for that, and not for a word.
            Told::Paused(_) if self.asks.waits_for_leave(at) => self.waits(at, Wait::Answer),
            Told::Paused(why) => self.waits(at, Wait::Word(why)),
            Told::Resumed => self.goes_on(at),
            Told::Proposals(proposals) => {
                let new: Vec<_> = proposals.into_iter().filter(|proposal| !self.offered.contains(&format!("{proposal:?}"))).collect();
                if !new.is_empty() {
                    self.offered.extend(new.iter().map(|proposal| format!("{proposal:?}")));
                    self.tell(Told::Proposals(new));
                }
            }
            told @ (Told::Picture(_) | Told::File(_)) => self.tell(told),
            // The list shows what a part does; its plan, its sources and how long its model takes are its own.
            // A piece has no form of its own: it hands its page over, as every private detail of one always was.
            Told::Form(_) => {}
            // Nor does it ask what the task means: that is settled before the task is given out.
            Told::Unclear { .. } | Told::Reached(_) => {}
            Told::Status(_) | Told::Resources(_) | Told::Plan(_) | Told::Fact(_) | Told::Crew(_) | Told::Piece(..) | Told::Draft(_) => {}
        }
    }

    fn ask(&mut self, at: usize, question: Question) {
        let (piece, title) = (self.piece(at), self.order.parts[at].title.as_str());
        match self.asks.ask(at, piece, title, question) {
            Asked::Now(question) => self.tell(Told::Question(*question)),
            Asked::Already => {}
            Asked::Known(answer) => self.say(at, answer),
        }
    }

    pub(super) fn say(&mut self, at: usize, command: RunCommand) {
        let part = &mut self.parts[at];
        part.spoken_to = true;
        if let Some(say) = &part.say {
            let _ = say.send(command);
        }
    }

    fn waits(&mut self, at: usize, wait: Wait) {
        let said = match &wait {
            Wait::Word(why) => line(why),
            Wait::Answer => self.asks.of(at).and_then(|id| self.asks.text(id)).map(line).unwrap_or_default(),
        };
        let part = &mut self.parts[at];
        if !said.is_empty() {
            part.piece.said = said;
        }
        part.piece.state = PieceState::NeedsPerson;
        part.piece.waits = matches!(wait, Wait::Word(_));
        part.waits = Some(wait);
        part.spoken_to = false;
    }

    fn goes_on(&mut self, at: usize) {
        let part = &mut self.parts[at];
        part.piece.state = PieceState::Working;
        part.piece.waits = false;
        let waited = part.waits.take();
        // It goes on of itself when its page moved on under the person's hand: what they did there (a sign-in, a check they
        // passed) most often holds for the whole site, and its other tabs do not show it yet.
        if part.spoken_to || !matches!(waited, Some(Wait::Word(_))) {
            return;
        }
        let site = part.site.clone();
        for other in 0..self.parts.len() {
            if !site.is_empty() && self.parts[other].site == site && matches!(self.parts[other].waits, Some(Wait::Word(_))) {
                self.say(other, RunCommand::Message { text: "The person did what was asked of them in another tab of this site. Load the page again: if it lets you on now, go on.".into() });
            }
        }
    }

    fn hear_over(&mut self, at: usize, Over { mut came, run, host }: Over) {
        self.full = false;
        self.asks.over(at);
        let part = &mut self.parts[at];
        if part.unwanted && came.state != PieceState::Done {
            came.state = PieceState::Left;
        }
        host.over(came.state == PieceState::NeedsPerson);
        part.live = false;
        part.say = None;
        part.waits = None;
        part.piece.waits = false;
        part.piece.state = came.state;
        part.piece.said = line(&came.said);
        if !came.page.is_empty() {
            part.piece.page.clone_from(&came.page);
        }
        match came.state {
            PieceState::Done => self.undone = 0,
            PieceState::Failed => self.undone += 1,
            _ => {}
        }
        let took = part.began.map_or(0, |began| began.elapsed().as_millis() as u64);
        self.runs.push(json!({"crew": self.number, "piece": at + 1, "title": part.piece.title, "run": run, "state": came.state, "ms": took}));
        self.crews.diagnostic(json!({"phase": "workers.part", "crew": self.number, "piece": at + 1, "state": came.state, "elapsedMs": took, "files": came.files.len()}));
        part.came = Some(came);
        let most = if self.done() == 0 { UNDONE_AT_FIRST } else { UNDONE };
        if self.undone >= most && self.closed.is_none() && self.more_can_begin() {
            self.closed = Some(format!("the last {} that ended were not done. See why, and give the rest out again once it is put right, if it can be.", self.undone));
        }
    }
}
