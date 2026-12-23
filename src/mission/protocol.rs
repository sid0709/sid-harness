//! The mission as every view sees it, and what a view may send it. A host numbers each change of a mission
//! (`MissionEvent`) and every view draws the same `MissionSnapshot`; what the person does comes back as an
//! `Intent`, which `intend` turns into what the run is told. The types carry no platform type (pictures are
//! files, moments are milliseconds since 1970), so that a phone receives them as they are.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use super::{Crew, MadeFile, Piece, PieceId};
use crate::{learn::Proposal, milestones::Milestones, resource::ResourceEvent, run::Question};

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
}

/// A change the Memory Vault's writer made, as a mission shows it: how, which memory, its kind and its words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryLine {
    pub how: crate::memories::writer::How,
    pub id: String,
    pub kind: crate::memories::Kind,
    pub text: String,
    /// The person took it back.
    #[serde(default)]
    pub undone: bool,
}

impl MemoryLine {
    /// The changes of a run in the Memory Vault, as its mission shows them.
    pub fn of(outcome: &crate::memories::writer::Outcome) -> Vec<MemoryLine> {
        outcome
            .changes
            .iter()
            .map(|change| MemoryLine { how: change.how, id: change.id.clone(), kind: change.kind, text: change.text.clone(), undone: false })
            .collect()
    }

    /// Whether the person may take it back: a memory the writer added, not taken back yet.
    pub fn can_undo(&self) -> bool {
        self.how == crate::memories::writer::How::Added && !self.undone
    }
}

/// A question of a mission: question ids are given anew by each run, so the run (`leg`) is part of it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AskId {
    pub leg: u32,
    pub id: String,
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
    /// How the last run ended; none while one goes on, or before the first.
    pub ended: Option<Ending>,
    /// When the run going on began, for the line that says how long it took.
    pub started_at_ms: Option<u64>,
    /// The line of the draft the page confirmed, which the run's answer goes into.
    pub confirmed: Option<usize>,
    /// The person holds the run's tab (they took it over), and the run waits until they give it back.
    #[serde(default)]
    pub taken: bool,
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

/// A question the run asked, and what became of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Ask {
    pub id: AskId,
    pub question: Question,
    pub kind: AskKind,
    pub state: AskState,
    /// The run waited for this answer, with nothing else left to do.
    pub waited: bool,
    /// When it was asked, in milliseconds since 1970; zero in a mission kept before it was told.
    #[serde(default)]
    pub asked_ms: u64,
}

/// What a question asks for, which says how it is answered in every view.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AskKind {
    /// Words, or one of the page's options.
    Reply,
    /// Leave for an action that cannot be taken back, a vault detail or a grant: allowed or not.
    Permission,
    /// Leave for a call of a connected tool: allowed or not.
    ToolPermission,
    /// Something private with no name in the vault: the person enters it on the page.
    Private,
    /// A detail of the person's the vault keeps, by what it calls it.
    Detail { about: String, private: bool },
}

impl AskKind {
    /// The kind of a run's question.
    pub fn of(question: &Question) -> Self {
        if question.tool {
            Self::ToolPermission
        } else if question.needs_decision() {
            Self::Permission
        } else if !question.about.is_empty() {
            Self::Detail { about: question.about.clone(), private: question.private }
        } else if question.private {
            Self::Private
        } else {
            Self::Reply
        }
    }

    pub fn is_decision(&self) -> bool {
        matches!(self, Self::Permission | Self::ToolPermission)
    }

    pub fn is_detail(&self) -> bool {
        matches!(self, Self::Detail { .. })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AskState {
    Open,
    /// Answered; `card` is what the question's card says of the answer.
    Answered { card: String },
    Skipped,
    /// Closed with no answer: its run ended, or a yes-or-no card took its place.
    Closed,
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

/// What a view sends a mission when the person does something. A view never decides what an answer means:
/// it says where the person's words came from, and `intend` decides the rest the same way for every view.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Intent {
    /// What the person typed in the composer, not in a question's own field.
    Type { text: String },
    /// An answer given on a question's own card or field.
    Answer { ask: AskId, answer: AskAnswer },
    /// The person will not answer this question for a detail.
    Skip { ask: AskId },
    /// The Yes or No of a question the run stopped on.
    Fact { question: String, yes: bool },
    /// Keep an offered answer in the vault, or not.
    Keep { offer: OfferId, keep: bool },
    /// The person is done on the page: the run goes on.
    Continue,
    Stop,
    /// The person takes the run's tab over while the run works: the run waits until it is given back.
    TakeOver,
    /// The person gives the tab back.
    GiveBack,
    /// The person takes back a memory the writer just kept.
    Forget { memory: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AskAnswer {
    /// One of the question's options, or words for a plain question.
    Text { text: String },
    /// Allowed or not, for a question that needs a decision; `said` is the words of the button.
    Decision { allow: bool, said: String },
    /// A detail of the person's, which the vault keeps (privately or not) and the run is told.
    Detail { text: String, private: bool },
}

/// What the run is told.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RunCommand {
    /// Words from the person, which the run goes on with.
    Message { text: String },
    Answer { id: String, text: String, allow: Option<bool> },
    /// The person will not answer a question for a detail.
    Skip { id: String },
    /// A detail given privately: the vault keeps it as `key`, named `label`, and only the browser types `value`.
    Private { id: String, key: String, label: String, value: String },
    /// The person is done on the page.
    Continue,
}
