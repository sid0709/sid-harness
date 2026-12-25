//! What the person does in any view, turned into what the run is told: one rule for every view. It is the rule
//! the app's agent panel followed (Sid 1.50, `sidebar/submit.rs`, `ask.rs`) with one change from its Full Agent:
//! words typed in the composer never answer a private question that has no name in the vault, since the run would
//! read them. The person enters such a value on the page and continues.

mod round;

use super::protocol::{
    Ask, AskAnswer, AskId, AskKind, AskState, Change, Intent, Line, MissionSnapshot, OfferId, OfferState, RunCommand,
};
use super::suggested;
use super::rounds::unpicked;
use crate::{
    answers::{NOT_PRIVATE, NOT_PRIVATE_SECRET},
    memories::suggested::NotKept,
    sealed::Sealed,
};

/// The person's vault, as a mission needs it. The host keeps the values; a host with no vault keeps nothing and
/// still says what the run is told.
pub trait MissionVault {
    /// Keeps the answer to a question for a detail: none when there is nothing to keep (the question stays
    /// open), or why it cannot be kept.
    fn answer_detail(&mut self, about: &str, question: &str, text: &str, private: bool)
    -> Result<Option<KeptDetail>, String>;
    /// Keeps the Yes or No to a question about the person.
    fn answer_fact(&mut self, question: &str, yes: bool) -> KeptFact;
    /// Keeps an answer a run offered.
    fn keep_answer(&mut self, title: &str, text: &str);
    /// Whether the person's Memory Vault keeps by itself, after the run, what lasts of their answers (the app's
    /// docs/diary-memory-keys.md §5.5): an open answer then only goes to the run, and a yes or no is not kept here.
    fn keeps_memories(&self) -> bool {
        false
    }
    /// The person's word on a suggestion of the Memory Vault's, with their own words in its place if they changed it
    /// (`Keeper::answer_suggestion`). A platform that never suggests has none waiting.
    fn answer_suggestion(&mut self, _suggestion: &str, _keep: bool, _text: Option<&str>) -> Result<(), NotKept> {
        Err(NotKept::Gone)
    }
    /// The person wants no more suggestions, and none of those `_shown` (`Keeper::stop_suggesting`).
    fn stop_suggesting(&mut self, _shown: &[String]) -> Result<(), NotKept> {
        Err(NotKept::Gone)
    }
}

/// What the vault made of the answer to a question for a detail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptDetail {
    /// What the question's card says of the answer.
    pub card: String,
    /// What the chat shows the person said.
    pub said: String,
    /// What the run that asked is told.
    pub reply: DetailReply,
    /// What a later run is told, when the one that asked has ended.
    pub follow_up: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DetailReply {
    Text { text: String },
    /// Given privately: the run's browser types `value` by `key`, and the model never reads it.
    Private { key: String, label: String, value: Sealed },
}

/// What the vault made of a Yes or No: what it kept (empty when nothing), and what the run is told.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct KeptFact {
    pub saved: String,
    pub message: String,
}

/// What an intent comes to: the changes for the host to number and apply, and what the host does.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Effects {
    pub changes: Vec<Change>,
    /// What the run going on is told, in order.
    pub commands: Vec<RunCommand>,
    /// No run goes on: a new one begins in the mission on this request (then `Change::Begun`).
    pub begin: Option<String>,
    /// The run is to be stopped (then `Change::Stopped`, in the host's words).
    pub stop: bool,
    /// Why nothing was done, for the view to say.
    pub refused: Option<Refusal>,
    /// A memory the writer kept that the person took back: the host takes it out of the Memory Vault, as the person.
    pub forget: Option<String>,
    /// What the vault kept, for a view that shows it beside the answer.
    pub note: Option<String>,
    /// The person's hand on the run's tab: taken over (`Some(true)`) or given back (`Some(false)`), for the host to
    /// set on the run's pace (`browse::Hand`). A hand is taken before the run is told anything, and given back after.
    pub taken: Option<bool>,
    /// The person's own words when the intent was an order to the agent: a task begun, or words sent to a run at work.
    /// A platform keeps it in the person's diary (`person::diary`). An answer, a skip, a button and the words a vault
    /// makes are no order.
    pub order: Option<String>,
    /// `begin` answers a card of the mission (`Round`): the platform says so to the chat before the run (`Chat::answer_next`), and
    /// takes it back when no run could begin.
    pub answers: bool,
}

/// Why an intent was not carried out. Each view says it in its own words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Words typed in the composer do not answer a question that needs a decision: its buttons do.
    UseDecision,
    /// A private value with no name in the vault is entered on the page, and then the person continues.
    EnterOnPage,
    /// The question, the yes-or-no or the offer is no longer open, or does not take this kind of answer.
    NotOpen,
    /// A yes-or-no is answered while the run waits for the person, not while it works.
    Busy,
    /// The vault could not keep the answer, and says why.
    Vault { note: String },
}

/// What `intent` comes to for `mission` as it is now.
pub fn intend(mission: &MissionSnapshot, intent: Intent, vault: &mut dyn MissionVault) -> Effects {
    match intent {
        Intent::Type { text } => typed(mission, text),
        Intent::Answer { ask, answer } => give_answer(mission, &ask, answer, vault),
        Intent::Skip { ask } => skip(mission, &ask),
        Intent::Privately { ask } => privately(mission, &ask),
        Intent::Fact { question, yes } => fact(mission, question, yes, vault),
        Intent::Keep { offer, keep } => keep_offer(mission, offer, keep, vault),
        Intent::Continue if mission.run.is_running() => Effects {
            changes: vec![Change::Resumed],
            commands: vec![RunCommand::Continue],
            ..Effects::default()
        },
        Intent::Stop if mission.run.is_running() => Effects { stop: true, ..Effects::default() },
        Intent::Continue | Intent::Stop => Effects::default(),
        Intent::TakeOver if mission.can_take_over() => {
            Effects { changes: vec![Change::TakenOver], taken: Some(true), ..Effects::default() }
        }
        Intent::GiveBack if mission.taken => Effects {
            changes: vec![Change::GivenBack],
            commands: vec![RunCommand::Message { text: GIVEN_BACK.into() }],
            taken: Some(false),
            ..Effects::default()
        },
        Intent::TakeOver | Intent::GiveBack => Effects::default(),
        Intent::Round { round, act } => round::act(mission, &round, act),
        Intent::Forget { memory } => forget(mission, memory),
        Intent::Remember { suggestion, keep, text } => suggested::remember(mission, suggestion, keep, text.as_deref(), vault),
        Intent::StopSuggesting => suggested::stop_suggesting(mission, vault),
    }
}

/// A memory the writer kept after a run, taken back by the person: once, and only one it added.
fn forget(mission: &MissionSnapshot, memory: String) -> Effects {
    let kept = mission.lines.iter().any(|line| {
        matches!(line, Line::Remembered { memories } if memories.iter().any(|kept| kept.id == memory && kept.can_undo()))
    });
    if !kept {
        return refuse(Refusal::NotOpen);
    }
    Effects { changes: vec![Change::Forgotten { memory: memory.clone() }], forget: Some(memory), ..Effects::default() }
}

/// What the run is told when the person gives its tab back: the page may not be as it last saw it, and what it
/// planned may be done or undone. The browser does not run what was planned before (`browse::Hand`).
const GIVEN_BACK: &str = "I worked on the page myself and gave it back to you. Look at the page as it is now before you go on: what you planned may be done already, or changed.";

fn refuse(why: Refusal) -> Effects {
    Effects { refused: Some(why), ..Effects::default() }
}

/// Words typed in the composer. With no run going on they begin one. Otherwise they answer the first open
/// question of the run that is not for a detail (a detail has a field of its own) and not in its secure form, or the run goes on with them. A card
/// of several questions closes with them: they go out as they are, as the answer or as something new.
fn typed(mission: &MissionSnapshot, text: String) -> Effects {
    if !mission.run.is_running() {
        return Effects { changes: unpicked(mission).into_iter().collect(), begin: Some(text.clone()), order: Some(text), ..Effects::default() };
    }
    let first = mission.asks.iter().find(|ask| {
        let elsewhere = ask.kind.is_detail() || mission.is_in_form(&ask.id) || mission.round_of(&ask.id).is_some();
        ask.id.leg == mission.leg && ask.state == AskState::Open && !elsewhere
    });
    match first {
        Some(ask) if ask.kind.is_decision() => refuse(Refusal::UseDecision),
        Some(ask) if ask.kind == AskKind::Private => refuse(Refusal::EnterOnPage),
        Some(ask) => told_answer(ask, text, None),
        None => Effects {
            changes: vec![Change::Said { text: text.clone() }],
            commands: vec![RunCommand::Message { text: text.clone() }],
            order: Some(text),
            ..Effects::default()
        },
    }
}

/// The run is told the answer to its question under the question's id.
fn told_answer(ask: &Ask, said: String, allow: Option<bool>) -> Effects {
    Effects {
        changes: vec![Change::Answered { ask: ask.id.clone(), said: said.clone(), card: said.clone() }],
        commands: vec![RunCommand::Answer { id: ask.id.id.clone(), text: said, allow }],
        ..Effects::default()
    }
}

fn give_answer(mission: &MissionSnapshot, id: &AskId, answer: AskAnswer, vault: &mut dyn MissionVault) -> Effects {
    let Some(ask) = mission.open_ask(id) else {
        return refuse(Refusal::NotOpen);
    };
    match (answer, &ask.kind) {
        (AskAnswer::Text { text }, AskKind::Reply) if let Some(round) = mission.round_of(id) => round::answer_one(mission, round, ask, &text),
        (AskAnswer::Decision { allow, said }, kind) if kind.is_decision() => told_answer(ask, said, Some(allow)),
        (AskAnswer::Text { text }, AskKind::Reply) => told_answer(ask, text, None),
        // Words on its card would be read as those of the composer are, also when a program outside sends them.
        (AskAnswer::Text { .. }, AskKind::Private) => refuse(Refusal::EnterOnPage),
        // One that asks for a secret is answered privately, whatever a view says of its answer.
        (AskAnswer::Detail { text, private }, AskKind::Detail { about, .. }) => {
            detail(mission, ask, about, &text, private || ask.question.secret, vault)
        }
        _ => refuse(Refusal::NotOpen),
    }
}

/// The vault keeps the answer to a question for a detail first. The run that asked then hears it under the
/// question's id, a later run hears it as news, and with no run going on the task goes on in a new one.
fn detail(
    mission: &MissionSnapshot,
    ask: &Ask,
    about: &str,
    text: &str,
    private: bool,
    vault: &mut dyn MissionVault,
) -> Effects {
    if text.trim().is_empty() {
        return Effects::default();
    }
    let kept = if !private && vault.keeps_memories() {
        Ok(crate::answers::answer_sent(about, &ask.question.text, text).map(super::unkept::detail_of))
    } else {
        vault.answer_detail(about, &ask.question.text, text, private)
    };
    let kept = match kept {
        Ok(Some(kept)) => kept,
        Ok(None) => return Effects::default(),
        Err(note) if ask.question.secret && note == NOT_PRIVATE => return refuse(Refusal::Vault { note: NOT_PRIVATE_SECRET.into() }),
        Err(note) => return refuse(Refusal::Vault { note }),
    };
    let KeptDetail { card, said, reply, follow_up } = kept;
    let mut effects =
        Effects { changes: vec![Change::Answered { ask: ask.id.clone(), said, card }], ..Effects::default() };
    if !mission.run.is_running() {
        effects.begin = Some(follow_up);
        return effects;
    }
    let asked = ask.id.leg == mission.leg;
    effects.commands.push(match reply {
        DetailReply::Text { text } if asked => RunCommand::Answer { id: ask.id.id.clone(), text, allow: None },
        DetailReply::Text { .. } => RunCommand::Message { text: follow_up },
        DetailReply::Private { key, label, value } => {
            RunCommand::Private { id: if asked { ask.id.id.clone() } else { String::new() }, key, label, value }
        }
    });
    effects
}

/// A question for a detail left unanswered. The run that asked does without it.
fn skip(mission: &MissionSnapshot, id: &AskId) -> Effects {
    let Some(ask) = mission.open_ask(id).filter(|ask| ask.kind.is_detail()) else {
        return refuse(Refusal::NotOpen);
    };
    let mut effects = Effects { changes: vec![Change::Skipped { ask: ask.id.clone() }], ..Effects::default() };
    if mission.run.is_running() && ask.id.leg == mission.leg {
        effects.commands.push(RunCommand::Skip { id: ask.id.id.clone() });
    }
    effects
}

/// A question for a detail that the run that asked it puts into its secure form. The question stays open until the form is filled in, and
/// its card still takes the answer when the run has no form for it.
fn privately(mission: &MissionSnapshot, id: &AskId) -> Effects {
    let runs = mission.run.is_running() && id.leg == mission.leg;
    let Some(ask) = mission.open_ask(id).filter(|ask| runs && ask.kind.is_detail()) else {
        return refuse(Refusal::NotOpen);
    };
    Effects { commands: vec![RunCommand::Privately { id: ask.id.id.clone() }], ..Effects::default() }
}

/// The Yes or No of a question the run stopped on. The vault keeps it, and the task goes on with what it says.
fn fact(mission: &MissionSnapshot, question: String, yes: bool, vault: &mut dyn MissionVault) -> Effects {
    if mission.run.is_running() && !mission.run.is_waiting() {
        return refuse(Refusal::Busy);
    }
    if !mission.facts.iter().any(|fact| fact.question == question && fact.answered.is_none()) {
        return refuse(Refusal::NotOpen);
    }
    let KeptFact { saved, message } = if vault.keeps_memories() {
        KeptFact { saved: String::new(), message: crate::answers::fact_message(&question, yes) }
    } else {
        vault.answer_fact(&question, yes)
    };
    let mut effects = Effects {
        changes: vec![Change::FactAnswered { question, yes, saved: saved.clone() }],
        note: (!saved.is_empty()).then_some(saved),
        ..Effects::default()
    };
    if mission.run.is_running() {
        effects.changes.push(Change::Said { text: message.clone() });
        effects.commands.push(RunCommand::Message { text: message });
    } else {
        effects.begin = Some(message);
    }
    effects
}

/// An offered answer kept in the vault, or turned down.
fn keep_offer(mission: &MissionSnapshot, id: OfferId, keep: bool, vault: &mut dyn MissionVault) -> Effects {
    let Some(offer) = mission.offers.iter().find(|offer| offer.id == id && offer.state == OfferState::Open) else {
        return refuse(Refusal::NotOpen);
    };
    if keep {
        vault.keep_answer(&offer.proposal.title, &offer.proposal.text);
    }
    Effects { changes: vec![Change::Kept { offer: id, kept: keep }], ..Effects::default() }
}
