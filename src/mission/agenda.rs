//! The person's day as the Today rail lists it (the app's docs/full-agent-harness.md §3.2, §4.6, §11.3): the
//! missions that wait for the person or work, and what the platform says comes up, each in its section and order.
//! The platform reads its own scheduled tasks and calendars and hands them in as plain items (`Feed`); the harness
//! merges them with the missions and orders them (`today`), so every view lists the day the same way. The items carry
//! the data alone: a view says them in its own words.

use std::borrow::Cow;

use serde::{Deserialize, Serialize};

use super::{
    board::{self, Need},
    protocol::{AskKind, FormState, Line, MissionSnapshot},
};

/// How far ahead Upcoming looks: the next two days.
pub const HORIZON_MS: u64 = 48 * 60 * 60 * 1000;
/// How many characters of a question, a step or a place an item keeps.
const DETAIL_CHARS: usize = 200;

/// A section of the rail, in the order the rail shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Section {
    /// What waits for the person: questions, approvals and handoffs, oldest first.
    NeedsYou,
    /// What works now, newest first.
    Running,
    /// What comes up in the next [`HORIZON_MS`]: calendar events and the next runs of scheduled tasks, by time.
    Upcoming,
    /// The reminders to come and those put off, the next first and the paused last (a reminder that came waits under
    /// Needs you).
    Reminders,
    /// Every scheduled task, the next to run first and the paused last.
    Routines,
}

/// What an item stands for, which says what the person can do with it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Source {
    /// A mission of the host.
    Mission { id: String },
    /// A scheduled task.
    Task { id: String },
    /// The run of a scheduled task that goes on.
    TaskRun { task: String, run: String },
    /// An action of a scheduled task's run that waits for the owner's yes.
    Approval { id: String, task: String },
    /// A calendar event.
    Event { id: String },
    /// A reminder: a scheduled item told to the person, which runs nothing.
    Reminder { id: String },
}

/// What an item is, for its icon and the words of its actions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Kind {
    /// A question the person answers in words or by picking an answer.
    Question,
    /// Leave for an action: allowed or not.
    Approval,
    /// A detail of the person's, which the vault may keep.
    Detail,
    /// A yes-or-no question about the person.
    Fact,
    /// The run stopped for the person's hand on the page.
    Handoff,
    /// The person took the run's tab over; the run waits until they give it back.
    TakenOver,
    /// A run that works.
    Working,
    /// The next run of a scheduled task.
    Scheduled,
    /// A calendar event.
    Event { all_day: bool },
    /// A scheduled task, with how its last run ended.
    Task { paused: bool, last: Option<LastHow> },
    /// A reminder: put off, or paused.
    Reminder { snoozed: bool, paused: bool },
}

/// One line of the rail.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub section: Section,
    pub source: Source,
    pub kind: Kind,
    pub title: String,
    /// The line under the title: the question, the step, the place, how a task repeats.
    pub detail: String,
    /// The moment the item is ordered by, in milliseconds since 1970: when it was asked, when the run began, when
    /// the event starts, when the task runs next.
    pub at_ms: Option<u64>,
    /// When an event ends.
    pub ends_ms: Option<u64>,
    /// How many more things wait in the same mission.
    pub more: usize,
}

impl Item {
    /// Names the item among the rail's: a task is in more than one section.
    pub fn key(&self) -> String {
        let section = match self.section {
            Section::NeedsYou => "needs",
            Section::Running => "running",
            Section::Upcoming => "upcoming",
            Section::Reminders => "reminders",
            Section::Routines => "routines",
        };
        let source = match &self.source {
            Source::Mission { id } => format!("mission:{id}"),
            Source::Task { id } => format!("task:{id}"),
            Source::TaskRun { run, .. } => format!("run:{run}"),
            Source::Approval { id, .. } => format!("approval:{id}"),
            Source::Event { id } => format!("event:{id}"),
            Source::Reminder { id } => format!("reminder:{id}"),
        };
        format!("{section}/{source}")
    }
}

/// What the platform says comes up: its scheduled tasks, what their runs wait for, and calendar events.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Feed {
    pub tasks: Vec<Task>,
    pub approvals: Vec<Approval>,
    pub events: Vec<Event>,
    pub reminders: Vec<Reminder>,
}

/// A reminder as the platform knows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reminder {
    pub id: String,
    /// What it reminds of.
    pub text: String,
    /// How it repeats, in the person's words.
    pub when: String,
    /// When it comes next; none for one that is paused or done.
    pub next_ms: Option<u64>,
    /// When it came, while it waits for the person.
    pub due_ms: Option<u64>,
    /// Until when the person put it off.
    pub snoozed_ms: Option<u64>,
    pub paused: bool,
}

/// A scheduled task as the platform knows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    pub title: String,
    /// How it repeats, in the person's words.
    pub when: String,
    /// When it runs next, in milliseconds since 1970; none for a task that is paused or done.
    pub next_ms: Option<u64>,
    pub paused: bool,
    /// Its run that goes on.
    pub running: Option<TaskRun>,
    /// How its last run that is over ended.
    pub last: Option<LastHow>,
}

/// The run of a scheduled task that goes on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskRun {
    pub run: String,
    pub since_ms: u64,
    /// Its last line of work.
    pub step: String,
}

/// How a scheduled task's run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LastHow {
    Done,
    Failed,
    Stopped,
    /// Its time came and it could not start.
    Missed,
}

/// An action of a scheduled task's run that waits for the owner's yes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Approval {
    pub id: String,
    pub task: String,
    /// The task's name.
    pub title: String,
    /// What the run wants to do.
    pub what: String,
    pub asked_ms: u64,
}

/// A calendar event.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    pub id: String,
    pub title: String,
    pub starts_ms: u64,
    pub ends_ms: u64,
    pub all_day: bool,
    pub place: String,
}

/// The day at `now_ms`: the host's `missions` (by id) and what the platform `feed`s, each in its section and order.
pub fn today<'a>(missions: impl IntoIterator<Item = (&'a str, &'a MissionSnapshot)>, feed: &Feed, now_ms: u64) -> Vec<Item> {
    let mut items: Vec<Item> = missions.into_iter().filter_map(|(id, mission)| of_mission(id, mission)).collect();
    for approval in &feed.approvals {
        items.push(Item {
            section: Section::NeedsYou,
            source: Source::Approval { id: approval.id.clone(), task: approval.task.clone() },
            kind: Kind::Approval,
            title: approval.title.clone(),
            detail: clip(&approval.what),
            at_ms: Some(approval.asked_ms),
            ends_ms: None,
            more: 0,
        });
    }
    for task in &feed.tasks {
        items.extend(of_task(task, now_ms));
    }
    items.extend(feed.reminders.iter().filter_map(of_reminder));
    for event in feed.events.iter().filter(|event| event.ends_ms > now_ms && event.starts_ms < now_ms + HORIZON_MS) {
        items.push(Item {
            section: Section::Upcoming,
            source: Source::Event { id: event.id.clone() },
            kind: Kind::Event { all_day: event.all_day },
            title: event.title.clone(),
            detail: clip(&event.place),
            at_ms: Some(event.starts_ms),
            ends_ms: Some(event.ends_ms),
            more: 0,
        });
    }
    items.sort_by(|a, b| a.section.cmp(&b.section).then_with(|| in_section(a, b)));
    items
}

/// What a mission is on the rail: what it waits for, oldest first; else its run that works; else nothing.
fn of_mission(id: &str, mission: &MissionSnapshot) -> Option<Item> {
    // What it waits on the person for is the board's list too (`board::needs`): one rule for the rail and the cards.
    let mut needs: Vec<(u64, Kind, Cow<'_, str>)> = board::needs(mission)
        .into_iter()
        .map(|need| match need {
            Need::Handoff(message) => (mission.updated_ms, Kind::Handoff, message.into()),
            Need::Part(piece) => (mission.updated_ms, Kind::Handoff, piece.said.as_str().into()),
            Need::Taken => (mission.updated_ms, Kind::TakenOver, "".into()),
            Need::Form(form) => {
                let kind = if form.state == FormState::ByHand { Kind::Handoff } else { Kind::Detail };
                (mission.updated_ms, kind, form.wants().into())
            }
            Need::Ask(ask) => {
                let kind = match &ask.kind {
                    AskKind::Permission | AskKind::ToolPermission => Kind::Approval,
                    AskKind::Detail { .. } | AskKind::Private => Kind::Detail,
                    AskKind::Reply => Kind::Question,
                };
                (known(ask.asked_ms, mission.updated_ms), kind, ask.question.text.as_str().into())
            }
            Need::Fact(fact) => (known(fact.asked_ms, mission.updated_ms), Kind::Fact, fact.question.as_str().into()),
        })
        .collect();
    let source = Source::Mission { id: id.to_owned() };
    let title = mission.title.clone();
    if let Some(oldest) = needs.iter().enumerate().min_by_key(|(index, need)| (need.0, *index)).map(|(index, _)| index) {
        let more = needs.len() - 1;
        let (at, kind, detail) = needs.swap_remove(oldest);
        return Some(Item {
            section: Section::NeedsYou,
            source,
            kind,
            title,
            detail: clip(&detail),
            at_ms: Some(at),
            ends_ms: None,
            more,
        });
    }
    if !mission.run.is_running() {
        return None;
    }
    let step = mission.lines.iter().rev().find_map(|line| match line {
        Line::Step { text } => Some(text.as_str()),
        _ => None,
    });
    Some(Item {
        section: Section::Running,
        source,
        kind: Kind::Working,
        title,
        detail: clip(mission.status.as_deref().or(step).unwrap_or_default()),
        at_ms: Some(mission.started_at_ms.unwrap_or(mission.updated_ms)),
        ends_ms: None,
        more: 0,
    })
}

/// What a scheduled task is on the rail: its run that goes on, its next run when that comes within the horizon,
/// and the task itself under Routines.
fn of_task(task: &Task, now_ms: u64) -> Vec<Item> {
    let item = |section, source, kind, detail: &str, at_ms| Item {
        section,
        source,
        kind,
        title: task.title.clone(),
        detail: clip(detail),
        at_ms,
        ends_ms: None,
        more: 0,
    };
    let mut items = Vec::new();
    if let Some(run) = &task.running {
        let source = Source::TaskRun { task: task.id.clone(), run: run.run.clone() };
        items.push(item(Section::Running, source, Kind::Working, &run.step, Some(run.since_ms)));
    }
    if let Some(next) = task.next_ms.filter(|next| *next < now_ms + HORIZON_MS && !task.paused) {
        items.push(item(Section::Upcoming, Source::Task { id: task.id.clone() }, Kind::Scheduled, &task.when, Some(next)));
    }
    let kind = Kind::Task { paused: task.paused, last: task.last };
    let next = task.next_ms.filter(|_| !task.paused);
    items.push(item(Section::Routines, Source::Task { id: task.id.clone() }, kind, &task.when, next));
    items
}

/// What a reminder is on the rail: one that came waits for the person; one to come, or put off, is under Reminders;
/// one that is done is not on it.
fn of_reminder(reminder: &Reminder) -> Option<Item> {
    let (section, at_ms) = match (reminder.due_ms, reminder.snoozed_ms) {
        (Some(due), _) => (Section::NeedsYou, Some(due)),
        (None, Some(until)) => (Section::Reminders, Some(until)),
        (None, None) if reminder.paused => (Section::Reminders, None),
        (None, None) => (Section::Reminders, Some(reminder.next_ms?)),
    };
    Some(Item {
        section,
        source: Source::Reminder { id: reminder.id.clone() },
        kind: Kind::Reminder { snoozed: reminder.snoozed_ms.is_some() && reminder.due_ms.is_none(), paused: reminder.paused },
        title: clip(&reminder.text),
        detail: clip(&reminder.when),
        at_ms,
        ends_ms: None,
        more: 0,
    })
}

/// The order within a section: what waits longest and what comes first on top, the newest work on top, and the
/// tasks that run next on top with the paused ones last.
fn in_section(a: &Item, b: &Item) -> std::cmp::Ordering {
    let by_title = || a.title.to_lowercase().cmp(&b.title.to_lowercase());
    match a.section {
        Section::Running => b.at_ms.cmp(&a.at_ms).then_with(by_title),
        Section::NeedsYou | Section::Upcoming | Section::Reminders | Section::Routines => {
            // Those with no moment go last.
            let at = |item: &Item| item.at_ms.map_or((1, 0), |at| (0, at));
            at(a).cmp(&at(b)).then_with(by_title)
        }
    }
}

/// A moment the mission kept, or `otherwise` in a mission kept before it kept that moment.
fn known(at_ms: u64, otherwise: u64) -> u64 {
    if at_ms == 0 { otherwise } else { at_ms }
}

/// A line of at most [`DETAIL_CHARS`] characters, with a mark when there is more.
fn clip(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut letters = line.chars();
    let mut clipped: String = letters.by_ref().take(DETAIL_CHARS).collect();
    if letters.next().is_some() {
        clipped.push('…');
    }
    clipped
}
