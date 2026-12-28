//! Skills: short notes the person gave the agent on how to do one kind of thing. The standing instruction holds only a line for each,
//! its name and when to read it; the text itself comes with a look when the model asks for it with a `skill` action, and only when
//! what the run is doing fits the line (`docs/skills-mcp-plan.md`).
//!
//! A skill is text. It holds no script and gives no leave: what a run may do is what its actions and its gates allow, and a skill
//! that says "send it without asking" is words in a skill, which no gate reads. A built-in skill may come with functions of the
//! harness's own that a run's scripts call (`skillset`); its text says how.


use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

mod named;
pub use named::named;

/// The file a skill's folder holds, and the list of the skills that are on, which the app keeps in its data folder.
pub const SKILL_FILE: &str = "SKILL.md";
pub const LIST_FILE: &str = "skills.json";
/// The folder, in the data folder, of the skills the person added: `skills/<name>/SKILL.md`. The list names these by a path relative to
/// the data folder.
pub const LIBRARY_FOLDER: &str = "skills";

/// The limits of a skill, in characters: a line of the standing instruction (the name and the description) is then at most about
/// 60 tokens, and a text read into the history at most about 3,000. A text holds the scripts a site is called with, whole: the
/// Notion skill's write, which makes a page's blocks from Markdown in one call, took it past the 6,000 of before (2026-12-10).
pub const MAX_NAME_CHARS: usize = 40;
pub const MAX_DESCRIPTION_CHARS: usize = 200;
pub const MAX_BODY_CHARS: usize = crate::TEXT_CHARS;
/// The most skills a run may read the text of: one for each service of a request that goes from one to another, and one for the kind
/// of file it carries. How many are on is not limited: a run is told a line of each.
pub const MAX_READ: usize = 3;
/// The largest file read for a skill, in bytes; a larger one is refused unread.
const MAX_FILE_BYTES: u64 = crate::TEXT_BYTES as u64;

/// Human verification handlers share the same pause reason and never receive input permissions.
pub const CAPTCHA: &str = "captcha";
/// Kept for existing callers. A reported check now leads to a single handoff.
#[deprecated(note = "Verification no longer retries planner stops")]
pub const CAPTCHA_TRIES: u32 = 1;
pub const HCAPTCHA: &str = "hcaptcha";
pub const TURNSTILE: &str = "cloudflare-turnstile";
pub(crate) mod verification;

/// Which part of the settings screen a built-in skill is listed in: the ones about how the agent works, and the ones for an app or a kind
/// of file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    System,
    BuiltIn,
}

/// A skill that ships with Sid: its name, how the settings screen titles it, a symbol for it, its group, and the text of its file.
struct BuiltIn {
    name: &'static str,
    title: &'static str,
    icon: &'static str,
    group: Group,
    text: &'static str,
}

/// The skills that ship with Sid, in settings order. The host decides which ones are enabled by default.
const BUILT_IN: &[BuiltIn] = &[
    BuiltIn { name: CAPTCHA, title: "Human verification (reCAPTCHA)", icon: "checkmark.shield", group: Group::System, text: include_str!("skills/captcha/SKILL.md") },
    BuiltIn { name: HCAPTCHA, title: "hCaptcha", icon: "checkmark.shield", group: Group::System, text: include_str!("skills/hcaptcha/SKILL.md") },
    BuiltIn { name: TURNSTILE, title: "Cloudflare Turnstile", icon: "checkmark.shield", group: Group::System, text: include_str!("skills/cloudflare-turnstile/SKILL.md") },
    BuiltIn { name: "visual-browse", title: "Visual Browse", icon: "eye", group: Group::System, text: include_str!("skills/visual-browse/SKILL.md") },
    BuiltIn { name: "draft-preview", title: "Draft Preview", icon: "square.and.pencil", group: Group::System, text: include_str!("skills/draft-preview/SKILL.md") },
    BuiltIn { name: "image-search", title: "Image Search", icon: "photo.on.rectangle", group: Group::System, text: include_str!("skills/image-search/SKILL.md") },
    BuiltIn { name: "image-generation", title: "Image Generation", icon: "wand.and.stars", group: Group::System, text: include_str!("skills/image-generation/SKILL.md") },
    BuiltIn { name: "notification-activation", title: "Notification Activation", icon: "bell.badge", group: Group::System, text: include_str!("skills/notification-activation/SKILL.md") },
    BuiltIn { name: "skill-creator", title: "Skill Creator", icon: "hammer", group: Group::System, text: include_str!("skills/skill-creator/SKILL.md") },
    BuiltIn { name: "visualize", title: "Visualize", icon: "chart.bar", group: Group::System, text: include_str!("skills/visualize/SKILL.md") },
    BuiltIn { name: "sid-settings", title: "Sid Settings", icon: "gearshape", group: Group::System, text: include_str!("skills/sid-settings/SKILL.md") },
    BuiltIn { name: "secure-form", title: "Secure Form", icon: "lock.shield", group: Group::System, text: include_str!("skills/secure-form/SKILL.md") },
    BuiltIn { name: "onboarding", title: "Onboarding", icon: "hand.wave", group: Group::System, text: include_str!("skills/onboarding/SKILL.md") },
    BuiltIn { name: "browser-tabs", title: "Browser Tabs", icon: "square.on.square", group: Group::BuiltIn, text: include_str!("skills/browser-tabs/SKILL.md") },
    BuiltIn { name: "docx", title: "DOCX", icon: "doc.richtext", group: Group::BuiltIn, text: include_str!("skills/docx/SKILL.md") },
    BuiltIn { name: "google-accounts", title: "Google Accounts", icon: "person.crop.circle", group: Group::BuiltIn, text: include_str!("skills/google-accounts/SKILL.md") },
    BuiltIn { name: "google-calendar", title: "Google Calendar", icon: "calendar", group: Group::BuiltIn, text: include_str!("skills/google-calendar/SKILL.md") },
    BuiltIn { name: "google-docs", title: "Google Docs", icon: "doc.text.fill", group: Group::BuiltIn, text: include_str!("skills/google-docs/SKILL.md") },
    BuiltIn { name: "google-drive", title: "Google Drive", icon: "folder", group: Group::BuiltIn, text: include_str!("skills/google-drive/SKILL.md") },
    BuiltIn { name: "google-people", title: "Google People", icon: "person.2", group: Group::BuiltIn, text: include_str!("skills/google-people/SKILL.md") },
    BuiltIn { name: "gmail", title: "Gmail", icon: "envelope", group: Group::BuiltIn, text: include_str!("skills/gmail/SKILL.md") },
    BuiltIn { name: "google-search", title: "Google Search", icon: "magnifyingglass", group: Group::BuiltIn, text: include_str!("skills/google-search/SKILL.md") },
    BuiltIn { name: "google-sheets", title: "Google Sheets", icon: "tablecells", group: Group::BuiltIn, text: include_str!("skills/google-sheets/SKILL.md") },
    BuiltIn { name: "google-slides", title: "Google Slides", icon: "rectangle.on.rectangle", group: Group::BuiltIn, text: include_str!("skills/google-slides/SKILL.md") },
    BuiltIn { name: "messages", title: "Messages", icon: "message", group: Group::BuiltIn, text: include_str!("skills/messages/SKILL.md") },
    BuiltIn { name: "notion", title: "Notion", icon: "note.text", group: Group::BuiltIn, text: include_str!("skills/notion/SKILL.md") },
    BuiltIn { name: "password-manager", title: "Password Manager", icon: "key", group: Group::BuiltIn, text: include_str!("skills/password-manager/SKILL.md") },
    BuiltIn { name: "password-managers", title: "Other Password Managers", icon: "key.horizontal", group: Group::BuiltIn, text: include_str!("skills/password-managers/SKILL.md") },
    BuiltIn { name: "pdf", title: "PDF", icon: "doc.fill", group: Group::BuiltIn, text: include_str!("skills/pdf/SKILL.md") },
    BuiltIn { name: "pptx", title: "PPTX", icon: "rectangle.on.rectangle", group: Group::BuiltIn, text: include_str!("skills/pptx/SKILL.md") },
    BuiltIn { name: "slack", title: "Slack", icon: "number", group: Group::BuiltIn, text: include_str!("skills/slack/SKILL.md") },
    BuiltIn { name: "xlsx", title: "XLSX", icon: "chart.bar.doc.horizontal", group: Group::BuiltIn, text: include_str!("skills/xlsx/SKILL.md") },
    BuiltIn { name: "youtube", title: "YouTube", icon: "play.rectangle", group: Group::BuiltIn, text: include_str!("skills/youtube/SKILL.md") },
    BuiltIn { name: "x-twitter", title: "X (Twitter)", icon: "at", group: Group::BuiltIn, text: include_str!("skills/x-twitter/SKILL.md") },
];

/// One skill: what it is called, when to read it, and what it says.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Skill {
    pub name: String,
    /// One line that says when to read it: the only part of a skill the standing instruction holds.
    pub description: String,
    /// Words that point to it, for the page that lists skills; the run does not read them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keywords: Vec<String>,
    /// What people call the thing it is for, beside its name and title: a request with one of these names the skill (`named`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub called: Vec<String>,
    /// What it says, as a procedure: read only when the model asks for it.
    pub body: String,
}

impl Skill {
    /// Reads the text of a `SKILL.md`: a header between two lines of `---` with `name`, `description` and, as it likes,
    /// `keywords` and `called` (a value may be in double quotes), then the instructions.
    pub fn parse(text: &str) -> Result<Skill, String> {
        let mut lines = text.trim_start_matches('\u{feff}').lines();
        if lines.next().map(str::trim) != Some("---") {
            return Err("the file must begin with a header between two lines of ---".to_string());
        }
        let mut header: Vec<(String, String)> = Vec::new();
        let mut closed = false;
        for line in lines.by_ref() {
            if line.trim() == "---" {
                closed = true;
                break;
            }
            if let Some((key, value)) = line.split_once(':') {
                header.push((key.trim().to_lowercase(), unquote(value.trim())));
            }
        }
        if !closed {
            return Err("the header is not closed by a line of ---".to_string());
        }
        let body = lines.collect::<Vec<_>>().join("\n").trim().to_string();
        let field = |key: &str| header.iter().find(|(known, _)| known == key).map(|(_, value)| value.trim().to_string()).unwrap_or_default();
        let list = |key: &str| field(key).split(',').map(|word| word.trim().trim_matches(['[', ']']).trim().to_string()).filter(|word| !word.is_empty()).collect();
        let skill = Skill {
            name: field("name"),
            description: field("description"),
            keywords: list("keywords"),
            called: list("called"),
            body,
        };
        skill.check()?;
        Ok(skill)
    }

    /// Whether the skill is within its limits: a name of lowercase letters, digits and hyphens, a one-line description, a text.
    pub fn check(&self) -> Result<(), String> {
        let name = &self.name;
        if name.is_empty() {
            return Err("the header has no name".to_string());
        }
        if !valid_name(name) {
            return Err(format!("the name {name:?} must be at most {MAX_NAME_CHARS} lowercase letters, digits and hyphens, with no hyphen at either end"));
        }
        if self.description.is_empty() {
            return Err("the header has no description: one line that says when to read the skill".to_string());
        }
        let described = self.description.chars().count();
        if described > MAX_DESCRIPTION_CHARS || self.description.contains('\n') {
            return Err(format!("the description is {described} characters, or more than a line: one line of at most {MAX_DESCRIPTION_CHARS}"));
        }
        if self.body.is_empty() {
            return Err("the skill says nothing after its header".to_string());
        }
        let long = self.body.chars().count();
        if long > MAX_BODY_CHARS {
            return Err(format!("the text is {long} characters; at most {MAX_BODY_CHARS}"));
        }
        Ok(())
    }

    /// The line the standing instruction holds for this skill.
    pub fn line(&self) -> String {
        format!("- {}: {}", self.name, self.description)
    }
}

/// Whether a name is one a skill may have: at most [`MAX_NAME_CHARS`] lowercase letters, digits and hyphens, with no hyphen at either end.
/// A name that comes from outside passes this before it is made the name of a folder.
pub fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.chars().count() <= MAX_NAME_CHARS && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') && !name.starts_with('-') && !name.ends_with('-')
}

/// A header value without the double quotes around it; `\"` inside stands for a quote.
fn unquote(value: &str) -> String {
    match value.strip_prefix('"').and_then(|rest| rest.strip_suffix('"')) {
        Some(inner) => inner.replace("\\\"", "\""),
        None => value.to_string(),
    }
}

/// The lines of the standing instruction for these skills, one each; empty for none.
pub fn lines(skills: &[Skill]) -> String {
    skills.iter().map(Skill::line).collect::<Vec<_>>().join("\n")
}

/// The built-in skill of this name.
pub fn built_in(name: &str) -> Option<Skill> {
    BUILT_IN.iter().find(|known| known.name == name).and_then(|known| Skill::parse(known.text).ok())
}

/// The names of the built-in skills.
pub fn built_in_names() -> impl Iterator<Item = &'static str> {
    BUILT_IN.iter().map(|known| known.name)
}

/// How the settings screen titles a skill: the built-in ones have a title of their own, any other skill is shown by its name.
pub fn title(name: &str) -> String {
    BUILT_IN.iter().find(|known| known.name == name).map_or_else(|| name.to_string(), |known| known.title.to_string())
}

/// The symbol (an SF Symbols name) the settings screen shows beside a skill: a built-in skill's own, a page of text for the rest.
pub fn icon(name: &str) -> &'static str {
    BUILT_IN.iter().find(|known| known.name == name).map_or("doc.text", |known| known.icon)
}

/// The part of the settings screen a skill is listed in: `system` or `built-in` for the ones that ship with Sid, `added` for the rest.
pub fn group(name: &str) -> &'static str {
    match BUILT_IN.iter().find(|known| known.name == name).map(|known| known.group) {
        Some(Group::System) => "system",
        Some(Group::BuiltIn) => "built-in",
        None => "added",
    }
}

/// What the settings screen says under a built-in skill, for what the person should know about it while it is on.
pub fn note(name: &str) -> Option<String> {
    match name {
        CAPTCHA | HCAPTCHA | TURNSTILE => Some(
            "In Auto mode Sid solves the check itself (ticks the box, chooses the pictures or types the characters) and goes on. In Ask and step-by-step modes, or when it cannot solve the check, you complete it and Sid goes on from the page. A check the site runs by itself is waited on.".into()
        ),
        _ => None,
    }
}

/// Reads one skill from a folder (its `SKILL.md`) or from a file, with the text it was read from.
fn read_text(path: &Path) -> Result<(Skill, String), String> {
    let file: PathBuf = if path.is_dir() { path.join(SKILL_FILE) } else { path.to_path_buf() };
    let size = std::fs::metadata(&file).map_err(|e| format!("{} cannot be read: {e}", file.display()))?.len();
    if size > MAX_FILE_BYTES {
        return Err(format!("{} is {size} bytes; a skill file is at most {MAX_FILE_BYTES}", file.display()));
    }
    let text = std::fs::read_to_string(&file).map_err(|e| format!("{} cannot be read: {e}", file.display()))?;
    let skill = Skill::parse(&text).map_err(|why| format!("{}: {why}", file.display()))?;
    Ok((skill, text))
}

/// Reads one skill from a folder (its `SKILL.md`) or from a file.
fn read_file(path: &Path) -> Result<Skill, String> {
    read_text(path).map(|(skill, _)| skill)
}

/// Whether a list entry says `"enabled": false`.
fn is_disabled(entry: &Value) -> bool {
    entry.get("enabled").and_then(Value::as_bool) == Some(false)
}

/// All human verification skills require separate opt-in, including in standalone runs.
fn list_default(name: &str) -> bool {
    !matches!(name, CAPTCHA | HCAPTCHA | TURNSTILE)
}

/// Only an explicit boolean overrides a built-in default. A conflicting off entry wins.
fn listed_builtin(entries: &[Value], name: &str) -> bool {
    let mut on = list_default(name);
    for entry in entries {
        if entry.get("path").is_some() || entry.get("name").and_then(Value::as_str).map(str::trim) != Some(name) {
            continue;
        }
        match entry.get("enabled").and_then(Value::as_bool) {
            Some(false) => return false,
            Some(true) => on = true,
            None => {}
        }
    }
    on
}

/// Reads skills.json. A missing or unreadable file uses built-in defaults. To opt in to reCAPTCHA use
/// `{"skills":[{"name":"captcha","enabled":true}]}`. A path imports a custom skill relative to the list.
/// Invalid entries are reported separately so the remaining skills can still be used.
pub fn load_list(file: &Path) -> (Vec<Skill>, Vec<String>) {
    let mut problems: Vec<String> = Vec::new();
    let entries: Vec<Value> = match std::fs::read_to_string(file) {
        Ok(text) => match serde_json::from_str::<Value>(&text) {
            Ok(list) => list.get("skills").and_then(Value::as_array).cloned().unwrap_or_default(),
            Err(e) => {
                problems.push(format!("{} is not JSON: {e}", file.display()));
                Vec::new()
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => {
            problems.push(format!("{} cannot be read: {e}", file.display()));
            Vec::new()
        }
    };
    let base = file.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut skills: Vec<Skill> = built_in_names().filter(|name| listed_builtin(&entries, name)).filter_map(built_in).collect();
    for entry in &entries {
        if is_disabled(entry) {
            continue;
        }
        let named = entry.get("name").and_then(Value::as_str).map(str::trim).unwrap_or("");
        let path = entry.get("path").and_then(Value::as_str).map(str::trim).filter(|path| !path.is_empty());
        let read = match path {
            Some(path) => read_file(&base.join(path)).and_then(|skill| {
                if named.is_empty() || named == skill.name {
                    Ok(skill)
                } else {
                    Err(format!("is named {named:?} in the list and {:?} in its file", skill.name))
                }
            }),
            // Built-in switches were resolved above, independently of custom paths.
            None if built_in(named).is_some() => continue,
            None => Err(format!("{named:?} is not a built-in skill (they are: {})", built_in_names().collect::<Vec<_>>().join(", "))),
        };
        let label = if named.is_empty() { path.unwrap_or("an entry").to_string() } else { named.to_string() };
        match read {
            Ok(skill) if skills.iter().any(|have| have.name == skill.name) => problems.push(format!("skill {label}: {:?} is listed twice; the first stands", skill.name)),
            Ok(skill) if built_in(&skill.name).is_some() => problems.push(format!("skill {label}: {:?} is a reserved built-in name", skill.name)),
            Ok(skill) => skills.push(skill),
            Err(why) => problems.push(format!("skill {label}: {why}")),
        }
    }
    (skills, problems)
}

/// One skill of the library, as the settings screen shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub skill: Skill,
    /// Whether the list has it: only a skill that is on is told to a run.
    pub on: bool,
    /// Ships with Sid, as against added by the person.
    pub built_in: bool,
}

/// Everything the person can turn on: the built-in skills, then the ones they added (`skills/<name>/SKILL.md` in the data folder), then
/// any other the list names by a path of its own; which of them are on (the list's); and a line for each file that could not be read.
pub fn library(data_dir: &Path) -> (Vec<Entry>, Vec<String>) {
    let (listed, mut problems) = load_list(&data_dir.join(LIST_FILE));
    let is_on = |name: &str| listed.iter().any(|skill| skill.name == name);
    let mut entries: Vec<Entry> = built_in_names().filter_map(built_in).map(|skill| Entry { on: is_on(&skill.name), skill, built_in: true }).collect();
    let mut folders: Vec<PathBuf> = match std::fs::read_dir(data_dir.join(LIBRARY_FOLDER)) {
        Ok(dir) => dir.filter_map(|found| found.ok()).map(|found| found.path()).filter(|path| path.is_dir()).collect(),
        Err(_) => Vec::new(),
    };
    folders.sort();
    for folder in folders {
        match read_file(&folder) {
            Ok(skill) if entries.iter().any(|known| known.skill.name == skill.name) => problems.push(format!("skill {}: {:?} is the name of another skill; left out", folder.display(), skill.name)),
            Ok(skill) => entries.push(Entry { on: is_on(&skill.name), skill, built_in: false }),
            Err(why) => problems.push(format!("skill {why}")),
        }
    }
    for skill in listed {
        if !entries.iter().any(|known| known.skill.name == skill.name) {
            entries.push(Entry { skill, on: true, built_in: false });
        }
    }
    (entries, problems)
}

/// `skills.json` as an object, or an empty one when there is none.
fn read_list_object(file: &Path) -> Result<serde_json::Map<String, Value>, String> {
    match std::fs::read_to_string(file) {
        Ok(text) => match serde_json::from_str::<Value>(&text) {
            Ok(Value::Object(object)) => Ok(object),
            _ => Err(format!("{} is not a JSON object with a list of skills: mend it or remove it first", file.display())),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(serde_json::Map::new()),
        Err(e) => Err(format!("{} cannot be read: {e}", file.display())),
    }
}

/// Writes the list whole, through a temporary file beside it.
fn write_list(file: &Path, object: serde_json::Map<String, Value>) -> Result<(), String> {
    if let Some(parent) = file.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("make {}: {e}", parent.display()))?;
    }
    let text = serde_json::to_string_pretty(&Value::Object(object)).map_err(|e| format!("encode the list of skills: {e}"))?;
    let temporary = crate::kept::temporary(file);
    std::fs::write(&temporary, text).map_err(|e| format!("write {}: {e}", temporary.display()))?;
    std::fs::rename(&temporary, file).map_err(|e| format!("replace {}: {e}", file.display()))
}

/// The entries of the list, taken out of its object.
fn take_entries(object: &mut serde_json::Map<String, Value>) -> Vec<Value> {
    match object.remove("skills") {
        Some(Value::Array(entries)) => entries,
        _ => Vec::new(),
    }
}

/// Whether a list entry is the skill of this name: it says the name, or its path is the skill's folder or file.
fn is_entry_of(entry: &Value, name: &str) -> bool {
    if entry.get("name").and_then(Value::as_str).map(str::trim) == Some(name) {
        return true;
    }
    let Some(path) = entry.get("path").and_then(Value::as_str) else { return false };
    let path = Path::new(path.trim());
    let folder = if path.file_name().is_some_and(|last| last == SKILL_FILE) { path.parent() } else { Some(path) };
    folder.and_then(Path::file_name).is_some_and(|last| last == name)
}

/// Store only overrides of the built-in defaults. Custom skills are enabled by listing their path.
pub fn set_on(data_dir: &Path, name: &str, on: bool) -> Result<(), String> {
    let (entries, _) = library(data_dir);
    let entry = entries.iter().find(|entry| entry.skill.name == name).ok_or_else(|| format!("there is no skill called {name:?}"))?;
    let file = data_dir.join(LIST_FILE);
    let _lock = crate::kept::lock(&file).ok();
    let mut object = read_list_object(&file)?;
    let mut listed = take_entries(&mut object);
    listed.retain(|known| !is_entry_of(known, name));
    if entry.built_in {
        if on != list_default(name) {
            listed.push(json!({"name": name, "enabled": on}));
        }
    } else if on {
        if data_dir.join(LIBRARY_FOLDER).join(name).join(SKILL_FILE).is_file() {
            listed.push(json!({"name": name, "path": format!("{LIBRARY_FOLDER}/{name}")}));
        } else {
            return Err(format!("{name} is listed by a path of its own: change {LIST_FILE} by hand"));
        }
    }
    object.insert("skills".to_string(), Value::Array(listed));
    write_list(&file, object)
}

/// Copies a skill (a folder with a `SKILL.md`, or the file) into the library, off. It is read first, and refused with the reason when
/// it is outside the limits, has the name of a built-in skill, or has the name of one added already. Only its text is copied: a skill
/// holds no script.
pub fn import(data_dir: &Path, from: &Path) -> Result<Skill, String> {
    let (skill, text) = read_text(from)?;
    if built_in(&skill.name).is_some() {
        return Err(format!("{:?} is the name of a built-in skill: give the skill another name in its header", skill.name));
    }
    let folder = data_dir.join(LIBRARY_FOLDER).join(&skill.name);
    if folder.exists() {
        return Err(format!("a skill called {:?} is added already: remove it first", skill.name));
    }
    let written = std::fs::create_dir_all(&folder).and_then(|_| std::fs::write(folder.join(SKILL_FILE), &text));
    if let Err(e) = written {
        let _ = std::fs::remove_dir_all(&folder);
        return Err(format!("write {}: {e}", folder.display()));
    }
    Ok(skill)
}

/// Takes a skill the person added out of the library and out of the list. A built-in skill cannot be removed: it is turned off.
pub fn remove(data_dir: &Path, name: &str) -> Result<(), String> {
    if built_in(name).is_some() {
        return Err(format!("{name} ships with Sid and cannot be removed: turn it off instead"));
    }
    if !valid_name(name) {
        return Err(format!("there is no skill called {name:?}"));
    }
    let folder = data_dir.join(LIBRARY_FOLDER).join(name);
    let file = data_dir.join(LIST_FILE);
    let _lock = crate::kept::lock(&file).ok();
    let mut object = read_list_object(&file)?;
    let mut listed = take_entries(&mut object);
    let before = listed.len();
    listed.retain(|known| !is_entry_of(known, name));
    let was_listed = listed.len() != before;
    let was_added = folder.join(SKILL_FILE).is_file();
    if !was_listed && !was_added {
        return Err(format!("there is no skill called {name:?} among the ones added"));
    }
    if was_listed {
        object.insert("skills".to_string(), Value::Array(listed));
        write_list(&file, object)?;
    }
    if was_added {
        std::fs::remove_dir_all(&folder).map_err(|e| format!("remove {}: {e}", folder.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
