//! Missions as cards on a board (the app's docs/full-agent-harness.md §12): what a view that shows each mission as a
//! card around the agent draws, worked out from the snapshots alone. How a mission stands, the step it is at, its
//! trail, the resources it uses (`card`) and the agent's own line across missions (`voice`) are decided here once, so
//! that the desktop's Full Agent and a phone's full view say the same of the same mission and no view decides it
//! again. The values carry the data alone: a view says them in its own words.

use serde::{Deserialize, Serialize};

use super::{
    Piece,
    protocol::{Ask, AskState, Ending, Fact, How, Line, MissionSnapshot, RunState, SecureForm},
};
use crate::{
    milestones::State,
    resource::{MemoryUse, ResourceEvent, ResourceKind, ResourceStatus},
};

/// One thing a mission waits on the person for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Need<'a> {
    /// Its run stopped for the person to act on the page, saying why.
    Handoff(&'a str),
    /// A part of its task needs them to act on its page, while others are worked on.
    Part(&'a Piece),
    /// The person holds its run's tab.
    Taken,
    /// Its run's secure form: the person fills it in, or does it on the page.
    Form(&'a SecureForm),
    /// A question still open, which its form does not answer.
    Ask(&'a Ask),
    /// A yes-or-no about the person, not answered yet.
    Fact(&'a Fact),
}

/// Everything `mission` waits on the person for: the handoff, else the parts of the task that wait for them; the tab they
/// hold, its run's secure form, the open questions as they were asked, then the yes-or-nos. The Today rail (`agenda`) and the cards go by this
/// one list.
pub fn needs(mission: &MissionSnapshot) -> Vec<Need<'_>> {
    let mut needs = Vec::new();
    if let RunState::Handoff { message } = &mission.run {
        needs.push(Need::Handoff(message));
    } else {
        let pieces = mission.lines.iter().flat_map(|line| match line {
            Line::Crew { crew } => crew.pieces.as_slice(),
            _ => &[],
        });
        needs.extend(pieces.filter(|piece| piece.waits).map(Need::Part));
    }
    if mission.taken {
        needs.push(Need::Taken);
    }
    needs.extend(mission.form.as_ref().filter(|form| form.state.is_open()).map(Need::Form));
    needs.extend(mission.asks.iter().filter(|ask| ask.state == AskState::Open && !mission.is_in_form(&ask.id)).map(Need::Ask));
    needs.extend(mission.facts.iter().filter(|fact| fact.answered.is_none()).map(Need::Fact));
    needs
}

/// How a mission stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Standing {
    /// Nothing was asked of it yet.
    #[default]
    Idle,
    Working,
    /// It waits on the person: a question, a yes-or-no, or their hand on the page.
    NeedsYou,
    /// The person holds its tab, and its run waits until they give it back.
    Taken,
    Done,
    Failed,
    Stopped,
}

impl Standing {
    /// A run goes on, at work or waiting.
    pub fn is_live(self) -> bool {
        matches!(self, Self::Working | Self::NeedsYou | Self::Taken)
    }
}

/// A stage of a mission's plan.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Stage {
    pub title: String,
    pub state: State,
}

/// A resource used at a line of work.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Used {
    pub kind: ResourceKind,
    pub id: String,
    pub title: String,
}

/// A line of a run's work, with what was used at it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    /// Empty when something was used before the run said its first line.
    pub text: String,
    /// The run is at this line now.
    pub now: bool,
    pub used: Vec<Used>,
}

/// What a mission has to do with a resource, the strongest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Use {
    /// An open question asks the person's leave to use it.
    Asking,
    /// A run at work began to use it and has not ended that yet.
    Active,
    Used,
}

/// A resource of a mission: a memory, a skill, a connected app or tool.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Wire {
    /// None for a tool a question names only by its id.
    pub kind: Option<ResourceKind>,
    pub id: String,
    /// Empty when only a question names it: the view knows its resources by id.
    pub title: String,
    pub state: Use,
}

impl Wire {
    /// Whether this is the resource a view lists as `kind` and `id`.
    pub fn is(&self, kind: ResourceKind, id: &str) -> bool {
        self.id == id && self.kind.is_none_or(|own| own == kind)
    }
}

/// A mission as a card.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Card {
    pub standing: Standing,
    /// What its run does now: what holds it up when something does, else its last line of work. Empty before the
    /// first.
    pub step: String,
    /// The stages of its plan, when it has one.
    pub stages: Vec<Stage>,
    /// The lines of work of its last run.
    pub trail: Vec<Step>,
    /// The resources it has to do with, in the order they first came up.
    pub wires: Vec<Wire>,
    /// Words alone so far: no line of work, no plan and nothing used.
    pub talk: bool,
    /// The person may take its tab over now (`Intent::TakeOver`).
    pub can_take_over: bool,
    /// A run goes on, which the person may stop (`Intent::Stop`).
    pub can_stop: bool,
    /// Its run stopped for the person to act on the page: they continue when they are done (`Intent::Continue`).
    pub can_continue: bool,
}

/// `mission` as a card.
pub fn card(mission: &MissionSnapshot) -> Card {
    let standing = if mission.taken {
        Standing::Taken
    } else if !needs(mission).is_empty() {
        Standing::NeedsYou
    } else if mission.run.is_running() {
        Standing::Working
    } else {
        match &mission.ended {
            Some(Ending { how: How::Done, .. }) => Standing::Done,
            Some(Ending { how: How::Failed, .. }) => Standing::Failed,
            Some(Ending { how: How::Stopped, .. }) => Standing::Stopped,
            None => Standing::Idle,
        }
    };
    let trail = trail(mission);
    let step = mission
        .status
        .clone()
        .or_else(|| trail.iter().rev().find(|step| !step.text.is_empty()).map(|step| step.text.clone()))
        .unwrap_or_default();
    let stages = mission.plan.iter().flat_map(|plan| &plan.items);
    let worked = mission.lines.iter().any(|line| matches!(line, Line::Step { .. } | Line::Note { .. } | Line::Resource { .. } | Line::Draft { .. }));
    Card {
        standing,
        step,
        stages: stages.map(|item| Stage { title: item.title.clone(), state: item.state }).collect(),
        trail,
        wires: wires(mission),
        talk: !worked && mission.plan.is_none() && mission.resources.is_empty(),
        can_take_over: mission.can_take_over(),
        can_stop: mission.run.is_running(),
        can_continue: matches!(mission.run, RunState::Handoff { .. }),
    }
}

/// The lines of the run going on, or of the last one: each run ends with the line that says how long it took.
fn last_run(mission: &MissionSnapshot) -> &[Line] {
    let ends: Vec<usize> =
        mission.lines.iter().enumerate().filter(|(_, line)| matches!(line, Line::Took { .. })).map(|(at, _)| at).collect();
    let (start, end) = if mission.run.is_running() {
        (ends.last().map_or(0, |at| at + 1), mission.lines.len())
    } else {
        match ends.as_slice() {
            [] => (0, mission.lines.len()),
            [only] => (0, *only),
            [.., before, last] => (before + 1, *last),
        }
    };
    &mission.lines[start..end]
}

/// The lines of work of the last run, each with the skills, apps and tools used under it. What was used before the
/// first line waits for it; with no line at all it stands alone.
fn trail(mission: &MissionSnapshot) -> Vec<Step> {
    let mut steps: Vec<Step> = Vec::new();
    let mut early: Vec<Used> = Vec::new();
    for line in last_run(mission) {
        match line {
            Line::Step { text } | Line::Note { text, .. } => {
                steps.push(Step { text: text.clone(), now: false, used: std::mem::take(&mut early) });
            }
            Line::Resource { event } => {
                let used = Used { kind: event.kind, id: event.id.clone(), title: event.title.clone() };
                let under = steps.last_mut().map_or(&mut early, |step| &mut step.used);
                if !under.iter().any(|other| other.kind == used.kind && other.id == used.id) {
                    under.push(used);
                }
            }
            _ => {}
        }
    }
    if !early.is_empty() {
        steps.push(Step { text: String::new(), now: false, used: early });
    }
    if mission.run.is_running()
        && let Some(last) = steps.last_mut()
    {
        last.now = true;
    }
    steps
}

/// The resources of a mission. The last word on a resource says how it stands: begun and not ended in the run at
/// work, it is in use; an open question that asks leave for it comes before both.
fn wires(mission: &MissionSnapshot) -> Vec<Wire> {
    let mut wires: Vec<Wire> = Vec::new();
    let at_work = mission.run == RunState::Working && !mission.taken;
    let run = mission.resources.last().map(|event| event.run_id.as_str());
    for event in &mission.resources {
        let state = if at_work && begun(event) && Some(event.run_id.as_str()) == run { Use::Active } else { Use::Used };
        match wires.iter_mut().find(|wire| wire.kind == Some(event.kind) && wire.id == event.id) {
            Some(wire) => {
                wire.state = state;
                if !event.title.is_empty() {
                    wire.title.clone_from(&event.title);
                }
            }
            None => wires.push(Wire { kind: Some(event.kind), id: event.id.clone(), title: event.title.clone(), state }),
        }
    }
    for ask in mission.asks.iter().filter(|ask| ask.state == AskState::Open) {
        let detail = ask.question.vault.iter().map(|key| (Some(ResourceKind::Memory), MemoryUse::field_id(key)));
        let tools = ask.question.grants.iter().map(|id| (None, id.clone()));
        for (kind, id) in detail.chain(tools) {
            match wires.iter_mut().find(|wire| wire.id == id && (kind.is_none() || wire.kind == kind)) {
                Some(wire) => wire.state = Use::Asking,
                None => wires.push(Wire { kind, id, title: String::new(), state: Use::Asking }),
            }
        }
    }
    wires
}

fn begun(event: &ResourceEvent) -> bool {
    event.status == ResourceStatus::Started
}

/// What the agent's own line is about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mood {
    #[default]
    Idle,
    Working,
    /// A mission waits on the person.
    NeedsYou,
    /// The person holds a mission's tab, and its run waits.
    Waiting,
}

/// The agent's own line across its missions.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Voice {
    pub mood: Mood,
    /// The mission the line is about.
    pub mission: Option<String>,
    /// What that mission's run does now, when it works.
    pub step: String,
}

/// What the agent says of itself, given every mission of a view: a mission that waits on the person comes first
/// (the one that has waited longest), then a tab the person holds, then the run that moved last.
pub fn voice<'a>(missions: impl IntoIterator<Item = (&'a str, &'a MissionSnapshot)>) -> Voice {
    let cards: Vec<(&str, &MissionSnapshot, Card)> =
        missions.into_iter().map(|(id, mission)| (id, mission, card(mission))).collect();
    let of = |standing: Standing| cards.iter().filter(move |(_, _, card)| card.standing == standing);
    if let Some((id, ..)) = of(Standing::NeedsYou).min_by_key(|(_, mission, _)| mission.updated_ms) {
        return Voice { mood: Mood::NeedsYou, mission: Some((*id).to_owned()), step: String::new() };
    }
    if let Some((id, ..)) = of(Standing::Taken).min_by_key(|(_, mission, _)| mission.updated_ms) {
        return Voice { mood: Mood::Waiting, mission: Some((*id).to_owned()), step: String::new() };
    }
    match of(Standing::Working).max_by_key(|(_, mission, _)| mission.updated_ms) {
        Some((id, _, card)) => Voice { mood: Mood::Working, mission: Some((*id).to_owned()), step: card.step.clone() },
        None => Voice::default(),
    }
}
