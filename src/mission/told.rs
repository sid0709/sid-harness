//! What a run tells the person while it works, and the change of the mission each makes (docs/agent-core.md §3.8 in
//! the app). The run, its web search and its watched model calls tell through a `Teller`, from any thread; the platform
//! records each as a change of the mission (`Told::change`), so every platform records the same changes and every
//! view draws them alike.

use std::{fmt, path::PathBuf, sync::Arc};

use crate::{clarify::Unclear, learn::Proposal, milestones::Milestones, resource::ResourceEvent, run::Question};

use super::{AskId, Change, Crew, DraftNote, MadeFile, Piece, PieceId, Reached, SecureForm};

/// What a run tells the person while it works.
#[derive(Clone, Debug, PartialEq)]
pub enum Told {
    /// What the run is doing, as the header shows it.
    Progress(String),
    /// What the run did on the page.
    Action(String),
    /// What the run is held up by, as the header shows it while it lasts; none when the wait is over.
    Status(Option<String>),
    /// A line of what the run is doing, such as what it understood of the request.
    Note { text: String, detail: String },
    /// What the run read from the person's memory, files and tools, and what it wrote there.
    Resources(Vec<ResourceEvent>),
    /// The milestones the run works to.
    Plan(Milestones),
    Question(Question),
    /// The run has nothing else left to do, and waits for the answer to this question.
    Awaiting(String),
    /// The run asks the person this on one card: it ends with it, or `waits` for the answer.
    Unclear { unclear: Unclear, waits: bool },
    /// How far the run has come.
    Reached(Reached),
    /// The run's secure form as it stands now; none when there is none any more.
    Form(Option<SecureForm>),
    /// The wait for the person is over, and the run goes on.
    Resumed,
    /// The run hands the page to the person, and says why.
    Paused(String),
    /// Answers the run typed that the vault does not have, which the person may keep.
    Proposals(Vec<Proposal>),
    /// A yes-or-no question about the person that the run stopped on.
    Fact(String),
    /// A picture the run made, kept as this file.
    Picture(PathBuf),
    /// A file of the chat that the run made, saved or pictured, or made anew.
    File(MadeFile),
    /// The run works on independent pieces of the task at the same time.
    Crew(Crew),
    /// How one of them stands now.
    Piece(PieceId, Piece),
    /// The answer a web search drafted, while it is checked on its page.
    Draft(DraftNote),
}

impl Told {
    /// The change of the mission this makes, said on the mission's leg `leg`.
    pub fn change(&self, leg: u32) -> Change {
        match self {
            Self::Progress(text) | Self::Action(text) => Change::Step { text: text.clone() },
            Self::Status(status) => Change::Status { status: status.clone() },
            Self::Note { text, detail } => Change::Note { text: text.clone(), detail: detail.clone() },
            Self::Resources(events) => Change::Resources { events: events.clone() },
            Self::Plan(plan) => Change::Plan { plan: plan.clone() },
            Self::Question(question) => Change::Asked { question: question.clone() },
            Self::Awaiting(id) => Change::Awaiting { ask: AskId { leg, id: id.clone() } },
            Self::Unclear { unclear, waits } => Change::Unclear { unclear: unclear.clone(), waits: *waits },
            Self::Reached(reached) => Change::Reached { reached: *reached },
            Self::Form(form) => Change::Form { form: form.as_ref().map(|form| form.on_leg(leg)) },
            Self::Resumed => Change::Resumed,
            Self::Paused(message) => Change::Handoff { message: message.clone() },
            Self::Proposals(proposals) => Change::Offered { proposals: proposals.clone() },
            Self::Fact(question) => Change::Fact { question: question.clone() },
            Self::Picture(path) => Change::Picture { path: path.clone() },
            Self::File(file) => Change::File { file: file.clone() },
            Self::Crew(crew) => Change::Crew { crew: crew.clone() },
            Self::Piece(id, piece) => Change::Piece { id: *id, piece: piece.clone() },
            Self::Draft(note) => Change::Draft { note: note.clone() },
        }
    }

    /// Its name, for a line of the diagnostics log. Every kind is named here with no catch-all, so whoever adds one is
    /// told by the compiler to name it.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Progress(..) => "progress",
            Self::Action(..) => "action",
            Self::Status(..) => "status",
            Self::Note { .. } => "note",
            Self::Resources(..) => "resources",
            Self::Plan(..) => "plan",
            Self::Question(..) => "question",
            Self::Awaiting(..) => "awaiting",
            Self::Unclear { .. } => "unclear",
            Self::Reached(..) => "reached",
            Self::Form(..) => "form",
            Self::Resumed => "resumed",
            Self::Paused(..) => "paused",
            Self::Proposals(..) => "proposals",
            Self::Fact(..) => "fact",
            Self::Picture(..) => "picture",
            Self::File(..) => "file",
            Self::Crew(..) => "crew",
            Self::Piece(..) => "piece",
            Self::Draft(..) => "draft",
        }
    }
}

/// Where a run, its web search and its watched model calls tell what they do, from any thread.
#[derive(Clone)]
pub struct Teller(Arc<dyn Fn(Told) + Send + Sync>);

impl Teller {
    pub fn new(tell: impl Fn(Told) + Send + Sync + 'static) -> Self {
        Self(Arc::new(tell))
    }

    pub fn tell(&self, told: Told) {
        (self.0)(told);
    }
}

impl fmt::Debug for Teller {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Teller")
    }
}
