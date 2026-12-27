//! The mission as every view sees it, and what a view may send it. A host numbers each change of a mission
//! (`MissionEvent`) and every view draws the same `MissionSnapshot`; what the person does comes back as an
//! `Intent`, which `intend` turns into what the run is told. The types carry no platform type (pictures are
//! files, moments are milliseconds since 1970), so that a phone receives them as they are.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::{Crew, MadeFile, Piece, PieceId};
use crate::{clarify::Unclear, learn::Proposal, milestones::Milestones, resource::ResourceEvent, run::Question};

mod ask;
mod form;
mod memory;
mod round;
mod sent;
mod suggested;

pub use ask::*;
pub use form::*;
pub use memory::*;
pub use round::*;
pub use sent::*;
pub use suggested::*;

/// One change of a mission, numbered by its host from 1 in the order the changes happened.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MissionEvent {
    pub seq: u64,
    /// When it happened, in milliseconds since 1970.
    pub at_ms: u64,
    pub change: Change,
}

/// What can change in a mission: what its run said, and what the person said to it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Change {
    /// A run of the mission began on the person's request.
    Begun { goal: String },
    /// The person said something to the run going on.
    Said { text: String },
    /// Files the person handed over with what they say in the change after this one (`Change::given`): a request, words to the
    /// run, or an answer. `alone`: they said nothing else, and the words of that change are the names of the files.
    Given { files: Vec<MadeFile>, alone: bool },
    /// A line of what the run is doing.
    Step { text: String },
    /// A line of what the run is doing, with more under it.
    Note { text: String, detail: String },
    /// What holds the run up (a model slow to answer), in the person's language; none when it is over.
    Status { status: Option<String> },
    /// The skills, tools and memories the run opened or used.
    Resources { events: Vec<ResourceEvent> },
    /// The run's milestones, as it last wrote them.
    Plan { plan: Milestones },
    /// The run asks the person something.
    Asked { question: Question },
    /// The run has nothing else left to do and waits for the answer to this question.
    Awaiting { ask: AskId },
    /// The person answered: `said` is what the chat shows they said, `card` what the question's card says of it.
    Answered { ask: AskId, said: String, card: String },
    /// The person will not answer a question for a detail of theirs.
    Skipped { ask: AskId },
    /// The run asks the person this on one card: it ends with it, or `waits` for the answer.
    Unclear { unclear: Unclear, waits: bool },
    /// The person picked these answers on the card `round`, one for each of its questions in their order.
    Picked { round: AskId, picks: Vec<Pick> },
    /// The card is open once more.
    Reopened { round: AskId, why: Again },
    /// How far the run has come.
    Reached { reached: Reached },
    /// The run's secure form as it stands now; none when there is none any more.
    Form { form: Option<SecureForm> },
    /// The run stopped for the person to act on the page, saying why.
    Handoff { message: String },
    /// The wait for the person is over, and the run goes on.
    Resumed,
    /// The person took the run's tab over: the run waits, at its next step, until they give it back.
    TakenOver,
    /// The person gave the tab back: the run looks at the page again and goes on.
    GivenBack,
    /// Answers the run typed that the vault does not have, which the person may keep.
    Offered { proposals: Vec<Proposal> },
    /// The person kept an offered answer, or would not.
    Kept { offer: OfferId, kept: bool },
    /// The run stopped on a yes-or-no question about the person.
    Fact { question: String },
    /// The person answered it; `saved` is what the vault kept of it (empty when nothing).
    FactAnswered { question: String, yes: bool, saved: String },
    /// A picture the run made for the person, kept as a file.
    Picture { path: PathBuf },
    /// A file of the chat the run made, saved or pictured, or made anew.
    File { file: MadeFile },
    /// The run began to work on independent pieces of the task at the same time.
    Crew { crew: Crew },
    /// How one of them stands now.
    Piece { id: PieceId, piece: Piece },
    /// The answer a web search drafted, as it is written and checked on its page.
    Draft { note: DraftNote },
    /// The run ended: with its answer (`answered`), or with why it could not give one.
    Finished { answered: bool, text: String, sources: Vec<Source> },
    /// The run was stopped before its end, saying so.
    Stopped { message: String },
    /// What the Memory Vault's writer changed after the run (`memories::writer`).
    Remembered { memories: Vec<MemoryLine> },
    /// The person took back a memory the writer had just kept (`Intent::Forget`).
    Forgotten { memory: String },
    /// What the writer found and the person is asked about first, or told of. A mission's log leaves it out: what they then
    /// turn down is kept nowhere.
    Suggested { suggested: Suggested },
    /// The person said yes (`kept`) or no to a suggestion, or it waits no more.
    SuggestionClosed { suggestion: String, kept: bool },
}

/// An answer a run offered to keep: offers are numbered anew by each run, like questions.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OfferId {
    pub leg: u32,
    pub id: String,
}

/// The note of a web search's draft, as the run sends it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DraftNote {
    /// The answer as the search is still writing it.
    Writing { answer: String },
    /// What was shown as it was written is taken back.
    Withdrawn,
    /// The answer the search found, being checked on its page.
    Checking { answer: String, url: String, title: String },
    /// The run's look at the page is over: `checked` when the page held the draft.
    Settled { checked: bool },
}

/// A mission as every view draws it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MissionSnapshot {
    /// The last change applied.
    pub seq: u64,
    /// When the last change happened, in milliseconds since 1970.
    pub updated_ms: u64,
    /// The first request in one line, at most 100 characters.
    pub title: String,
    pub run: RunState,
    /// The runs begun so far; the questions of the run going on carry this number.
    pub leg: u32,
    pub lines: Vec<Line>,
    pub status: Option<String>,
    pub plan: Option<Milestones>,
    pub resources: Vec<ResourceEvent>,
    pub asks: Vec<Ask>,
    pub offers: Vec<Offer>,
    pub facts: Vec<Fact>,
    /// The cards of several questions, in the order they were asked; their questions are in `asks`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rounds: Vec<Round>,
    /// How far the run going on has come, when it says so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reached: Option<Reached>,
    /// The secure form of the run going on, when it asks for one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub form: Option<SecureForm>,
    /// How the last run ended; none while one goes on, or before the first.
    pub ended: Option<Ending>,
    /// When the run going on began, for the line that says how long it took.
    pub started_at_ms: Option<u64>,
    /// The line of the draft the page confirmed, which the run's answer goes into.
    pub confirmed: Option<usize>,
    /// The person holds the run's tab (they took it over), and the run waits until they give it back.
    #[serde(default)]
    pub taken: bool,
    /// What the last run left for the person to say yes to, until they answer or ask for something else.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suggested: Option<Suggested>,
}

/// Whether a run goes on, and what it waits for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RunState {
    /// No run goes on: before the first request, or after one ended.
    #[default]
    Idle,
    Working,
    /// The run waits for the answer to this question, with nothing else left to do.
    Awaiting { ask: AskId },
    /// The run stopped for the person to act on the page.
    Handoff { message: String },
}

impl MissionSnapshot {
    /// Whether the person may take the run's tab over now: only a run at work is taken over, since one that waits
    /// for them waits already, and a tab they hold is theirs.
    pub fn can_take_over(&self) -> bool {
        self.run == RunState::Working && !self.taken
    }
}

impl RunState {
    pub fn is_running(&self) -> bool {
        !matches!(self, Self::Idle)
    }

    /// Whether the run waits for the person (an answer or their hand on the page).
    pub fn is_waiting(&self) -> bool {
        matches!(self, Self::Awaiting { .. } | Self::Handoff { .. })
    }
}

/// One line of a mission's transcript, in the order things happened.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Line {
    Person { text: String },
    /// Files the person handed over with their words, which are the line after this one; `alone` when those are only the names
    /// of the files, and there is nothing more to show.
    Given { files: Vec<MadeFile>, alone: bool },
    Step { text: String },
    Note { text: String, detail: String },
    /// What Sid said: an answer, why it stopped, what it needs from the person.
    Sid { text: String },
    /// A skill, tool or memory the run used, where it was used.
    Resource { event: ResourceEvent },
    Draft { draft: Draft },
    Picture { path: PathBuf },
    /// A file of the chat, as it was last made.
    File { file: MadeFile },
    /// The pieces of the task worked on at the same time, as they stand.
    Crew { crew: Crew },
    /// Where a question was asked; its card is in `asks`.
    Ask { ask: AskId },
    /// Where answers were offered to keep; each is in `offers`, by its id.
    Offer { ids: Vec<OfferId> },
    /// Where a yes-or-no question was asked; it is in `facts`.
    Fact { question: String },
    /// The pages an answer drew on.
    Sources { sources: Vec<Source> },
    /// How long the run took, and how it ended.
    Took { millis: u64, how: How },
    /// What the Memory Vault's writer changed after a run.
    Remembered { memories: Vec<MemoryLine> },
}

/// An answer the run typed that the vault does not have.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Offer {
    pub id: OfferId,
    pub proposal: Proposal,
    pub state: OfferState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OfferState {
    Open,
    Kept,
    Declined,
}

/// A yes-or-no question about the person that a run stopped on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Fact {
    pub question: String,
    pub answered: Option<bool>,
    /// What the vault kept of the answer.
    pub saved: String,
    /// When the run asked it, in milliseconds since 1970; zero in a mission kept before it was told.
    #[serde(default)]
    pub asked_ms: u64,
}

/// The answer a web search drafted, and how checking it on its page went.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    pub answer: String,
    pub url: String,
    pub title: String,
    pub state: DraftState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DraftState {
    /// The search is still writing it.
    Writing,
    /// Being checked on its page.
    Checking,
    /// The page held it.
    Confirmed,
    /// The page did not settle it; the run's own answer follows.
    Unconfirmed,
    /// The run ended before the page was checked.
    Stopped,
}

impl DraftState {
    pub fn is_open(self) -> bool {
        matches!(self, Self::Writing | Self::Checking)
    }
}

/// A page an answer drew on: what to call it, and its address.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub label: String,
    pub url: String,
}

/// How the last run of a mission ended, and its last words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ending {
    pub how: How,
    pub text: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
    #[default]
    Done,
    Failed,
    Stopped,
}
