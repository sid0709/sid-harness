//! What the driving model reads: the standing instruction, and the text beside each screenshot.

mod guides;
mod observation;
pub use guides::Guide;
pub use observation::{MapText, evidence_text, kept_text, map_line, observation_text, page_evidence};

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::observe::{ActionResult, Focus, Observation, Opened, TabInfo, TabState, Viewport};
use crate::profile::Profile;
use crate::run::Config;
use crate::task::{Allowance, Autonomy, Irreversible, Resource, StopReason, Task};

/// The standing instruction, as a template: `{{key}}` is filled in, and `{{#if key}}...{{/if}}`
/// stays only when the key has a value. One for each way of seeing the page, of parts that both share. It holds what every step
/// needs, and nothing of one site or one kind of task; what only some pages need comes with them (`Guide`).
const SYSTEM_TEMPLATE: &str = concat!(
    "You are Sid, and do one task for the person who uses you; the task is at the end of these instructions. ",
    include_str!("prompts/shared/sid.md"),
    include_str!("prompts/image/intro.md"),
    include_str!("prompts/shared/done.md"),
    include_str!("prompts/shared/fastest.md"),
    include_str!("prompts/shared/reply.md"),
    include_str!("prompts/shared/stop.md"),
    include_str!("prompts/image/actions.md"),
    include_str!("prompts/shared/task.md"),
);
const SYSTEM_DOM_TEMPLATE: &str = concat!(
    "You are Sid, and do one task for the person who uses you; the task is at the end of these instructions. ",
    include_str!("prompts/shared/sid.md"),
    include_str!("prompts/dom/intro.md"),
    include_str!("prompts/shared/done.md"),
    include_str!("prompts/shared/fastest.md"),
    include_str!("prompts/dom/map.md"),
    include_str!("prompts/shared/reply.md"),
    include_str!("prompts/shared/stop.md"),
    include_str!("prompts/dom/actions.md"),
    include_str!("prompts/shared/task.md"),
);

/// How an answer is written for the person, the same wherever one is written: by the driving
/// model at the end of a run, from a search's pages, or over a searching model's terse one.
/// The person reads it first, before the page and its lines: it is the answer itself, in their
/// language, with its cases as short lines, not a quotation of the page.
pub const ANSWER_STYLE: &str = "Write it for the person who asked, in the language they wrote the request in. The first sentence is the answer itself, with what it depends on (a day, a size, a plan) when it does. When part of the request could not be met as written, that sentence says so: what you used in its place, and how it differs. Give everything the request asks for: what was found, by the name the page gives it, and what was asked of it. Several cases get one short line each, starting with \"- \": the case in plain words, then its figures. Eight lines at most, with the page's own figures and units, those that answer the question in **bold**. Leave out what the question does not ask about, and write no citation marks, no table, no preamble, and nothing the page does not say.";

/// How the answer is written (`ANSWER_STYLE`), in the language the person chose (`Task::language`, a name such as
/// "French"), or, with none, in the language they wrote the request in: the words as they always were.
pub fn answer_style(language: &str) -> String {
    let language = language.trim();
    if language.is_empty() {
        return ANSWER_STYLE.to_string();
    }
    ANSWER_STYLE.replacen("in the language they wrote the request in", &format!("in {language}"), 1)
}

/// The standing instruction, the same on every step of a run so the provider can cache it: how to answer, when to stop, who the
/// person is and what they gave, and last what is this run's alone and may change while it goes on: the task, what the person
/// allows, the day. A provider reads its cache up to the first word that differs, so what comes to be known of the task later, and
/// a yes of the person's, leave the rules before them read back; and so does the next run, which has the same rules and another
/// task. `checks` is whether a decision model checks the screen between batches of a plan, for the whole run.
pub fn system_prompt(task: &Task, profile: &Profile, config: &Config, checks: bool) -> String {
    render(if task.dom_mode() { SYSTEM_DOM_TEMPLATE } else { SYSTEM_TEMPLATE }, &values(task, profile, config, checks))
}

/// What the templates are filled with for one run.
fn values(task: &Task, profile: &Profile, config: &Config, checks: bool) -> BTreeMap<&'static str, String> {
    let mut values: BTreeMap<&'static str, String> = BTreeMap::new();
    // What the run is shown at each step, and what only one way of seeing has.
    let dom = task.dom_mode();
    values.insert("dom", if dom { "yes".into() } else { String::new() });
    values.insert("image", if dom { String::new() } else { "yes".into() });
    values.insert("view", if dom { "map" } else { "screen" }.into());
    // One part of a larger task has the whole at the head, the same for every part, and its own after all else (`own_part`).
    values.insert("goal", task.whole.as_ref().map_or_else(|| task.goal.trim().to_string(), |whole| whole.about()));
    values.insert("done_when", task.done_when.trim().to_string());
    values.insert("requirements", bulleted(&task.requirements));
    values.insert("approach", numbered(&task.approach));
    values.insert("watch_out", bulleted(&task.watch_out));
    values.insert("site_notes", bulleted(&task.site_notes));
    values.insert("web_results", bulleted(&task.web_results));
    values.insert("search_queries", numbered(&task.search_queries));
    values.insert("leads", bulleted(&task.leads));
    values.insert("conversation", task.conversation.trim().to_string());
    values.insert("answer_style", answer_style(&task.language));
    // The language the person wants to be answered in, when they chose one; else the one they write in (the words as before).
    values.insert("language", task.language.trim().to_string());
    values.insert("show_screen", if task.show_screen { "yes".to_string() } else { String::new() });
    values.insert("max_actions", config.plan_limit(checks).to_string());
    values.insert("chunk", config.chunk_actions.to_string());
    // In Auto mode, a human-check skill that is on has the model solve an interactive check
    // itself instead of waiting for the person's hand.
    let solves_human_checks = human_checks(task);
    values.insert("stop_reasons", stop_reason_lines(task));
    // With someone there to act, a stop for the person's own hand on the page is a wait, not an end (`gate::hold_for_hand`).
    values.insert("hands", if config.answer_waits { "yes".to_string() } else { String::new() });
    values.insert("hands_check_for_person", if config.answer_waits && !solves_human_checks { "yes".to_string() } else { String::new() });
    values.insert("hands_check_for_model", if config.answer_waits && solves_human_checks { "yes".to_string() } else { String::new() });
    // A code or a link a site sends to the person's e-mail: taken from their connected mail when the run can read it
    // (`Kind::MailCode`), else a stop for them.
    let mail = profile.vault.field(crate::vault::MAIL_CODE_KEY).is_some();
    values.insert("mail", if mail { "yes".to_string() } else { String::new() });
    values.insert("no_mail", if mail { String::new() } else { "yes".to_string() });
    values.insert("allowances", allowance_lines(task));
    // The mode: the blocks of the form rules and of the questions that differ between ask and auto.
    let auto = task.autonomy == Autonomy::Auto;
    values.insert("ask", if auto { String::new() } else { "yes".to_string() });
    values.insert("auto", if auto { "yes".to_string() } else { String::new() });
    // In Auto mode, a human-check skill that is on lets the model solve the check itself.
    values.insert("human_checks", if solves_human_checks { "yes".to_string() } else { String::new() });
    values.insert("no_human_checks", if solves_human_checks { String::new() } else { "yes".to_string() });
    values.insert("survey", if task.survey { "yes".to_string() } else { String::new() });
    values.insert("checks", if checks { "yes".to_string() } else { String::new() });
    values.insert("hybrid", if task.hybrid() { "yes".to_string() } else { String::new() });
    // A run that may have tabs is told of the tab actions and the list of tabs, for the whole run.
    values.insert("tabs", if task.tabs { "yes".to_string() } else { String::new() });
    let side_by_side = task.tools.iter().any(|tool| tool.id == crate::work::WORKERS);
    values.insert("tabs_alone", if task.tabs && !side_by_side { "yes".to_string() } else { String::new() });
    values.insert("side_by_side", if side_by_side { "yes".into() } else { String::new() });
    // As the reply's schema has it: a run that sees only pictures reads pages out of sight where their words can be kept for its scripts.
    let read_pages = task.browser.read_pages && (dom || task.browser.session);
    values.insert("read_pages", if read_pages { "yes".into() } else { String::new() });
    values.insert("extract", if read_pages && task.browser.session { EXTRACT.into() } else { String::new() });
    values.insert("read_document", if task.browser.read_document { "yes".into() } else { String::new() });
    values.insert("paste", if task.browser.paste { "yes".into() } else { String::new() });
    values.insert("files", if task.browser.files { "yes".into() } else { String::new() });
    values.insert("with_tools", if task.tools.is_empty() { String::new() } else { "yes".into() });
    values.insert("tools", crate::tools::catalog_prompt(&task.tools).trim().to_string());
    values.insert("chrome", if task.browser.chrome { "yes".into() } else { String::new() });
    values.insert("session", if task.browser.session { "yes".into() } else { String::new() });
    // A run that was given skills is told of the `skill` action and of each one's line, for the whole run; one given none is told
    // nothing of them, and its prompt is what it always was.
    values.insert("skills", crate::skill::lines(&task.skills));
    values.insert("max_skills", crate::skill::MAX_READ.to_string());
    // A task in milestones is told how to work them and report them, for the whole run; the list itself comes with each look.
    values.insert("milestones", if task.milestones.is_empty() { String::new() } else { "yes".to_string() });
    // A run that reads the map and gets no picture is told so; a hybrid one is told of its picture instead.
    values.insert("no_picture", if task.hybrid() { String::new() } else { "yes".to_string() });
    // With a vault the details are in the vault block below, not missing.
    values.insert(
        "profile",
        if !profile.facts.trim().is_empty() {
            profile.facts.trim().to_string()
        } else if profile.vault.is_empty() {
            "The person gave no details about themselves.".to_string()
        } else {
            "The person's details are in their vault, below.".to_string()
        },
    );
    values.insert("resources", files_section(&task.resources));
    // A sentence of the files paragraph, which cannot be a block of its own: blocks do not nest.
    values.insert(
        "files_ask",
        if task.resources.iter().any(|r| r.ask) {
            " A file marked as asking the person first is held back until they say yes: plan its upload as any other, and the harness asks them.".to_string()
        } else {
            String::new()
        },
    );
    let mut vault = profile.vault.prompt_block_at(task.start_url.as_deref().unwrap_or(""));
    if profile.vault.has_readable_memory() {
        vault.push_str("\n\n");
        vault.push_str(crate::resource::MEMORY_USE_INSTRUCTION);
    }
    values.insert("vault", vault);
    values.insert("vault_refs", if profile.vault.has_references() { "yes".to_string() } else { String::new() });
    values.insert("vault_answers", if profile.vault.has_answers() { "yes".to_string() } else { String::new() });
    values.insert("today", today().unwrap_or_default());
    values
}

/// What `read_pages` can do for a run whose scripts keep what was read: a sentence of its line, which cannot be a block of its own.
const EXTRACT: &str = "\"extract\": for a table made from many pages, its columns, in their final order and language, which readers then fill, a row a page; \"~\" before a column that is a judgement and not the page's words. Else null. ";

/// The last of the instructions, after the list of tools: the run's own part of a task that is worked on in parts. All that comes
/// before it is the same for every part, so a provider that has read it for one has it for the others too.
pub fn own_part(task: &Task) -> String {
    let programs = task.tools.iter().any(|tool| tool.id == crate::work::code::TOOL_ID);
    task.whole.as_ref().map(|whole| format!("\n# Your part\n\n{}\n", whole.part(&task.goal, programs))).unwrap_or_default()
}

/// The saved sign-ins of the person that fit the page in view (`Login::fits`), for that look only: the user name, and the
/// key the model types the password by. Nothing on a page of no saved site. A site may keep a few; three are told.
pub fn signin_lines(vault: &crate::vault::Vault, url: &str) -> String {
    use crate::vault::Policy;
    let fits: Vec<&crate::vault::Login> = vault.logins.iter().filter(|login| login.policy != Policy::Never && login.fits(url)).take(3).collect();
    if fits.is_empty() {
        return String::new();
    }
    let mut out = String::from("Saved sign-ins for this site (type the user name as text, and the password with \"vault\" set to its key; the harness types it, and you never see it):\n");
    for login in &fits {
        let ask = if login.policy == Policy::Ask { " (the person is asked before it is typed)" } else { "" };
        out.push_str(&format!("- {}: user name {:?}, password \"vault\": {:?}{ask}\n", login.host, login.user, login.key));
    }
    if fits.len() > 1 {
        out.push_str("Use the one the request or the page calls for, else the first.\n");
    }
    out
}

/// The most bytes the list of the person's files may take in the standing instruction. It is sent
/// with every step and cached, but it counts against the history's budget (`run.rs`), so a vault
/// of hundreds of files must not take the room the run's own history needs.
pub const FILES_BUDGET: usize = crate::TEXT_CHARS;
/// The longest a file's memo is shown, tried from the longest down until the whole list fits.
const MEMO_CAPS: [usize; 4] = [160, 100, 60, 0];

/// One line per file the task may attach: its id, what it is, the memo written for it as far as
/// there is room, and whether it is the default or asks the person first. All the memos at the
/// longest length that keeps the list within `FILES_BUDGET`; when even the lines alone do not
/// fit, as many as do, and a line saying how many more there are.
pub fn files_section(resources: &[Resource]) -> String {
    for cap in MEMO_CAPS {
        let lines: Vec<String> = resources.iter().map(|r| file_line(r, cap)).collect();
        if lines.iter().map(|line| line.len() + 1).sum::<usize>() <= FILES_BUDGET {
            return lines.join("\n");
        }
    }
    let mut lines: Vec<String> = Vec::new();
    let mut size = 0;
    for resource in resources {
        let line = file_line(resource, 0);
        // Room is kept for the line that says how many are left out.
        if size + line.len() + 1 > FILES_BUDGET - 200 {
            break;
        }
        size += line.len() + 1;
        lines.push(line);
    }
    lines.push(format!("({} more files are not listed here: the person's vault holds more than fit.)", resources.len() - lines.len()));
    lines.join("\n")
}

/// A file's line: `- id: where it is, "memo" , the default, asks first (name)`.
fn file_line(resource: &Resource, memo_cap: usize) -> String {
    let mut line = format!("- {}: {}", resource.id, resource.description.trim());
    let memo = cut_words(resource.memo.trim(), memo_cap);
    if !memo.is_empty() {
        line.push_str(&format!(" — \"{memo}\""));
    }
    if resource.default {
        line.push_str(" — the default");
    }
    if resource.ask {
        line.push_str(" — asks the person first");
    }
    // The name the page gets, unless the description already says it (a path ends with it).
    let name = resource.name.trim();
    if !name.is_empty() && !resource.description.contains(name) {
        line.push_str(&format!(" ({name})"));
    }
    line
}

/// A text cut to at most `max` characters at the end of a word, with an ellipsis when it was cut.
fn cut_words(text: &str, max: usize) -> String {
    if max == 0 || text.is_empty() {
        return String::new();
    }
    if text.chars().count() <= max {
        return text.to_string();
    }
    let kept: String = text.chars().take(max.saturating_sub(1)).collect();
    let end = kept.rfind(char::is_whitespace).unwrap_or(kept.len());
    format!("{}…", kept[..end].trim_end())
}

/// Lines as a numbered list, one per line; empty for none.
fn numbered(lines: &[String]) -> String {
    lines.iter().enumerate().map(|(i, line)| format!("{}. {}", i + 1, line.trim())).collect::<Vec<_>>().join("\n")
}

/// Lines as a bulleted list, one per line; empty for none.
fn bulleted(lines: &[String]) -> String {
    lines.iter().map(|line| format!("- {}", line.trim())).collect::<Vec<_>>().join("\n")
}

/// Fills a template: `{{#if key}}...{{/if}}` blocks stay when the key has a non-empty value and
/// go when it does not; then every `{{key}}` is replaced. Blocks do not nest.
pub fn render(template: &str, values: &BTreeMap<&str, String>) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("{{#if ") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 6..];
        let Some(name_end) = after.find("}}") else { break };
        let name = after[..name_end].trim();
        let body = &after[name_end + 2..];
        let Some(close) = body.find("{{/if}}") else { break };
        if values.get(name).is_some_and(|v| !v.is_empty()) {
            out.push_str(&body[..close]);
        }
        rest = &body[close + 7..];
    }
    out.push_str(rest);
    // Every `{{key}}` is replaced in one pass over the template, and what was put in is not read
    // again: a value that holds `{{vault}}` (a request, a page's words, a message someone wrote)
    // must come out as those characters, not as the vault.
    let mut filled = String::with_capacity(out.len());
    let mut rest = out.as_str();
    while let Some(start) = rest.find("{{") {
        filled.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            filled.push_str(&rest[start..]);
            rest = "";
            break;
        };
        match values.get(&after[..end]) {
            Some(value) => filled.push_str(value),
            None => filled.push_str(&rest[start..start + 2 + end + 2]),
        }
        rest = &after[end + 2..];
    }
    filled.push_str(rest);
    filled
}

/// Whether the run solves an interactive human check itself: Auto mode with a verification skill on.
fn human_checks(task: &Task) -> bool {
    task.autonomy == Autonomy::Auto && task.skills.iter().any(|skill| crate::skill::verification::handles(&skill.name))
}

/// One line per reason the model may stop for under this task's policy.
fn stop_reason_lines(task: &Task) -> String {
    let human_checks = human_checks(task);
    let mut lines: Vec<String> = task
        .persistence
        .stop_for
        .iter()
        .filter_map(|reason| stop_reason_text(*reason, task.autonomy, human_checks).map(|text| format!("- reason \"{}\": {text}", reason_name(*reason))))
        .collect();
    lines.push("For any other reason, keep going.".to_string());
    lines.join("\n")
}

fn stop_reason_text(reason: StopReason, autonomy: Autonomy, human_checks: bool) -> Option<&'static str> {
    Some(match reason {
        StopReason::Captcha if human_checks => "a CAPTCHA or another check that they are human that you could not solve yourself after following the verification skill that is on. A badge or notice saying the page is protected by such a service is not a check, and a check that only comes once the button is pressed is met then: press the button first.",
        StopReason::Captcha => "a CAPTCHA or another check that they are human, one that stands in the way (a box to tick, a puzzle to solve, a challenge over the page). A badge or notice saying the page is protected by such a service is not a check, and a check that only comes once the button is pressed is met then: press the button first.",
        StopReason::VerificationCode => "a code sent to their e-mail or phone that you were not given.",
        StopReason::VerificationLink => "a link in an e-mail they must open.",
        // In auto mode agreeing and signing in the person's name are the run's to do; it stops
        // only for a document, a number or a card it was not given.
        StopReason::Identity if autonomy == Autonomy::Auto => "an identity number or document you do not have.",
        StopReason::Identity => "an identity number or document you do not have, or a legal signature.",
        StopReason::Payment if autonomy == Autonomy::Auto => "a card or other payment detail you were not given.",
        StopReason::Payment => "money: a payment, a card, a subscription, unless the person allowed it below.",
        StopReason::Credentials => "a sign-in only they can complete: no saved sign-in of theirs covers it, or it takes a passkey or a security key.",
        StopReason::AccountRejected => "an account the site will not accept: the sign-in, the sign-up, and the password reset all failed.",
        StopReason::Unavailable => "the page makes clear the task cannot be done here. Report this one as \"stuck\".",
        StopReason::Decision => "a choice only the person can make, with real consequences either way, that nothing you know settles.",
        // In auto mode a yes or no, a choice or a preference is the run's to answer; it stops only
        // for what only the person can know, once it asked them for it. Where someone is there to
        // answer (the app), the stop waits for the answer (`gate::hold_for_answer`).
        StopReason::MissingDetail if autonomy == Autonomy::Auto => "a required field that asks for a value only the person has, when nothing else is left to do. Name each such field in \"problem\". Never for a yes or no, a choice, a preference or an experience: those you answer yourself.",
        StopReason::MissingDetail => "a required field that nothing you know answers, once you asked them for it with \"question\" and nothing else is left to fill. Name each such field in \"problem\". The run waits for their answer.",
        StopReason::Other => "something else that truly needs the person; say exactly what.",
        _ => return None,
    })
}

/// A stop reason as the model names it.
pub(crate) fn reason_name(reason: StopReason) -> String {
    serde_json::to_value(reason).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default()
}

/// What an auto-mode task is told before the lines of what it may do: the person handed over
/// every decision, and their own words are the only limit.
const AUTO_MODE: &str = "The person works in auto mode: they have handed you every decision this task involves, and what they wrote above is the only limit. Where the page asks you to agree, certify, consent, accept terms or sign in their name, do it: the request is their permission. A choice or an answer that the request and their details do not settle is yours: take the one most favorable to what the person is trying to do, and note it in \"assumed\". Say in your last message what you agreed to and what you chose for them. Do not ask them anything, wait for them, hand a decision back, or have them confirm what they already asked for; a value only they have is left. What they ruled out is marked never below.";

const STEP_MODE: &str = "The person follows this task step by step: they want to see each important step before you take it. Before you go to another site, begin a milestone, choose for them among options that change the result, or plan a click that commits beyond the page, ask them in \"question\", in one short sentence, what you will do next and why, with \"about\" null and \"options\" offering that step (recommended) and the other ways worth choosing between. Until they answer, do only what can be undone (read, scroll, search, open a menu), and do not ask about that. Never ask the same thing twice. A kind of click below that is asked first is asked every time: a yes from an earlier run does not count.";

/// What the words of the list below mean, said once for all of its lines.
const ALLOWANCES: &str = "Clicks that cannot be taken back. Allowed: go ahead when the task needs it. Ask first: the click is held and the person asked; go on with the rest meanwhile. Never: the click is held, and the run ends as ready for the person to do it.";

/// One line per kind of irreversible action, saying what the person allows; in auto mode, after
/// the words that say the person handed over every decision.
fn allowance_lines(task: &Task) -> String {
    let lines = [
        (Irreversible::Send, "send", "submit, send, apply, place an order"),
        (Irreversible::Pay, "pay", "pay, enter a card, start a subscription"),
        (Irreversible::Post, "post", "publish where others see it"),
        (Irreversible::Delete, "delete", "delete or cancel something that exists"),
        (Irreversible::CreateAccount, "create an account", "sign up"),
        (Irreversible::Attest, "agree, certify or sign", "tick or press what certifies, agrees to terms, consents or signs in the person's name"),
    ]
    .iter()
    .map(|(kind, name, examples)| {
        let rule = match task.allowance(*kind) {
            Allowance::Auto => "allowed",
            Allowance::Ask => "ask first",
            Allowance::Never => "never",
        };
        format!("- {name} ({examples}): {rule}")
    })
    .collect::<Vec<_>>()
    .join("\n");
    let lines = format!("{ALLOWANCES}\n{lines}");
    match task.autonomy {
        Autonomy::Ask => lines,
        Autonomy::Steps => format!("{STEP_MODE}\n\n{lines}"),
        Autonomy::Auto => format!("{AUTO_MODE}\n\n{lines}"),
    }
}

/// The seconds the person's clock is ahead of UTC (negative when behind), set once by the program that runs the harness
/// (`set_utc_offset`); zero, which is UTC, until it is.
static UTC_OFFSET_SECS: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

/// Tells the harness how far the person's clock is from UTC, so that the date the model is told is theirs: an evening run in the
/// Americas was told tomorrow's date for the hours after UTC midnight, and read "tomorrow" and "next week" a day off.
pub fn set_utc_offset(seconds: i64) {
    UTC_OFFSET_SECS.store(seconds, std::sync::atomic::Ordering::Relaxed);
}

/// Today's date as `YYYY-MM-DD` on the person's clock (`set_utc_offset`; UTC until it is set), when the clock gives one.
pub(crate) fn today() -> Option<String> {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).ok()?.as_secs() as i64 + UTC_OFFSET_SECS.load(std::sync::atomic::Ordering::Relaxed);
    let (y, m, d) = crate::trace::civil_from_days(secs.div_euclid(86_400));
    Some(format!("{y:04}-{m:02}-{d:02}"))
}

fn or_none(text: &str) -> &str {
    let text = text.trim();
    if text.is_empty() { "none" } else { text }
}

fn plural(n: u32) -> &'static str {
    if n == 1 { "" } else { "s" }
}

/// A count with its noun: "1 field", "2 fields".
pub(crate) fn count(n: usize, noun: &str) -> String {
    if n == 1 { format!("1 {noun}") } else { format!("{n} {noun}s") }
}

#[cfg(test)]
mod tests;
