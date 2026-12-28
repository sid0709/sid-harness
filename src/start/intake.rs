//! Turning a request in plain words into the sheet a run works from, before the run starts.
//!
//! A task file names where to start and what "done" looks like; a person typing in chat names
//! neither. Without them the run begins on whatever page the browser shows and, with no address
//! to go to, stays there. So the driving model is asked once, with no screenshot, to read the
//! request as a careful assistant would: the site it means, what the screen will show when it
//! is done, how to go about it and what to watch out for, what the request itself permits among
//! the actions that cannot be taken back, and how hard to push. The goal stays in the person's
//! own words; the sheet only fills in what the task was not given.
//!
//! The requirements are the request taken apart, in its own words: each condition the result must
//! meet, the means the request names, and what the person gets. They are written from the request
//! alone, never from a guess at the site, and the end of the run is read against each of them
//! (`gate::hold_done`), so that a part of the request is neither dropped nor added before the site
//! is seen. The approach is where the thinking happens before the run: a few lines, written as
//! conditions on the screen, that meet the requirements, while invented addresses and button
//! names would mislead the model, so the sheet is asked for the one and told to leave out the
//! other.


use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::{Value, json};

use crate::model::parse_json;
use crate::ports::{Error, ErrorKind, Message, Model, ModelRequest, Role, Usage};
use crate::profile::Profile;
use crate::prompt::render;
use crate::skill::Skill;
use crate::task::{Allowance, Autonomy, By, Irreversible, Milestone, Persistence, Task};
use crate::thread::Carried;
use crate::tools::Tool;

const INTAKE_TEMPLATE: &str = concat!(include_str!("../llm/prompts/shared/sid.md"), include_str!("prompts/intake.md"));

/// What the model read from the request.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sheet {
    pub start_url: Option<String>,
    pub done_when: String,
    /// What the request asks for, one requirement a line, in its own words.
    pub requirements: Vec<String>,
    /// How to go about the task, in a few conditional lines, and what to watch out for.
    pub approach: Vec<String>,
    pub watch_out: Vec<String>,
    /// The skills that do what the request needs on a service with no page of it, by name (`skills.rs`).
    pub skills: Vec<String>,
    /// The stages of the task when what one finds decides the next (`docs/milestones-plan.md`); empty for most tasks.
    pub milestones: Vec<Milestone>,
    pub allowances: BTreeMap<Irreversible, Allowance>,
    pub relentless: bool,
    /// Whether the request asks to be shown the page, so that the end must have it on the screen.
    pub show_screen: bool,
    /// Whether the request asks to write something (create, add, change) with the connected tools: the person is asked once, at the
    /// start, to allow it (`Task::writes_with`).
    pub writes: bool,
    /// Whether the run starts on the page the person has open, as it is (`understand_in_view`): `start_url` is that page, which is
    /// not opened again, and no other page takes its place.
    pub stays: bool,
    /// One line for the person: what will be done and where.
    pub summary: String,
    pub usage: Usage,
}

#[derive(Deserialize)]
struct RawSheet {
    #[serde(default)]
    start_url: Option<String>,
    #[serde(default)]
    done_when: String,
    #[serde(default)]
    requirements: Vec<String>,
    #[serde(default)]
    approach: Vec<String>,
    #[serde(default)]
    watch_out: Vec<String>,
    #[serde(default)]
    skills: Vec<String>,
    #[serde(default)]
    milestones: Vec<RawMilestone>,
    #[serde(default)]
    allow: BTreeMap<String, String>,
    #[serde(default)]
    relentless: bool,
    #[serde(default)]
    show_screen: bool,
    #[serde(default)]
    writes_with_tools: bool,
    #[serde(default)]
    summary: String,
}

#[derive(Deserialize)]
struct RawMilestone {
    #[serde(default)]
    title: String,
    #[serde(default)]
    done_when: String,
    #[serde(default)]
    by: String,
}

/// Asks the model for the sheet of a request. `site_notes` is what earlier runs learned: of the
/// site the task names, or, when it names none, of the sites the request is about, each under
/// a line with its name and a colon: the sheet starts on the page that answered a request like
/// it before. `conversation` is what was said and done earlier in the chat (`thread.rs`), empty for
/// a first request: the request may point back to it. `in_force` is what the person allowed for the
/// task a request goes on with (the answer to a question the agent stopped to ask): a kind the
/// sheet says "keep" for is read as that, so that a task given its permissions in its first
/// message does not lose them in the second.
pub fn understand(model: &dyn Model, request: &str, profile: &Profile, site_notes: &[String], conversation: &str, in_force: &BTreeMap<Irreversible, Allowance>) -> Result<Sheet, Error> {
    understand_in(model, request, profile, site_notes, conversation, in_force, Autonomy::Ask)
}

/// The same, for a task in the given mode: in auto mode the sheet is told that the person handed
/// over every decision, so it writes "auto" for each kind the request does not rule out.
pub fn understand_in(
    model: &dyn Model,
    request: &str,
    profile: &Profile,
    site_notes: &[String],
    conversation: &str,
    in_force: &BTreeMap<Irreversible, Allowance>,
    autonomy: Autonomy,
) -> Result<Sheet, Error> {
    understand_in_language(model, request, profile, site_notes, conversation, in_force, autonomy, "")
}

/// The same, with the words for the person (the summary, the milestones' titles) in the language they chose (`language`, a
/// name such as "French"), or, with none, in the one they wrote in.
#[allow(clippy::too_many_arguments)]
pub fn understand_in_language(
    model: &dyn Model,
    request: &str,
    profile: &Profile,
    site_notes: &[String],
    conversation: &str,
    in_force: &BTreeMap<Irreversible, Allowance>,
    autonomy: Autonomy,
    language: &str,
) -> Result<Sheet, Error> {
    understand_with_tools(model, request, profile, site_notes, conversation, in_force, autonomy, language, &[])
}

/// The same, told which tools the run will have. A tool that reaches the site the request names gives what the site's pages
/// give with no page opened, so the sheet starts nowhere (`start_url` null) for what such a tool covers, unless the request
/// names a way to go that the tool does not follow (a menu, a sidebar, a row to open).
#[allow(clippy::too_many_arguments)]
pub fn understand_with_tools(model: &dyn Model, request: &str, profile: &Profile, site_notes: &[String], conversation: &str, in_force: &BTreeMap<Irreversible, Allowance>, autonomy: Autonomy, language: &str, tools: &[Tool]) -> Result<Sheet, Error> {
    understand_in_view(model, request, profile, site_notes, conversation, in_force, autonomy, language, tools, &[], None)
}

/// The same, told the page the person has open as they ask (`page`: its address and title). When the request is about that page
/// or its site, or says not to open the site, the sheet starts on it as it is (`Sheet::stays`).
#[allow(clippy::too_many_arguments)]
pub fn understand_in_view(
    model: &dyn Model,
    request: &str,
    profile: &Profile,
    site_notes: &[String],
    conversation: &str,
    in_force: &BTreeMap<Irreversible, Allowance>,
    autonomy: Autonomy,
    language: &str,
    tools: &[Tool],
    skills: &[Skill],
    page: Option<(&str, &str)>,
) -> Result<Sheet, Error> {
    let mut values: BTreeMap<&str, String> = BTreeMap::new();
    let offered = skills::on_services(skills);
    values.insert("skills", offered.iter().map(|skill| skill.line()).collect::<Vec<_>>().join("\n"));
    let (own, connected): (Vec<Tool>, Vec<Tool>) = tools.iter().cloned().partition(crate::work::own);
    values.insert("tools", tools_text(&connected));
    values.insert("abilities", crate::work::abilities(&own));
    if let Some((address, title)) = page {
        values.insert("in_view", in_view::text(address, title));
    }
    values.insert("request", request.trim().to_string());
    if autonomy == Autonomy::Auto {
        values.insert("auto", "1".to_string());
    }
    values.insert("conversation", conversation.trim().to_string());
    values.insert("profile", profile.facts.trim().to_string());
    values.insert("site_notes", notes_text(site_notes));
    // The sheet is written before the site is seen: it is told the day, so that a date in the request that has passed is
    // known as one.
    values.insert("today", crate::prompt::today().unwrap_or_default());
    let mut text = render(INTAKE_TEMPLATE, &values);
    if !language.trim().is_empty() {
        text = text.replace("in the language they wrote in", &format!("in {}", language.trim()));
    }
    let request = ModelRequest {
        messages: vec![Message { role: Role::User, text, ..Default::default() }],
        schema_name: "task_sheet".to_string(),
        schema: schema(!conversation.trim().is_empty(), &offered.iter().map(|skill| skill.name.as_str()).collect::<Vec<_>>()),
    };
    let response = model.complete(request.clone())?;
    let mut usage = response.usage;
    // A sheet that cannot be read ends the run before it starts, and the sheet is longer with the milestones: the model is
    // shown what it wrote and why it could not be read, once.
    let raw: RawSheet = match parse_json(&response.content) {
        Ok(raw) => raw,
        Err(why) => {
            let mut again = request;
            again.messages.push(Message { role: Role::Assistant, text: response.content.clone(), ..Default::default() });
            again.messages.push(Message { role: Role::User, text: format!("That could not be read as the sheet ({why}). Write the sheet again, as the JSON object only."), ..Default::default() });
            let repaired = model.complete(again)?;
            usage.add(repaired.usage);
            parse_json(&repaired.content).map_err(|why| Error::new(ErrorKind::Server, format!("the task sheet could not be read: {why}")))?
        }
    };
    let start_url = raw.start_url.map(|u| u.trim().to_string()).filter(|u| is_address(u));
    let stays = page.zip(start_url.as_deref()).is_some_and(|((address, _), start)| in_view::starts_on(address, start));
    Ok(Sheet {
        start_url,
        stays,
        done_when: raw.done_when.trim().to_string(),
        requirements: lines(raw.requirements, MAX_REQUIREMENTS),
        approach: lines(raw.approach, MAX_APPROACH_LINES),
        watch_out: lines(raw.watch_out, MAX_WATCH_OUT_LINES),
        skills: skills::chosen(raw.skills, &offered),
        milestones: milestones(raw.milestones),
        allowances: raw.allow.iter().filter_map(|(kind, allowance)| Some((kind_of(kind)?, allowance_of(allowance, kind_of(kind)?, in_force)?))).collect(),
        relentless: raw.relentless,
        show_screen: raw.show_screen,
        writes: raw.writes_with_tools,
        summary: raw.summary.trim().to_string(),
        usage,
    })
}

/// The most stages a plan keeps, and the most characters of a stage's title.
const MAX_MILESTONES: usize = 5;
const MAX_TITLE_CHARS: usize = 80;

/// The stages as a run can take them: trimmed, the empty ones dropped; a stage of the apps only after the last stage of
/// the browser (what the apps read never reaches the browser run, which has its own way to a code sent by mail); at most
/// five; and none at all when fewer than two are left, since one stage is the task itself.
fn milestones(raw: Vec<RawMilestone>) -> Vec<Milestone> {
    let stages: Vec<Milestone> = raw
        .into_iter()
        .map(|raw| Milestone {
            title: crate::model::clip_text(raw.title.trim(), MAX_TITLE_CHARS),
            done_when: crate::model::clip_text(raw.done_when.trim(), MAX_LINE_CHARS),
            by: if raw.by.trim() == "apps" { By::Apps } else { By::Browser },
        })
        .filter(|stage| !stage.title.is_empty() && !stage.done_when.is_empty())
        .collect();
    let Some(last_browser) = stages.iter().rposition(|stage| stage.by == By::Browser) else { return Vec::new() };
    let kept: Vec<Milestone> = stages.into_iter().enumerate().filter(|(at, stage)| stage.by == By::Browser || *at > last_browser).map(|(_, stage)| stage).take(MAX_MILESTONES).collect();
    if kept.len() < 2 { Vec::new() } else { kept }
}

/// The most tools the sheet is told of, and the most characters of what each one does.
const MAX_TOOLS_TOLD: usize = 12;
const MAX_TOOL_CHARS: usize = 160;

/// The tools as the sheet's prompt lists them: a line each, with the first sentence of what it does (never its input schema).
pub(super) fn tools_text(tools: &[Tool]) -> String {
    let mut lines: Vec<String> = tools
        .iter()
        .take(MAX_TOOLS_TOLD)
        .map(|tool| {
            let does = tool.description.split(" Input schema:").next().unwrap_or_default().trim();
            let first = does.split_inclusive(['.', '!', '?']).next().unwrap_or(does).trim();
            format!("- {}: {}", tool.title.trim(), crate::model::clip_text(first, MAX_TOOL_CHARS))
        })
        .collect();
    if tools.len() > MAX_TOOLS_TOLD {
        lines.push(format!("- and {} more tools", tools.len() - MAX_TOOLS_TOLD));
    }
    lines.join("\n")
}

/// The notes as the sheet's prompt lists them: a site's name as a heading line, its notes as
/// bullets under it; a list of one site's notes, with no heading, as bullets.
fn notes_text(site_notes: &[String]) -> String {
    site_notes
        .iter()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let text = line.trim();
            let heading = !line.starts_with(' ') && text.ends_with(':') && !text.contains(' ');
            if heading { text.to_string() } else { format!("- {text}") }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Fills in what the task was not given: a start address, what "done" looks like, the
/// allowances of kinds not set, and the persistence. What the task already has stays.
pub fn apply(sheet: &Sheet, task: &mut Task) {
    // The tools that reach the site the request is about: the run's way in to it, so that it does not begin on the site.
    let way_in = tools_first(&tools_reaching(task, sheet.start_url.as_deref()));
    let skills_way_in = skills::way_in(task, sheet.start_url.as_deref(), &skills::needed(task, &sheet.skills));
    // A site a skill stands in for is worked on through the skill: the sheet's steps and stages are its pages', so the run gets the way in alone, as on the tool route (`apply_checks`).
    let by_skill = by_skill(sheet, task);
    if let Some(way) = &skills_way_in {
        task.skills_first.clone_from(&way.names);
    }
    if task.start_url.is_none() {
        // A site a connected tool reaches is not where a run begins: the tool finds, reads and writes what its pages hold, and
        // opening a page first is the slow way to the same end (`Tool::reaches`). The run may still go there for what no tool does.
        // Nor is a page a skill the person turned on reads with no tab (`skills.rs`).
        task.start_url = sheet.start_url.clone().filter(|url| !task.tools.iter().any(|tool| tool.reaches_site(url)) && skills::standing_for(task, url).is_empty());
    }
    if task.done_when.trim().is_empty() {
        task.done_when = sheet.done_when.clone();
    }
    if task.requirements.is_empty() {
        task.requirements = sheet.requirements.clone();
    }
    if task.approach.is_empty() {
        task.approach = if by_skill { Vec::new() } else { sheet.approach.clone() };
        // The way in is told first, whatever the sheet's own lines lay out: a line the model reads first is the one it follows.
        for line in [way_in, skills_way_in.map(|way| way.line)].into_iter().flatten() {
            task.approach.insert(0, line);
        }
    }
    if task.watch_out.is_empty() {
        task.watch_out = sheet.watch_out.clone();
    }
    if task.milestones.is_empty() && !by_skill {
        task.milestones = sheet.milestones.clone();
    }
    for (kind, allowance) in &sheet.allowances {
        task.allowances.entry(*kind).or_insert(*allowance);
    }
    if sheet.relentless && task.persistence.stop_for == Persistence::default().stop_for {
        let steps = task.persistence.max_steps;
        task.persistence = Persistence::relentless();
        task.persistence.max_steps = steps;
    }
    if sheet.show_screen {
        task.show_screen = true;
    }
    set_writes_with(sheet, task);
}

/// Whether a skill the person turned on works on the site the request is about with no page (`skills.rs`), or on the service it needs,
/// where the sheet did not know that: such a run is given no page to begin on, and none is opened for it that a web search found.
pub fn by_skill(sheet: &Sheet, task: &Task) -> bool {
    skills::missed(task, &sheet.skills) || skills::way_in(task, sheet.start_url.as_deref(), &[]).is_some_and(|way| way.whole)
}

/// The tools the request is to write with: when it asks to write, those that reach the site it is about (`Task::writes_with`).
fn set_writes_with(sheet: &Sheet, task: &mut Task) {
    if sheet.writes && task.writes_with.is_empty() {
        task.writes_with = tools_reaching(task, sheet.start_url.as_deref()).iter().map(|tool| tool.id.clone()).collect();
    }
}

/// Fills in what the end of a run is checked against (when it is done, what the request asks for, what to watch out for) and nothing of how the run
/// goes about it but the way in the tools give: for a run that works by connected tools, whose way the steps the request lays out are not (`apply` would hand it the steps of
/// the page, and a place to start). A run on that route had no list of what the request asks for, and ended with a record page that left out the
/// closing line, the result page under it and the final address the request listed. What the task already has stays.
pub fn apply_checks(sheet: &Sheet, task: &mut Task) {
    if task.done_when.trim().is_empty() {
        task.done_when = sheet.done_when.clone();
    }
    if task.requirements.is_empty() {
        task.requirements = sheet.requirements.clone();
    }
    if task.watch_out.is_empty() {
        task.watch_out = sheet.watch_out.clone();
    }
    // The one line of approach such a run takes from it: the tools that reach the site the request is about, told before the first step, so
    // that the run does not begin by opening the site (it tried, with the tools listed in its prompt, and was held back).
    if task.approach.is_empty()
        && let Some(line) = tools_first(&tools_reaching(task, sheet.start_url.as_deref()))
    {
        task.approach.push(line);
    }
    set_writes_with(sheet, task);
}

/// The tools whose sites the request is about: the site the sheet starts on, or one the request's own words name (the first
/// label of its domain: `example` for `example.com`).
fn tools_reaching<'a>(task: &'a Task, start: Option<&str>) -> Vec<&'a Tool> {
    let goal = task.goal.to_lowercase();
    task.tools
        .iter()
        .filter(|tool| {
            start.is_some_and(|url| tool.reaches_site(url))
                || tool.reaches.iter().any(|site| site.split('.').next().is_some_and(|name| name.len() > 2 && goal.contains(&name.to_lowercase())))
        })
        .collect()
}

/// The line of the approach that says to use the tools of a site rather than its pages. It names the tools and the sites; nothing
/// of it is written for one site.
fn tools_first(tools: &[&Tool]) -> Option<String> {
    if tools.is_empty() {
        return None;
    }
    let mut sites: Vec<&str> = tools.iter().flat_map(|tool| tool.reaches.iter().map(String::as_str)).collect();
    sites.sort_unstable();
    sites.dedup();
    let titles: Vec<&str> = tools.iter().map(|tool| tool.title.trim()).collect();
    Some(format!(
        "Use the connected tools ({}) for what {} holds: each finds, reads or writes it in one step, so open, expand or click through none of its pages for what they give, whatever way into it the request lays out; go to a page of it only for what the tools cannot do, or when a tool fails and its answer names nothing to change: the pages are the way then, slower and as sure.",
        titles.join(", "),
        sites.join(" and ")
    ))
}

/// What a run leaves the follow-up of its task (`thread::Carried`): what the request was understood
/// to be, when it is done, and what the person allowed for it.
pub fn carried(task: &Task, summary: &str) -> Carried {
    let allow = task.allowances.iter().filter_map(|(kind, allowance)| Some((written(kind)?, written(allowance)?))).collect();
    Carried { summary: summary.trim().to_string(), done_when: task.done_when.trim().to_string(), allow }
}

/// The name a kind or an allowance is written by in a task file.
fn written<T: serde::Serialize>(value: &T) -> Option<String> {
    serde_json::to_value(value).ok()?.as_str().map(str::to_string)
}

/// What the person allowed, as the thread kept it: the allowances a sheet of the follow-up reads
/// "keep" as.
pub fn in_force(carried: &Carried) -> BTreeMap<Irreversible, Allowance> {
    carried.allow.iter().filter_map(|(kind, allowance)| Some((kind_of(kind)?, allowance_of(allowance, kind_of(kind)?, &BTreeMap::new())?))).collect()
}

/// Whether a task needs the sheet: it was given no address, no "done", or no approach.
pub fn needed(task: &Task) -> bool {
    task.start_url.is_none() || task.done_when.trim().is_empty() || task.approach.is_empty()
}

/// The most lines of approach, and of things to watch out for, the sheet keeps: a model with no
/// reasoning of its own follows the first few rules best.
const MAX_APPROACH_LINES: usize = 6;
const MAX_WATCH_OUT_LINES: usize = 4;
/// The most requirements the sheet keeps: each is one question to the checker at the end of the run.
const MAX_REQUIREMENTS: usize = 10;
/// The most characters one such line keeps.
const MAX_LINE_CHARS: usize = crate::TEXT_CHARS;

/// The lines trimmed, the empty ones dropped, each cut to a sentence or two, at most `max`.
fn lines(raw: Vec<String>, max: usize) -> Vec<String> {
    raw.iter().map(|line| line.trim()).filter(|line| !line.is_empty()).map(|line| crate::model::clip_text(line, MAX_LINE_CHARS)).take(max).collect()
}

fn is_address(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

fn kind_of(name: &str) -> Option<Irreversible> {
    Some(match name.trim() {
        "send" => Irreversible::Send,
        "pay" => Irreversible::Pay,
        "post" => Irreversible::Post,
        "delete" => Irreversible::Delete,
        "create_account" => Irreversible::CreateAccount,
        "attest" => Irreversible::Attest,
        _ => return None,
    })
}

/// What the sheet says of one kind. "keep" is what was allowed before for it, else asking first.
fn allowance_of(name: &str, kind: Irreversible, in_force: &BTreeMap<Irreversible, Allowance>) -> Option<Allowance> {
    Some(match name.trim() {
        "auto" => Allowance::Auto,
        "ask" => Allowance::Ask,
        "never" => Allowance::Never,
        "keep" => in_force.get(&kind).copied().unwrap_or(Allowance::Ask),
        _ => return None,
    })
}

/// The strict schema of the sheet. A request that has a conversation behind it may say "keep" of
/// what the person allowed before; one with `skills` to choose from names those it needs.
pub(crate) fn schema(conversation: bool, skills: &[&str]) -> Value {
    let allowance = if conversation { json!({"type": "string", "enum": ["auto", "ask", "never", "keep"]}) } else { json!({"type": "string", "enum": ["auto", "ask", "never"]}) };
    let mut sheet = json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["start_url", "done_when", "requirements", "approach", "watch_out", "allow", "relentless", "show_screen", "writes_with_tools", "milestones", "summary"],
        "properties": {
            "start_url": {"type": ["string", "null"]},
            "done_when": {"type": "string"},
            "requirements": {"type": "array", "items": {"type": "string"}},
            "approach": {"type": "array", "items": {"type": "string"}},
            "watch_out": {"type": "array", "items": {"type": "string"}},
            "milestones": {
                "type": "array",
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["title", "done_when", "by"],
                    "properties": {"title": {"type": "string"}, "done_when": {"type": "string"}, "by": {"type": "string", "enum": ["browser", "apps"]}}
                }
            },
            "allow": {
                "type": "object",
                "additionalProperties": false,
                "required": ["send", "pay", "post", "delete", "create_account", "attest"],
                "properties": {
                    "send": allowance, "pay": allowance, "post": allowance, "delete": allowance, "create_account": allowance, "attest": allowance
                }
            },
            "relentless": {"type": "boolean"},
            "show_screen": {"type": "boolean"},
            "writes_with_tools": {"type": "boolean"},
            "summary": {"type": "string"}
        }
    });
    if !skills.is_empty() {
        sheet["properties"]["skills"] = json!({"type": "array", "items": {"type": "string", "enum": skills}});
        if let Some(required) = sheet["required"].as_array_mut() {
            required.push(json!("skills"));
        }
    }
    sheet
}

pub(super) mod in_view;
pub(crate) mod skills;
#[cfg(test)]
mod tests;
