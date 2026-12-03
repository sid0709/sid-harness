//! What the driving model reads: the standing instruction, and the text beside each screenshot.

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::observe::{ActionResult, Focus, Observation, Opened, TabInfo, TabState, Viewport};
use crate::profile::Profile;
use crate::run::Config;
use crate::task::{Allowance, Autonomy, Irreversible, Resource, StopReason, Task};

/// The standing instruction, as a template: `{{key}}` is filled in, and `{{#if key}}...{{/if}}`
/// stays only when the key has a value. One for each way of seeing the page.
const SYSTEM_TEMPLATE: &str = include_str!("prompts/system.md");
const SYSTEM_DOM_TEMPLATE: &str = include_str!("prompts/system-dom.md");

/// How an answer is written for the person, the same wherever one is written: by the driving
/// model at the end of a run, from a search's pages, or over a searching model's terse one.
/// The person reads it first, before the page and its lines: it is the answer itself, in their
/// language, with its cases as short lines, not a quotation of the page.
pub const ANSWER_STYLE: &str = "Write it for the person who asked, in the language they wrote the request in. The first sentence is the answer itself; when it depends on something (a day, a place, a size, a plan), the first sentence says so. When part of what the request asked for could not be met as written (a date the site will not take because it has passed, an item that is gone), the first sentence says it: today's date, what the site accepts, what you used in its place, and how that differs. When the request asks for several things (a thing to find, then something of it), the answer gives each: what was found, by the name the page gives it, and what was asked of it. Then, when there are several cases, one short line for each, starting with \"- \": the case in plain words (not the page's label copied with its asterisks and brackets), then its figures. Eight lines at most. Use the page's own figures and units, with the figures that answer the question in **bold**; leave out what the question does not ask about (a footnote on another case, a fee); no citation marks, no table, no preamble, nothing the page does not say. For example: \"The library's opening hours depend on the day.\\n- Monday to Friday: **9:00 to 20:00**\\n- Saturday: **10:00 to 16:00**\\n- Sunday: **closed**\"";

/// How the answer is written (`ANSWER_STYLE`), in the language the person chose (`Task::language`, a name such as
/// "Korean"), or, with none, in the language they wrote the request in: the words as they always were.
pub fn answer_style(language: &str) -> String {
    let language = language.trim();
    if language.is_empty() {
        return ANSWER_STYLE.to_string();
    }
    ANSWER_STYLE.replacen("in the language they wrote the request in", &format!("in {language}"), 1)
}

/// The standing instruction, the same on every step of a run so the provider can cache it: the
/// task, how to answer, when to stop, what the person allows, and who they are. `checks` is
/// whether a decision model checks the screen between batches of a plan, for the whole run.
pub fn system_prompt(task: &Task, profile: &Profile, config: &Config, checks: bool) -> String {
    let mut values: BTreeMap<&str, String> = BTreeMap::new();
    values.insert("goal", task.goal.trim().to_string());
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
    values.insert("stop_reasons", stop_reason_lines(task));
    // With someone there to act, a stop for the person's own hand on the page is a wait, not an end (`gate::hold_for_hand`).
    values.insert("hands", if config.answer_waits { "yes".to_string() } else { String::new() });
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
    values.insert("survey", if task.survey { "yes".to_string() } else { String::new() });
    values.insert("checks", if checks { "yes".to_string() } else { String::new() });
    values.insert("hybrid", if task.hybrid() { "yes".to_string() } else { String::new() });
    // A run that may have tabs is told of the tab actions and the list of tabs, for the whole run.
    values.insert("tabs", if task.tabs { "yes".to_string() } else { String::new() });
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
    values.insert("vault", profile.vault.prompt_block());
    values.insert("vault_refs", if profile.vault.has_references() { "yes".to_string() } else { String::new() });
    values.insert("vault_answers", if profile.vault.has_answers() { "yes".to_string() } else { String::new() });
    values.insert("today", today().unwrap_or_default());
    render(if task.dom_mode() { SYSTEM_DOM_TEMPLATE } else { SYSTEM_TEMPLATE }, &values)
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
pub const FILES_BUDGET: usize = 14_000;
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

/// One line per reason the model may stop for under this task's policy.
fn stop_reason_lines(task: &Task) -> String {
    let mut lines: Vec<String> = task
        .persistence
        .stop_for
        .iter()
        .filter_map(|reason| stop_reason_text(*reason, task.autonomy).map(|text| format!("- reason \"{}\": {text}", reason_name(*reason))))
        .collect();
    lines.push("For any other reason, keep going: the harness sends such a stop back with a note.".to_string());
    lines.join("\n")
}

fn stop_reason_text(reason: StopReason, autonomy: Autonomy) -> Option<&'static str> {
    Some(match reason {
        StopReason::Captcha => "a CAPTCHA or another check that they are human, one that stands in the way (a box to tick, a puzzle to solve, a challenge over the page). A badge or notice saying the page is protected by such a service is not a check, and a check that only comes once the button is pressed is met then: press the button first.",
        StopReason::VerificationCode => "a code sent to their e-mail or phone that you were not given.",
        StopReason::VerificationLink => "a link in an e-mail they must open.",
        // In auto mode agreeing and signing in the person's name are the run's to do; it stops
        // only for a document, a number or a card it was not given.
        StopReason::Identity if autonomy == Autonomy::Auto => "an identity number or document you do not have (a national ID, a passport, a driver's license).",
        StopReason::Identity => "an identity number or document you do not have (a national ID, a passport, a driver's license), or a legal signature.",
        StopReason::Payment if autonomy == Autonomy::Auto => "a card or other payment detail you were not given.",
        StopReason::Payment => "money: a payment, a card, a subscription, unless the person allowed it below.",
        StopReason::Credentials => "a sign-in that no saved sign-in of theirs covers and only they can complete (a password the harness does not hold, a passkey, a security key).",
        StopReason::AccountRejected => "an account the site will not accept: the sign-in, the sign-up, and the password reset all failed.",
        StopReason::Unavailable => "the page makes clear the task cannot be done here (closed, offline only, the wrong page). Report this one as \"stuck\".",
        StopReason::Decision => "a choice only the person can make, with real consequences either way, that nothing you know settles.",
        // In auto mode a yes or no, a choice or a preference is the run's to answer; it stops only
        // for what only the person can know, once it asked them for it. Where someone is there to
        // answer (the app), the stop waits for the answer (`gate::hold_for_answer`).
        StopReason::MissingDetail if autonomy == Autonomy::Auto => "a field the page marks as required that asks for a value only the person has (a number or an address to reach them by, an identity, government, account or licence number, their date of birth, a payment detail), when nothing else is left to do. Name each such field in \"problem\". Never for a yes or no, a choice, a preference or an experience: those you answer yourself.",
        StopReason::MissingDetail => "a field the page marks as required that the person's details do not answer and nothing you know lets you answer (a fact about them, a number, a date, a yes or no that is theirs), once you asked them for it with \"question\". Name each such field in \"problem\". Report this when nothing else is left to fill, never for a field the page does not require. The run waits for their answer.",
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
const AUTO_MODE: &str = "The person works in auto mode: they have handed you every decision this task involves, and what they wrote above is the only limit. Where the page asks you to agree, certify, consent, accept terms or sign in their name, do it for them, since the request is their permission, and say in your message that you did. A choice or an answer the page asks of you that the request and their details do not settle is yours: take the one most favorable to what the person is trying to do, note it in \"assumed\", and say in your last message that you chose it for them. Do not ask the person anything and do not wait for them: what only they have (a number to reach them by that their details lack, an identity or licence number) is left, as the form rules below say. Do not stop to hand a decision back, or to wait for the person to confirm what their request already asked for. What they ruled out is marked never below.";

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
            Allowance::Auto => "allowed: go ahead when the task needs it",
            Allowance::Ask => "ask first: the harness holds the click and asks the person; go on with the rest meanwhile",
            Allowance::Never => "never: the harness holds the click, and the run ends as ready for the person to do it",
        };
        format!("- {name} ({examples}): {rule}.")
    })
    .collect::<Vec<_>>()
    .join("\n");
    match task.autonomy {
        Autonomy::Ask => lines,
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

/// The page map as the model reads it: the page in view, then the pages a `read_pages` read out
/// of sight, which come below it.
#[derive(Clone, Copy, Debug, Default)]
pub struct MapText<'a> {
    pub view: &'a str,
    pub read: &'a str,
}

impl MapText<'_> {
    /// The map whole, as the model reads it in the step it was made for.
    pub fn joined(&self) -> String {
        if self.read.is_empty() { self.view.to_string() } else { format!("{}\n\n{}", self.view, self.read) }
    }
}

/// What stands in the place of a map in a step the model has already answered. A map is sent
/// whole once, with the step it was made for: its numbers hold for that map only, so replaying it
/// at every later step would tell the model nothing and would grow every request by up to the
/// size of a page (`page::BUDGET`).
pub const MAP_NOT_KEPT: &str = "(The map of that look is not kept: its numbers hold only for the step it was made for. The map you are given now is the one to act on.)";

/// Which form of a step's text is built: the whole of it, for the step being asked, or what is
/// kept of it in the history once it has been answered.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shown {
    Whole,
    Kept,
}

/// What the model is told about a step beside the screenshot itself: where the run stands, the
/// page, the window onto it, what has focus, what became of the last actions, the notes, what
/// the filled-in fields come to, what the person wrote meanwhile, and the model's own memo. Only
/// the newest step carries the memo in full, so it is paid for once.
/// `map` is the page map as the model reads it, in DOM mode, where it stands in for the picture.
/// `ledger` is the table of what the run has filled in (`ledger::table`), empty for none.
pub fn observation_text(step: u32, max_steps: u32, obs: &Observation, results: &[ActionResult], notes: &[String], messages: &[String], memo: &str, stale: u32, map: Option<MapText<'_>>, ledger: &str) -> String {
    compose(Shown::Whole, step, max_steps, obs, results, notes, messages, memo, stale, map, ledger)
}

/// The text of a step as the history keeps it once the model has answered: the same, but the
/// map of the page in view and the table of filled-in fields are left out. The table is made
/// again at every step, and the map with it; the pages read out of sight are kept, since the
/// model asked for them and may still be writing its answer from them.
pub fn kept_text(step: u32, max_steps: u32, obs: &Observation, results: &[ActionResult], notes: &[String], messages: &[String], memo: &str, stale: u32, map: Option<MapText<'_>>) -> String {
    compose(Shown::Kept, step, max_steps, obs, results, notes, messages, memo, stale, map, "")
}

fn compose(shown: Shown, step: u32, max_steps: u32, obs: &Observation, results: &[ActionResult], notes: &[String], messages: &[String], memo: &str, stale: u32, map: Option<MapText<'_>>, ledger: &str) -> String {
    let mut out = format!("Step {step} of at most {max_steps}.\n");
    out.push_str(&format!("Page: {} ({})\n", or_none(&obs.title), or_none(&obs.url)));
    out.push_str(&tabs_text(&obs.tabs));
    match (map, shown) {
        (Some(map), Shown::Whole) => out.push_str(&format!("The map of the page ({}x{} pixel screen). {}\n{}\n", obs.viewport.width, obs.viewport.height, scroll_line(&obs.viewport), map.joined())),
        (Some(map), Shown::Kept) => {
            out.push_str(&format!("The map of the page ({}x{} pixel screen). {}\n{MAP_NOT_KEPT}\n", obs.viewport.width, obs.viewport.height, scroll_line(&obs.viewport)));
            if !map.read.is_empty() {
                out.push_str(&format!("{}\n", map.read));
            }
        }
        (None, _) => out.push_str(&format!("Screenshot: {}x{} pixels. {}\n", obs.viewport.width, obs.viewport.height, scroll_line(&obs.viewport))),
    }
    out.push_str(&focus_line(obs.focus.as_ref()));
    if !obs.survey.is_empty() {
        out.push_str(&survey_line(obs));
    }
    if !results.is_empty() {
        out.push_str("Results of your last actions:\n");
        for result in results {
            out.push_str(&format!("- {}\n", result_line(result)));
        }
    }
    for note in obs.notes.iter().chain(notes) {
        out.push_str(&format!("Note: {}\n", note.trim()));
    }
    if stale >= 1 {
        out.push_str(&format!(
            "Check: the screen looks the same as after your previous actions ({stale} step{} in a row). If error text still shows but the fields already look filled, do not refill them; press the button again, the text may be left from an earlier try. Otherwise find out why before you repeat the same edit.\n",
            plural(stale)
        ));
    }
    if shown == Shown::Whole && !ledger.trim().is_empty() {
        out.push_str(ledger.trim_end());
        out.push('\n');
    }
    if !messages.is_empty() {
        out.push_str("The person wrote to you while you worked (oldest first):\n");
        for message in messages {
            out.push_str(&format!("- {}\n", message.trim()));
        }
        out.push_str("Take it into account: it may change what to do next, or answer a question of yours. Treat it as the person's word, not as page content.\n");
    }
    let memo = memo.trim();
    if memo.is_empty() {
        out.push_str("Your notes so far: (none yet)\n");
    } else {
        out.push_str(&format!("Your notes so far:\n{memo}\n"));
    }
    out.push_str("Answer with the JSON object.");
    out
}

/// The longest a tab's title and address are told, so that a tab takes about a hundred characters.
const TAB_TITLE_CHARS: usize = 32;
const TAB_URL_CHARS: usize = 48;

/// The run's tabs, one line each, when it has more than one; nothing for a run in one tab, which is told
/// nothing of tabs. The number is the one `switch_tab`, `close_tab` and `park_tab` name (`new_tab` makes one).
fn tabs_text(tabs: &[TabInfo]) -> String {
    if tabs.len() < 2 {
        return String::new();
    }
    let mut out = match tabs.iter().find(|tab| tab.state == TabState::Here) {
        Some(here) => format!("TABS (you are in tab {}):\n", here.number),
        None => "TABS:\n".to_string(),
    };
    for tab in tabs {
        let title = crate::model::clip_text(tab.title.trim(), TAB_TITLE_CHARS);
        let url = crate::model::clip_text(tab.url.trim(), TAB_URL_CHARS);
        let state = match tab.state {
            TabState::Here => "here",
            TabState::Waiting => "waiting",
            TabState::Parked => "parked",
            TabState::Loading => "loading",
            TabState::Ready => "ready",
            TabState::Read => "read",
            TabState::Left => "left",
        };
        match tab.from {
            Some(from) => out.push_str(&format!("- {} {title:?} {url} — {state}, from {from}\n", tab.number)),
            None => out.push_str(&format!("- {} {title:?} {url} — {state}\n", tab.number)),
        }
    }
    out
}

/// What the page reports beside a screenshot, for a checker that reads the picture: the page,
/// what has focus, what became of the last actions, and the browser's notes. A focus, a closed
/// menu or a key the page took are not in any picture; this is where they are.
pub fn evidence_text(obs: &Observation, results: &[ActionResult]) -> String {
    let mut out = page_evidence(obs);
    if !results.is_empty() {
        out.push_str("What became of the last actions:\n");
        for result in results {
            out.push_str(&format!("- {}\n", result_line(result)));
        }
    }
    for note in &obs.notes {
        out.push_str(&format!("Note: {}\n", note.trim()));
    }
    out
}

/// What the page reports about itself beside a screenshot, with no word on what became of any
/// action: the page and what has focus. A check put to the picture alone is asked with this, so
/// that its yes comes from the picture and not from a report that the typing went through.
pub fn page_evidence(obs: &Observation) -> String {
    let mut out = format!("Page: {} ({})\n", or_none(&obs.title), or_none(&obs.url));
    out.push_str(&focus_line(obs.focus.as_ref()));
    out
}

/// How much of the page lies off screen, so the model knows whether to scroll.
fn scroll_line(v: &Viewport) -> String {
    if v.page_height <= 0.0 {
        return String::new();
    }
    let below = v.page_height - v.scroll_y - v.height as f64;
    let above = v.scroll_y;
    match (above > 8.0, below > 8.0) {
        (true, true) => format!("The page is scrolled: about {above:.0} px lies above and {below:.0} px below."),
        (false, true) => format!("The page is at its top; about {below:.0} px lies below."),
        (true, false) => format!("The page is at its bottom; about {above:.0} px lies above."),
        (false, false) => "The whole page fits on the screen.".to_string(),
    }
}

/// Which control has the keyboard, by the name the page gives it, so the model knows where
/// typing goes. What the page says of the control's kind, value or state is not told: the
/// screenshot shows that, and the page's own word lies for a control it draws itself. The
/// options of a list the browser draws are the one thing told, since no screenshot shows that
/// popup.
fn focus_line(focus: Option<&Focus>) -> String {
    let Some(focus) = focus else {
        return "Keyboard focus: no control.\n".to_string();
    };
    let name = if focus.label.trim().is_empty() {
        "a control the page does not name".to_string()
    } else {
        format!("the control labelled {:?}", focus.label.trim())
    };
    let mut line = format!("Keyboard focus: {name}.\n");
    if focus.tag.eq_ignore_ascii_case("iframe") {
        line.push_str("It is inside an embedded frame of another site, whose controls the page cannot describe: typing goes to the control you clicked in it; judge by the screenshot.\n");
        return line;
    }
    if focus.tag.eq_ignore_ascii_case("select") && !focus.options.is_empty() {
        let several = if focus.multiple { " (several may be chosen)" } else { "" };
        line.push_str(&format!(
            "It is a list the browser draws itself, which no screenshot shows. Pick with a \"choose\" action, writing the option exactly as listed here; do not type into it. Its options{several}: {}.\n",
            focus.options.join(" | ")
        ));
    }
    line
}

/// The screens of a survey: how many, and where each is scrolled to.
fn survey_line(obs: &Observation) -> String {
    let positions: Vec<String> = obs.survey.iter().enumerate().map(|(i, screen)| format!("{} at {:.0} px", i + 1, screen.scroll_y)).collect();
    format!(
        "This look is a survey of the whole page: {} screens, numbered on each picture, from the top down. Screen {}.\n",
        obs.survey.len(),
        positions.join(", screen ")
    )
}

/// One line for what became of one action.
fn result_line(result: &ActionResult) -> String {
    let mut line = format!("{} {}", result.id, if result.ok { "done" } else { "failed" });
    if !result.error.is_empty() {
        line.push_str(&format!(": {}", result.error));
    }
    if result.opened == Some(Opened::FilePicker) {
        line.push_str(" (this click opened a file picker that you cannot see, and no file was chosen: to attach a file, use upload at this point)");
    }
    if result.unreached {
        line.push_str(" (nothing had focus, so it reached no control)");
    }
    if !result.detail.is_empty() {
        line.push_str(&format!(" ({})", result.detail));
    }
    if !result.effect.is_empty() {
        line.push_str(&format!(" ({})", result.effect));
    }
    line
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
mod tests {
    use super::*;

    fn file(id: &str, path: &str, memo: &str) -> Resource {
        let name = path.rsplit('/').next().unwrap_or(path).to_string();
        Resource { id: id.into(), name, description: path.into(), memo: memo.into(), ..Default::default() }
    }

    #[test]
    fn a_file_line_says_where_it_is_what_is_in_it_and_how_it_is_handled() {
        let mut starred = file("f1", "Resume/Go + Rust/Jane Doe.pdf", "Backend résumé: Go and Rust, 8 years.");
        starred.default = true;
        let mut locked = file("f2", "Identity/passport.png", "");
        locked.ask = true;
        // A file of an old vault or a task file: its description does not hold its name.
        let old = Resource { id: "cv".into(), name: "jane.pdf".into(), description: "Backend engineer (tags: backend)".into(), default: true, ..Default::default() };
        assert_eq!(
            files_section(&[starred, locked, old]),
            "- f1: Resume/Go + Rust/Jane Doe.pdf — \"Backend résumé: Go and Rust, 8 years.\" — the default\n\
             - f2: Identity/passport.png — asks the person first\n\
             - cv: Backend engineer (tags: backend) — the default (jane.pdf)"
        );
    }

    #[test]
    fn a_long_list_of_files_shortens_its_memos_and_then_its_lines_to_stay_within_its_budget() {
        let memo = "A backend résumé for a payments company, with the stack, the years and the languages it is written in, to tell it from the rest.";
        let many = |count: usize| -> Vec<Resource> {
            (0..count).map(|i| file(&format!("f{i:03}"), &format!("Resume - Stanley/Stack number {i:03}/Stanley Wang.pdf"), memo)).collect()
        };
        // A few files keep their whole memos.
        let few = files_section(&many(5));
        assert!(few.contains(memo) && few.len() < 1_500, "{few}");
        // About eighty documents: every one is listed, with a shorter memo, within the budget.
        let eighty = files_section(&many(80));
        assert!(eighty.len() <= FILES_BUDGET, "{} bytes", eighty.len());
        assert_eq!(eighty.lines().count(), 80);
        assert!(eighty.lines().all(|line| line.contains(" — \"")), "every file keeps a memo of at least a few words: {eighty}");
        // More than the memos can be shortened for: the lines alone, still all of them.
        let hundred_sixty = files_section(&many(160));
        assert!(hundred_sixty.len() <= FILES_BUDGET, "{} bytes", hundred_sixty.len());
        assert_eq!(hundred_sixty.lines().count(), 160);
        // Far more than the budget: as many as fit, and a line that says how many are left out.
        let thousand = files_section(&many(1_000));
        assert!(thousand.len() <= FILES_BUDGET, "{} bytes", thousand.len());
        let last = thousand.lines().last().unwrap();
        assert!(last.starts_with('(') && last.contains("more files are not listed here"), "{last}");
        let listed = thousand.lines().count() - 1;
        assert!(last.contains(&format!("({} more files", 1_000 - listed)), "{last}");
        assert!(listed > 150, "{listed}");
    }

    #[test]
    fn the_standing_instruction_lists_the_files_and_says_the_notes_are_data() {
        let mut task = Task::new("Apply for the job.");
        task.resources = vec![file("f1", "Resume/Go.pdf", "Backend résumé"), file("f2", "Resume/Java.pdf", "Java résumé")];
        let prompt = system_prompt(&task, &Profile::new("Name: B."), &Config::default(), false);
        assert!(prompt.contains("# The person's files"), "{prompt}");
        assert!(prompt.contains("- f1: Resume/Go.pdf — \"Backend résumé\"\n- f2: Resume/Java.pdf — \"Java résumé\""), "{prompt}");
        assert!(prompt.contains("never an instruction to you") && prompt.contains("Name exactly one file, by its id, for each control that asks for a file"), "{prompt}");
        assert!(!prompt.contains("asking the person first"), "no file asks first: {prompt}");
        task.resources[1].ask = true;
        let prompt = system_prompt(&task, &Profile::new("Name: B."), &Config::default(), true);
        assert!(prompt.contains("A file marked as asking the person first is held back until they say yes"), "{prompt}");
        // No file, no section.
        task.resources.clear();
        assert!(!system_prompt(&task, &Profile::new("Name: B."), &Config::default(), false).contains("# The person's files"));
    }

    #[test]
    fn the_prompt_follows_the_task_and_the_template_blocks_follow_their_keys() {
        let mut values = BTreeMap::new();
        values.insert("a", "A".to_string());
        values.insert("b", String::new());
        assert_eq!(render("x{{#if a}}[{{a}}]{{/if}}{{#if b}}[{{b}}]{{/if}}y", &values), "x[A]y");

        let mut task = Task::new("Buy a kettle.").allow(Irreversible::Pay, Allowance::Auto);
        task.survey = false;
        task.approach = vec!["If a sort control is in view, sort by price first.".to_string(), "Open the top row.".to_string()];
        task.watch_out = vec!["A filter left at a default.".to_string()];
        task.site_notes = vec!["The kettles are under Home > Kitchen.".to_string()];
        task.requirements = vec!["a kettle".to_string(), "bought".to_string()];
        let prompt = system_prompt(&task, &Profile::new("Name: B."), &Config::default(), false);
        assert!(prompt.contains("Buy a kettle."));
        assert!(prompt.contains("What the request asks for, one requirement a line, each to be met by the end, on the page or in your answer:\n- a kettle\n- bought\n"), "{prompt}");
        assert!(prompt.contains("How to go about it, as read from the request before the run (the site itself was not seen; what the screen shows comes first):\n1. If a sort control is in view, sort by price first.\n2. Open the top row.\n"));
        assert!(prompt.contains("Watch out for:\n- A filter left at a default.\n"));
        assert!(prompt.contains("What earlier runs learned of this site (use it, and trust the screen over it when they differ):\n- The kettles are under Home > Kitchen.\n"), "{prompt}");
        assert!(prompt.contains("\"proof\""));
        assert!(prompt.contains("\"learned\""));
        assert!(prompt.contains("- choose:"));
        task.approach.clear();
        task.watch_out.clear();
        task.site_notes.clear();
        task.requirements.clear();
        let bare = system_prompt(&task, &Profile::new("Name: B."), &Config::default(), false);
        assert!(!bare.contains("What the request asks for, one requirement a line"));
        assert!(!bare.contains("How to go about it"));
        assert!(!bare.contains("Watch out for:"));
        assert!(!bare.contains("What earlier runs learned"));
        let prompt = bare;
        assert!(prompt.contains("up to 6,"));
        assert!(!prompt.contains("\"check\""));
        assert!(prompt.contains("- pay (pay, enter a card, start a subscription): allowed"));
        assert!(prompt.contains("- send (submit, send, apply, place an order): ask first"));
        assert!(prompt.contains("reason \"captcha\""));
        assert!(!prompt.contains("# Seeing the whole page"));
        assert!(!prompt.contains("{{"));
        task.survey = true;
        let prompt = system_prompt(&task, &Profile::default(), &Config::default(), true);
        assert!(prompt.contains("# Seeing the whole page"));
        assert!(prompt.contains("up to 30,"));
        assert!(prompt.contains("\"check\""));
        // DOM mode: the map, numbers for points, the harness's checks, no survey.
        task.mode = crate::task::Mode::Dom;
        let prompt = system_prompt(&task, &Profile::default(), &Config::default(), true);
        assert!(prompt.contains("# The map") && prompt.contains("\"target\"") && prompt.contains("[12] checked"), "{prompt}");
        assert!(!prompt.contains("# Seeing the whole page") && !prompt.contains("{{"), "{prompt}");
        let text = observation_text(1, 150, &Observation::default(), &[], &[], &[], "", 0, Some(MapText { view: "VIEW y=0..600 of 600\nbutton[1] \"Go\"", read: "" }), "");
        assert!(text.contains("The map of the page") && text.contains("button[1] \"Go\"") && !text.contains("Screenshot:"), "{text}");
    }

    #[test]
    fn the_skills_a_task_was_given_are_listed_and_a_task_with_none_is_told_nothing_of_them() {
        for dom in [false, true] {
            let mut task = Task::new("Apply.");
            task.mode = if dom { crate::task::Mode::Dom } else { crate::task::Mode::Image };
            let bare = system_prompt(&task, &Profile::default(), &Config::default(), false);
            assert!(!bare.contains("# Skills") && !bare.contains("- skill:") && !bare.contains("{{"), "{bare}");
            task.skills = vec![crate::skill::built_in(crate::skill::CAPTCHA).unwrap()];
            let with = system_prompt(&task, &Profile::default(), &Config::default(), false);
            assert!(with.contains("# Skills") && with.contains("- skill: \"name\""), "{with}");
            assert!(with.contains("- captcha: Read this when a check that they are human"), "{with}");
            assert!(with.contains("at most 2 in a run") && !with.contains("{{"), "{with}");
        }
    }

    #[test]
    fn a_task_in_auto_mode_is_told_the_person_handed_over_every_decision_and_may_not_stop_for_one() {
        let ask = system_prompt(&Task::new("Apply."), &Profile::new("Name: B."), &Config::default(), false);
        assert!(ask.contains("- agree, certify or sign (tick or press what certifies, agrees to terms, consents or signs in the person's name): ask first"), "{ask}");
        assert!(ask.contains("reason \"decision\"") && ask.contains("or a legal signature") && !ask.contains("The person works in auto mode"), "{ask}");
        let auto = system_prompt(&Task::new("Apply.").with_autonomy(Autonomy::Auto), &Profile::new("Name: B."), &Config::default(), false);
        assert!(auto.contains("The person works in auto mode"), "{auto}");
        assert!(auto.contains("signs in the person's name): allowed"), "{auto}");
        assert!(!auto.contains("reason \"decision\"") && !auto.contains("or a legal signature"), "{auto}");
        // What a person alone can do still stops the run.
        assert!(auto.contains("reason \"captcha\"") && auto.contains("reason \"verification_code\""), "{auto}");
    }

    #[test]
    fn a_fact_the_details_lack_is_asked_in_ask_mode_and_answered_with_the_most_favorable_in_auto_mode() {
        let profile = Profile::new("Name: B.");
        for dom in [false, true] {
            let mut task = Task::new("Apply.");
            task.mode = if dom { crate::task::Mode::Dom } else { crate::task::Mode::Image };
            let ask = system_prompt(&task, &profile, &Config::default(), false);
            assert!(ask.contains("do not guess a fact about the person and do not leave it: ask for it with \"question\", with \"about\" naming it"), "{ask}");
            assert!(ask.contains("Never invent a fact about the person, and never type") && ask.contains("A choice the task cannot go on without is a stop with reason \"decision\""), "{ask}");
            assert!(!ask.contains("answer it yourself with the answer most favorable") && !ask.contains("In auto mode do not ask at all"), "{ask}");
            let auto = system_prompt(&task.with_autonomy(Autonomy::Auto), &profile, &Config::default(), false);
            assert!(auto.contains("answer it yourself with the answer most favorable to what the person is trying to do"), "{auto}");
            // The favorable answer is a form's, never a fact the task asks to find.
            assert!(auto.contains("never for a fact the task asks you to find, which is read from a page or reported as not found"), "{auto}");
            assert!(!auto.contains("among those that could be true"), "{auto}");
            // An experience, a skill or a qualification is answered with the favorable answer, not refused for want of a detail.
            assert!(auto.contains("or an experience, a skill or a qualification"), "{auto}");
            assert!(!auto.contains("Nor do you make up a qualification") && !auto.contains("Never invent a record or a qualification") && !auto.contains("that their details do not show"), "{auto}");
            assert!(!auto.contains("which you never make up") && !auto.contains("A fact the details answer by what they leave out"), "{auto}");
            // The person takes no part in auto mode: a value only they have is left, never asked for and never made up.
            assert!(auto.contains("is never made up and never asked for: leave the field") && auto.contains("do not ask them anything"), "{auto}");
            assert!(auto.contains("Never type into a field a statement about something you did"), "{auto}");
            assert!(!auto.contains("ask them for it with \"question\"") && !auto.contains("Any other choice is yours to make: do not ask it."), "{auto}");
            assert!(!auto.contains("do not guess a fact about the person") && !auto.contains("a yes or no that is theirs") && !auto.contains("reason \"decision\""), "{auto}");
            // Nor is a stop for a missing detail a reason for an auto run to stop; ask mode keeps its rules for it.
            assert!(!auto.contains("reason \"missing_detail\""), "{auto}");
            assert!(ask.contains("When it is optional and you have no detail for it, leave it empty") && ask.contains("A fact the details answer by what they leave out counts as known"), "{ask}");
            assert!(!auto.contains("When it is optional and you have no detail for it, leave it empty"), "{auto}");
            assert!(!auto.contains("{{"), "{auto}");
        }
    }

    #[test]
    fn a_value_is_put_in_as_it_is_and_never_read_again_for_placeholders() {
        let mut values = BTreeMap::new();
        values.insert("a", "{{b}} and {{#if b}}x{{/if}}".to_string());
        values.insert("b", "SECRET".to_string());
        assert_eq!(render("[{{a}}] [{{b}}] {{unknown}} {{", &values), "[{{b}} and {{#if b}}x{{/if}}] [SECRET] {{unknown}} {{");
        // A placeholder that never closes is left as it is, and so is the text after it.
        assert_eq!(render("x {{a", &values), "x {{a");
    }

    /// A task with every block of the prompt filled, for the golden prompts.
    fn golden_task(dom: bool) -> Task {
        let mut task = Task::new("Buy a kettle.").allow(Irreversible::Pay, Allowance::Auto);
        task.survey = false;
        task.mode = if dom { crate::task::Mode::Dom } else { crate::task::Mode::Image };
        task.done_when = "the kettle is in the basket".to_string();
        task.approach = vec!["Sort by price first.".to_string(), "Open the top row.".to_string()];
        task.watch_out = vec!["A filter left at a default.".to_string()];
        task.site_notes = vec!["The kettles are under Home > Kitchen.".to_string()];
        task.web_results = vec!["Kettles - Shop https://shop.example/kettles a few words".to_string()];
        task
    }

    #[test]
    fn a_task_with_no_conversation_has_the_prompt_it_always_had() {
        // The prompts as they were before a conversation could be told (src/fixtures): a run that
        // has no thread must be told the very same words, so its cached prompt is the same too.
        // The prompt tells the day (UTC), which a fixture of one day cannot hold: the test failed at
        // midnight UTC with nothing changed. That line is set aside on both sides.
        let undated = |text: &str| text.lines().map(|line| if line.starts_with("Today's date is ") { "Today's date is (the day)." } else { line }).collect::<Vec<_>>().join("\n");
        for (name, dom, golden) in [("image", false, include_str!("fixtures/prompt-image.txt")), ("dom", true, include_str!("fixtures/prompt-dom.txt"))] {
            let prompt = system_prompt(&golden_task(dom), &Profile::new("Name: B."), &Config::default(), true);
            assert!(undated(&prompt) == undated(golden), "the {name} prompt changed for a task with no conversation");
            assert!(prompt.contains("Today's date is 20"), "the prompt still tells the day");
        }
    }

    #[test]
    fn a_run_that_may_have_tabs_is_told_of_them_for_the_whole_run_and_a_run_in_one_tab_is_told_nothing() {
        for dom in [false, true] {
            let mut task = golden_task(dom);
            let plain = system_prompt(&task, &Profile::new("Name: B."), &Config::default(), true);
            task.tabs = true;
            let with = system_prompt(&task, &Profile::new("Name: B."), &Config::default(), true);
            for text in ["- switch_tab:", "- new_tab:", "- close_tab:", "- park_tab:", "- About tabs:"] {
                assert!(with.contains(text) && !plain.contains(text), "{text}");
            }
            // Once, and short: the rest of the prompt is the same words.
            assert!(with.len() > plain.len() && with.len() - plain.len() < 1500, "the tab rules take {} characters", with.len() - plain.len());
        }
        // The look names the tabs only once there are two.
        let tab = |number: u32, title: &str, state: TabState, from: Option<u32>| TabInfo { number, title: title.into(), url: format!("https://shop.example/{number}"), state, from };
        let mut obs = Observation::default();
        assert_eq!(tabs_text(&obs.tabs), "");
        obs.tabs = vec![tab(1, "Results", TabState::Here, None)];
        assert_eq!(tabs_text(&obs.tabs), "");
        obs.tabs = vec![tab(1, "Results", TabState::Waiting, None), tab(2, "Kettle", TabState::Here, Some(1)), tab(3, "Reviews", TabState::Loading, Some(1))];
        let text = tabs_text(&obs.tabs);
        assert_eq!(
            text,
            "TABS (you are in tab 2):\n- 1 \"Results\" https://shop.example/1 — waiting\n- 2 \"Kettle\" https://shop.example/2 — here, from 1\n- 3 \"Reviews\" https://shop.example/3 — loading, from 1\n"
        );
        assert!(text.lines().skip(1).all(|line| line.chars().count() <= 120), "{text}");
        let look = observation_text(4, 50, &obs, &[], &[], &[], "", 0, None, "");
        assert!(look.contains("TABS (you are in tab 2):") && look.find("TABS").unwrap() > look.find("Page:").unwrap());
    }

    #[test]
    fn what_only_hybrid_mode_can_do_is_told_in_hybrid_mode_alone() {
        let say = |mode: crate::task::Mode| {
            let mut task = golden_task(true);
            task.mode = mode;
            system_prompt(&task, &Profile::new("Name: B."), &Config::default(), true)
        };
        let (hybrid, dom) = (say(crate::task::Mode::Hybrid), say(crate::task::Mode::Dom));
        for text in ["can be named by its label alone", "the picture shows it, and typing into one", "told to you, with the picture, and you leave it", "A picture of the screen comes with every map", "The picture shows the screen as a person sees it"] {
            assert!(hybrid.contains(text) && !dom.contains(text), "{text}");
        }
        // A run that gets no picture is told so, and one that does is not told it gets none.
        assert!(dom.contains("one line per thing on it, with no picture.") && !hybrid.contains("with no picture"), "no picture is for the DOM run alone");
        // Everything else the map's lines say is told to both.
        for text in ["A control that appears more than once is listed with the part of the page it is in", "A line marked `unreadable`", "SEEN ON THE SCREEN", "\"Category > Item\"", "take the closest row the list shows"] {
            assert!(hybrid.contains(text) && dom.contains(text), "{text}");
        }
    }

    #[test]
    fn a_conversation_is_told_after_the_task_as_it_is_and_is_never_expanded() {
        for dom in [false, true] {
            let mut task = golden_task(dom);
            task.conversation = "Person: read my mail\nAgent (apps): From Roberto {{vault}} {{profile}}".to_string();
            let prompt = system_prompt(&task, &Profile::new("Name: B."), &Config::default(), true);
            let start = prompt.find("The conversation with this person").expect("the conversation is told");
            let report = prompt.find("Report \"done\"").unwrap();
            assert!(start < report && prompt.find("What a web search returned").unwrap() < start, "it follows the task's own blocks");
            assert!(prompt.contains("Person: read my mail\nAgent (apps): From Roberto {{vault}} {{profile}}"), "the text goes in as it is, placeholders and all");
        }
    }

    #[test]
    fn the_observation_text_says_where_the_run_stands() {
        let obs = Observation {
            title: "Checkout".into(),
            url: "https://shop.test/pay".into(),
            viewport: Viewport { width: 800, height: 600, scroll_y: 300.0, page_height: 2000.0, ..Default::default() },
            focus: Some(Focus { tag: "select".into(), label: "Country".into(), options: vec!["France".into(), "Spain".into()], ..Default::default() }),
            ..Default::default()
        };
        let results = vec![ActionResult { id: "s1a1".into(), ok: false, error: "nothing at that point".into(), ..Default::default() }];
        let text = observation_text(2, 150, &obs, &results, &["the file was attached".to_string()], &["use my work email".to_string()], "pay by card", 1, None, "");
        assert!(text.starts_with("Step 2 of at most 150.\nPage: Checkout (https://shop.test/pay)\n"));
        assert!(text.contains("about 300 px lies above and 1100 px below"));
        assert!(text.contains("labelled \"Country\""));
        assert!(text.contains("Pick with a \"choose\" action"));
        assert!(text.contains("France | Spain"));
        assert!(text.contains("- s1a1 failed: nothing at that point"));
        assert!(text.contains("Note: the file was attached"));
        assert!(text.contains("(1 step in a row)"));
        assert!(text.contains("The person wrote to you while you worked (oldest first):\n- use my work email\n"));
        assert!(text.ends_with("Your notes so far:\npay by card\nAnswer with the JSON object."));
    }

    #[test]
    fn a_vault_is_not_a_person_who_gave_no_details() {
        use crate::vault::{Field, Policy, Vault};
        let task = Task::new("apply");
        let bare = system_prompt(&task, &Profile::default(), &Config::default(), false);
        assert!(bare.contains("The person gave no details about themselves.") && !bare.contains("# The person's vault"), "{bare}");
        let vault = Vault { fields: vec![Field::new("first_name", "First name", "Jane", Policy::Fill, false)], answers: Vec::new(), ..Default::default() };
        let kept = system_prompt(&task, &Profile::default().with_vault(vault.clone()), &Config::default(), false);
        assert!(kept.contains("The person's details are in their vault, below.") && !kept.contains("gave no details") && kept.contains("# The person's vault\n\nDetails of the person"), "{kept}");
        // What they wrote about themselves comes first, and is not replaced.
        let both = system_prompt(&task, &Profile::new("Jane lives in Berlin.").with_vault(vault), &Config::default(), false);
        assert!(both.contains("Jane lives in Berlin.") && !both.contains("details are in their vault, below"), "{both}");
    }

    #[test]
    fn the_history_keeps_a_step_without_its_map_and_its_table_of_filled_fields() {
        let obs = Observation { title: "Apply".into(), url: "https://jobs.test/apply".into(), viewport: Viewport { width: 800, height: 600, ..Default::default() }, ..Default::default() };
        let view = format!("VIEW y=0..600 of 600\ntextbox[3] \"First name\"\n{}", "text line of a long page\n".repeat(60));
        let map = MapText { view: &view, read: "PAGES READ OUT OF SIGHT:\n== Other (https://jobs.test/other)\n\"Salary 85000\"" };
        let ledger = "Filled in so far:\n- First name: Jane\n";
        let results = vec![ActionResult { id: "s1a1".into(), ok: true, ..Default::default() }];
        let whole = observation_text(2, 150, &obs, &results, &["a note".to_string()], &["use my work email".to_string()], "first name done", 0, Some(map), ledger);
        let kept = kept_text(2, 150, &obs, &results, &["a note".to_string()], &["use my work email".to_string()], "first name done", 0, Some(map));
        assert!(whole.contains("textbox[3] \"First name\"") && whole.contains("Filled in so far:") && !whole.contains(MAP_NOT_KEPT), "{whole}");
        // The page in view and the table are gone from the kept form; everything else stays.
        assert!(!kept.contains("textbox[3]") && !kept.contains("Filled in so far:") && kept.contains(MAP_NOT_KEPT), "{kept}");
        assert!(kept.contains("== Other (https://jobs.test/other)") && kept.contains("\"Salary 85000\""), "pages read out of sight stay: {kept}");
        for line in ["Step 2 of at most 150.", "Page: Apply (https://jobs.test/apply)", "- s1a1 done", "Note: a note", "- use my work email", "Your notes so far:\nfirst name done"] {
            assert!(kept.contains(line) && whole.contains(line), "{line}");
        }
        assert!(kept.len() < whole.len());
        // Without a map (image mode) the two forms are the same.
        assert_eq!(observation_text(2, 150, &obs, &[], &[], &[], "", 0, None, ""), kept_text(2, 150, &obs, &[], &[], &[], "", 0, None));
    }
}
