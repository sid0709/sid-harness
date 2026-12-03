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
use crate::task::{Allowance, Autonomy, By, Irreversible, Milestone, Persistence, Task};
use crate::thread::Carried;

const INTAKE_TEMPLATE: &str = include_str!("prompts/intake.md");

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
    /// The stages of the task when what one finds decides the next (`docs/milestones-plan.md`); empty for most tasks.
    pub milestones: Vec<Milestone>,
    pub allowances: BTreeMap<Irreversible, Allowance>,
    pub relentless: bool,
    /// Whether the request asks to be shown the page, so that the end must have it on the screen.
    pub show_screen: bool,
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
    milestones: Vec<RawMilestone>,
    #[serde(default)]
    allow: BTreeMap<String, String>,
    #[serde(default)]
    relentless: bool,
    #[serde(default)]
    show_screen: bool,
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
/// name such as "Korean"), or, with none, in the one they wrote in.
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
    let mut values: BTreeMap<&str, String> = BTreeMap::new();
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
        messages: vec![Message { role: Role::User, text, images: vec![], cache: false }],
        schema_name: "task_sheet".to_string(),
        schema: schema(!conversation.trim().is_empty()),
    };
    let response = model.complete(request.clone())?;
    let mut usage = response.usage;
    // A sheet that cannot be read ends the run before it starts, and the sheet is longer with the milestones: the model is
    // shown what it wrote and why it could not be read, once.
    let raw: RawSheet = match parse_json(&response.content) {
        Ok(raw) => raw,
        Err(why) => {
            let mut again = request;
            again.messages.push(Message { role: Role::Assistant, text: response.content.clone(), images: vec![], cache: false });
            again.messages.push(Message { role: Role::User, text: format!("That could not be read as the sheet ({why}). Write the sheet again, as the JSON object only."), images: vec![], cache: false });
            let repaired = model.complete(again)?;
            usage.add(repaired.usage);
            parse_json(&repaired.content).map_err(|why| Error::new(ErrorKind::Server, format!("the task sheet could not be read: {why}")))?
        }
    };
    Ok(Sheet {
        start_url: raw.start_url.map(|u| u.trim().to_string()).filter(|u| is_address(u)),
        done_when: raw.done_when.trim().to_string(),
        requirements: lines(raw.requirements, MAX_REQUIREMENTS),
        approach: lines(raw.approach, MAX_APPROACH_LINES),
        watch_out: lines(raw.watch_out, MAX_WATCH_OUT_LINES),
        milestones: milestones(raw.milestones),
        allowances: raw.allow.iter().filter_map(|(kind, allowance)| Some((kind_of(kind)?, allowance_of(allowance, kind_of(kind)?, in_force)?))).collect(),
        relentless: raw.relentless,
        show_screen: raw.show_screen,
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
    if task.start_url.is_none() {
        task.start_url = sheet.start_url.clone();
    }
    if task.done_when.trim().is_empty() {
        task.done_when = sheet.done_when.clone();
    }
    if task.requirements.is_empty() {
        task.requirements = sheet.requirements.clone();
    }
    if task.approach.is_empty() {
        task.approach = sheet.approach.clone();
    }
    if task.watch_out.is_empty() {
        task.watch_out = sheet.watch_out.clone();
    }
    if task.milestones.is_empty() {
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
const MAX_LINE_CHARS: usize = 240;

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
/// what the person allowed before.
fn schema(conversation: bool) -> Value {
    let allowance = if conversation { json!({"type": "string", "enum": ["auto", "ask", "never", "keep"]}) } else { json!({"type": "string", "enum": ["auto", "ask", "never"]}) };
    json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["start_url", "done_when", "requirements", "approach", "watch_out", "allow", "relentless", "show_screen", "milestones", "summary"],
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
            "summary": {"type": "string"}
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::ModelResponse;

    #[test]
    fn a_request_with_no_conversation_is_read_with_the_prompt_it_always_had() {
        let mut values: BTreeMap<&str, String> = BTreeMap::new();
        values.insert("request", "Find the opening hours of the town library".to_string());
        values.insert("profile", "Name: B.".to_string());
        values.insert("site_notes", notes_text(&["library.example:".to_string(), "  The hours are on /visit/hours.html.".to_string()]));
        assert!(render(INTAKE_TEMPLATE, &values) == include_str!("fixtures/prompt-intake.txt"));
        // With a conversation, it is told before the request.
        values.insert("conversation", "Person: read my mail".to_string());
        let told = render(INTAKE_TEMPLATE, &values);
        assert!(told.find("# The conversation so far").unwrap() < told.find("# The request").unwrap() && told.contains("Person: read my mail"));
    }

    #[test]
    fn a_request_that_goes_on_with_a_page_is_told_that_the_page_is_open_and_that_no_address_opens_it_again() {
        let mut values: BTreeMap<&str, String> = BTreeMap::new();
        values.insert("request", "Please click submit button.".to_string());
        let alone = render(INTAKE_TEMPLATE, &values);
        assert!(!alone.contains("still open") && !alone.contains("clears what was typed"), "a request with no conversation is told nothing of it");
        values.insert("conversation", "Person said: \"https://jobs.test/apply Apply with this link\" -> handled by the act route".to_string());
        let told = render(INTAKE_TEMPLATE, &values);
        let rule = told.find("that page is still open in the browser: \"start_url\" is null").expect("the rule");
        // It is part of what is said of the conversation: after the record, before the request.
        assert!(told.find("jobs.test/apply").unwrap() < rule && rule < told.find("# The request").unwrap());
        assert!(told.contains("clears what was typed on it") && told.contains("Give an address only when the request itself names another site or page."));
    }

    #[test]
    fn an_answer_to_what_the_agent_asked_is_told_to_belong_to_the_task_that_was_being_done() {
        let mut values: BTreeMap<&str, String> = BTreeMap::new();
        values.insert("request", "Yes, click Create Account".to_string());
        let alone = render(INTAKE_TEMPLATE, &values);
        assert!(!alone.contains("waiting for the person's answer"), "a request with no conversation is told nothing of it");
        values.insert("conversation", "- Person said: \"apply with this link\" -> handled by the act route\nThe agent stopped there, waiting for the person's answer to: \"May I create an account?\".".to_string());
        let told = render(INTAKE_TEMPLATE, &values);
        let rule = told.find("the task is still the one that was being done").expect("the rule");
        assert!(told.find("waiting for the person's answer to: \"May I create an account?\"").unwrap() < rule && rule < told.find("# The request").unwrap());
        assert!(told.contains("Never make the answer itself the whole task"));
        assert!(told.contains("write \"keep\" in \"allow\"") && !alone.contains("keep"), "only a request with a conversation is told of keeping what was allowed");
    }

    #[test]
    fn in_auto_mode_the_sheet_is_told_the_agent_answers_every_question_itself() {
        let mut values: BTreeMap<&str, String> = BTreeMap::new();
        values.insert("request", "Apply for the job".to_string());
        let ask = render(INTAKE_TEMPLATE, &values);
        assert!(!ask.contains("In auto mode") && !ask.contains("The person works in auto mode"), "{ask}");
        values.insert("auto", "1".to_string());
        let auto = render(INTAKE_TEMPLATE, &values);
        assert!(auto.contains("The person works in auto mode and has handed over every decision"), "{auto}");
        assert!(auto.contains("In auto mode the agent answers every question itself") && auto.contains("most favorable to what the person is trying to do"), "{auto}");
        assert!(!auto.contains("{{"), "{auto}");
    }

    #[test]
    fn what_the_person_allowed_before_is_kept_when_the_answer_says_nothing_new() {
        let model = Fixed(r#"{"start_url":null,"done_when":"draw a flowchart","approach":[],"watch_out":[],"allow":{"send":"keep","pay":"keep","post":"ask","delete":"never","create_account":"keep"},"relentless":false,"show_screen":false,"summary":"draw a flowchart"}"#);
        let in_force: BTreeMap<Irreversible, Allowance> = [(Irreversible::Send, Allowance::Auto), (Irreversible::CreateAccount, Allowance::Auto)].into();
        let sheet = understand(&model, "draw a flowchart", &Profile::new(""), &[], "- Person said: \"draw it and send it\"", &in_force).unwrap();
        assert_eq!(sheet.allowances.get(&Irreversible::Send), Some(&Allowance::Auto));
        assert_eq!(sheet.allowances.get(&Irreversible::CreateAccount), Some(&Allowance::Auto));
        // Nothing was in force for pay: asking first. What the request says itself is as it says.
        assert_eq!(sheet.allowances.get(&Irreversible::Pay), Some(&Allowance::Ask));
        assert_eq!(sheet.allowances.get(&Irreversible::Post), Some(&Allowance::Ask));
        assert_eq!(sheet.allowances.get(&Irreversible::Delete), Some(&Allowance::Never));
        // The word is offered only to a request that has a conversation behind it.
        assert!(schema(true).to_string().contains("keep") && !schema(false).to_string().contains("keep"));
    }

    #[test]
    fn the_permissions_of_a_task_are_carried_to_a_follow_up_as_the_thread_keeps_them() {
        let mut task = Task::new("apply").allow(Irreversible::Send, Allowance::Auto).allow(Irreversible::CreateAccount, Allowance::Auto).allow(Irreversible::Pay, Allowance::Never);
        task.done_when = "the application is submitted".to_string();
        let carried = carried(&task, " Apply for the job ");
        assert_eq!((carried.summary.as_str(), carried.done_when.as_str()), ("Apply for the job", "the application is submitted"));
        assert_eq!(carried.allow.get("create_account").map(String::as_str), Some("auto"));
        assert_eq!(in_force(&carried), task.allowances);
    }

    struct Fixed(&'static str);

    impl Model for Fixed {
        fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
            assert!(request.messages[0].text.contains("draw a flowchart"));
            assert_eq!(request.schema_name, "task_sheet");
            Ok(ModelResponse { content: self.0.to_string(), ..Default::default() })
        }
        fn name(&self) -> &str {
            "fixed"
        }
    }

    #[test]
    fn a_request_becomes_a_sheet_that_fills_what_the_task_lacks() {
        let model = Fixed(r#"{"start_url":"https://excalidraw.com","done_when":"the canvas shows a flowchart","requirements":["a flowchart"," ","of a login flow","drawn in excalidraw"],"approach":["If a shape tool is in view, pick the rectangle first.","  ","Join the boxes with the arrow tool."],"watch_out":["A library panel may cover the canvas; close it."],"allow":{"send":"ask","pay":"never","post":"auto","delete":"ask","create_account":"ask"},"relentless":true,"show_screen":true,"summary":"Draw a flowchart in Excalidraw"}"#);
        let sheet = understand(&model, "draw a flowchart of a login flow in excalidraw", &Profile::new(""), &[], "", &BTreeMap::new()).unwrap();
        assert_eq!(sheet.start_url.as_deref(), Some("https://excalidraw.com"));
        assert_eq!(sheet.allowances.get(&Irreversible::Post), Some(&Allowance::Auto));
        assert!(sheet.relentless);
        assert!(sheet.show_screen);

        let mut task = Task::new("draw a flowchart of a login flow in excalidraw").allow(Irreversible::Post, Allowance::Never);
        assert!(needed(&task));
        apply(&sheet, &mut task);
        assert_eq!(task.start_url.as_deref(), Some("https://excalidraw.com"));
        assert_eq!(task.done_when, "the canvas shows a flowchart");
        // The requirements keep the request's own words, in order, without the blank one.
        assert_eq!(task.requirements, vec!["a flowchart", "of a login flow", "drawn in excalidraw"]);
        assert_eq!(task.requirements_or_goal(), task.requirements);
        assert_eq!(Task::new(" draw it ").requirements_or_goal(), vec!["draw it"], "with none written, the request is the one requirement");
        // The approach keeps its lines in order, without the blank one.
        assert_eq!(task.approach, vec!["If a shape tool is in view, pick the rectangle first.", "Join the boxes with the arrow tool."]);
        assert_eq!(task.watch_out, vec!["A library panel may cover the canvas; close it."]);
        // What the task was given stays.
        assert_eq!(task.allowance(Irreversible::Post), Allowance::Never);
        assert_eq!(task.allowance(Irreversible::Pay), Allowance::Never);
        assert_eq!(task.persistence.stop_for, Persistence::relentless().stop_for);
        assert!(task.show_screen);
        assert!(!needed(&task));
    }

    #[test]
    fn the_stages_are_kept_only_as_a_run_can_take_them() {
        let stage = |title: &str, by: &str| RawMilestone { title: title.into(), done_when: format!("{title} shown"), by: by.into() };
        // A stage of the apps before one of the browser is left out; the one after them stays.
        let kept = milestones(vec![stage("Code from the mail", "apps"), stage("Find the flight", "browser"), stage("Book it", "browser"), stage("Receipt", "apps")]);
        assert_eq!(kept.iter().map(|m| (m.title.as_str(), m.by)).collect::<Vec<_>>(), vec![("Find the flight", By::Browser), ("Book it", By::Browser), ("Receipt", By::Apps)]);
        // One stage is the task itself; stages of the apps alone are none of the browser's; an empty one is dropped.
        assert!(milestones(vec![stage("Book it", "browser")]).is_empty());
        assert!(milestones(vec![stage("Receipt", "apps"), stage("Reply", "apps")]).is_empty());
        assert!(milestones(vec![stage("Book it", "browser"), stage(" ", "browser")]).is_empty());
        assert_eq!(milestones((0..8).map(|n| stage(&format!("Stage {n}"), "browser")).collect()).len(), MAX_MILESTONES);

        let model = Fixed(
            r#"{"start_url":null,"done_when":"a flowchart is drawn","approach":[],"watch_out":[],"allow":{},"relentless":false,"show_screen":false,"milestones":[{"title":"Open a canvas","done_when":"a canvas is open","by":"browser"},{"title":"Draw","done_when":"a flowchart is drawn","by":"browser"}],"summary":"draw a flowchart"}"#,
        );
        let sheet = understand(&model, "draw a flowchart", &Profile::new(""), &[], "", &BTreeMap::new()).unwrap();
        let mut task = Task::new("draw a flowchart");
        apply(&sheet, &mut task);
        assert_eq!(task.milestones.iter().map(|m| m.title.as_str()).collect::<Vec<_>>(), vec!["Open a canvas", "Draw"]);
    }

    /// Answers with what cannot be read, then with a sheet.
    struct Twice(std::sync::atomic::AtomicU32);

    impl Model for Twice {
        fn complete(&self, request: ModelRequest) -> Result<ModelResponse, Error> {
            if self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                return Ok(ModelResponse { content: r#"{"start_url": "#.to_string(), ..Default::default() });
            }
            assert_eq!(request.messages.len(), 3);
            assert!(request.messages[1].role == Role::Assistant && request.messages[2].text.contains("could not be read as the sheet"));
            Ok(ModelResponse { content: r#"{"done_when":"a flowchart is drawn","summary":"draw a flowchart"}"#.to_string(), ..Default::default() })
        }
        fn name(&self) -> &str {
            "twice"
        }
    }

    #[test]
    fn a_sheet_that_cannot_be_read_is_asked_for_once_more() {
        let model = Twice(std::sync::atomic::AtomicU32::new(0));
        let sheet = understand(&model, "draw a flowchart", &Profile::new(""), &[], "", &BTreeMap::new()).unwrap();
        assert_eq!(sheet.done_when, "a flowchart is drawn");
        assert_eq!(model.0.load(std::sync::atomic::Ordering::SeqCst), 2);
    }

    #[test]
    fn the_notes_are_listed_under_their_sites() {
        assert_eq!(notes_text(&["The table is at /prices.html".into(), "Prices differ by size".into()]), "- The table is at /prices.html\n- Prices differ by size");
        assert_eq!(
            notes_text(&["shop.example:".into(), "  The table is at /prices.html".into(), "library.example:".into(), "  The hours are at /visit".into()]),
            "shop.example:\n- The table is at /prices.html\nlibrary.example:\n- The hours are at /visit"
        );
        // A note that only ends with a colon is a note, not a site.
        assert_eq!(notes_text(&["Sort by the column headed Price:".into()]), "- Sort by the column headed Price:");
    }

    #[test]
    fn an_address_that_is_not_one_is_dropped() {
        let model = Fixed(r#"{"start_url":"excalidraw","done_when":"","allow":{},"relentless":false,"summary":""}"#);
        let sheet = understand(&model, "draw a flowchart", &Profile::new(""), &[], "", &BTreeMap::new()).unwrap();
        assert_eq!(sheet.start_url, None);
        let bad = Fixed("not json");
        assert!(understand(&bad, "draw a flowchart", &Profile::new(""), &[], "", &BTreeMap::new()).is_err());
    }
}
