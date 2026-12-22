//! Plans of pages the person has already had filled, kept between runs, so that a page seen again is not
//! planned again by the driving model.
//!
//! The model is asked for a plan of every page: about five seconds a call, and in a ten-page application the
//! driving model is half the run. Most of what it plans is the same each time: the same hosted form, the same
//! controls, the same details of the same person. When a plan carried a page to the next one (every batch
//! checked, the click that goes on confirmed by the screen), the run keeps what the model answered; the next
//! time the same page comes in the same state (`page_key`), that answer is made again with the page's own
//! numbers, and the model is not asked. The plan then goes through everything a plan of the model's goes
//! through: the numbers are found again by what the controls are (`anchor.rs`), the click that goes on is held
//! or let go as the person's settings say, every batch is checked, and a plan that does not hold is given up and
//! the model looks, as it would have.
//!
//! What is kept is only what is safe to type again. A text the model typed is kept only when it is the person's
//! own (found in their details); a password the model made up is never kept; a choice is kept only when it is
//! yes, no, or something in their details; a plan with any other kind of action (a navigation, a read of
//! another page) is not kept. The details are looked at again when the plan is made again, so a change in them
//! is a plan not made. A plan is data in a file the person can read and delete, a hint tried first and never a
//! rule: one that fails more than it worked is dropped.

mod filled;

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::action::Target;
use crate::anchor;
use crate::page::PageMap;
use crate::profile::Profile;
use crate::task::Resource;

/// The most plans kept.
const MAX_PLANS: usize = 300;
/// The most nodes of a page its key is made of.
const MAX_KEY_NODES: usize = 400;
/// The most characters of a name its key keeps.
const MAX_NAME_CHARS: usize = 80;
/// The longest text a plan may type again, and the most words a text may be of for each of its words to be
/// found in the person's details instead of the whole of it.
const MAX_TEXT_CHARS: usize = 40;
const MAX_TEXT_WORDS: usize = 3;

/// One plan kept.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    /// The site it was made on: the last two labels of its host.
    pub site: String,
    /// The page, as it was when the plan was made (`page_key`).
    pub key: String,
    /// What the model answered for the page, cut to what can be made again: its line for the person and its
    /// actions, as the model wrote them (numbers of the map it saw).
    pub reply: String,
    /// The controls those numbers named, by what they are, to find them on another map.
    #[serde(default)]
    pub identities: BTreeMap<u32, Target>,
    /// How many times it carried a page on, and how many times it did not hold after.
    #[serde(default)]
    pub ok: u32,
    #[serde(default)]
    pub fail: u32,
    /// The day it was last kept or given up, as `2026-10-28`.
    #[serde(default)]
    pub at: String,
}

/// The plans of every site.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Plans {
    #[serde(default)]
    pub plans: Vec<Plan>,
}

impl Plans {
    /// The plan that carried this page on, when it has done so more often than it failed.
    pub fn find(&self, site: &str, key: &str) -> Option<&Plan> {
        if site.is_empty() || key.is_empty() {
            return None;
        }
        self.plans.iter().find(|plan| plan.site == site && plan.key == key && plan.ok > plan.fail)
    }

    /// Takes in what a run learned: the same page adds its counts and keeps the newest plan that worked, a new
    /// page is added; what has failed as often as it worked is dropped, and the oldest go past the most kept.
    pub fn merge(&mut self, learned: &[Plan]) {
        for new in learned {
            match self.plans.iter_mut().find(|had| had.site == new.site && had.key == new.key) {
                Some(had) => {
                    had.ok += new.ok;
                    had.fail += new.fail;
                    if new.ok > 0 && !new.reply.is_empty() {
                        had.reply = new.reply.clone();
                        had.identities = new.identities.clone();
                    }
                    if new.at > had.at {
                        had.at = new.at.clone();
                    }
                }
                None => self.plans.push(new.clone()),
            }
        }
        self.plans.retain(|plan| plan.ok > plan.fail && !plan.reply.is_empty());
        self.plans.sort_by(|a, b| b.at.cmp(&a.at));
        self.plans.truncate(MAX_PLANS);
    }
}

/// The plans as the file holds them; an unreadable or missing file is none.
pub fn load(path: &std::path::Path) -> Plans {
    std::fs::read_to_string(path).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

/// Writes the plans, whole, through a temporary file beside it.
pub fn save(path: &std::path::Path, plans: &Plans) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("make {}: {e}", parent.display()))?;
    }
    let text = serde_json::to_string_pretty(plans).map_err(|e| format!("encode the plans: {e}"))?;
    let temporary = crate::kept::temporary(path);
    std::fs::write(&temporary, text).map_err(|e| format!("write {}: {e}", temporary.display()))?;
    std::fs::rename(&temporary, path).map_err(|e| format!("replace {}: {e}", path.display()))
}

/// Where a plan the run is carrying out came from: kept when it carries the page on, given up when it does not.
#[derive(Clone, Debug)]
pub struct PlanOrigin {
    pub site: String,
    pub key: String,
    /// The page as a whole, whatever state its fields were in (`page_id`).
    pub page_id: String,
    pub reply: String,
    pub identities: BTreeMap<u32, Target>,
    /// Whether the plan was made again from a kept one, not made by the model.
    pub replayed: bool,
}

/// A page and the state of its fields, as a short hash: its headings, and its named controls with whether a box
/// holds anything or a choice is ticked. Never a value, a label's digits or the address (so that the same page of
/// another job, another tenant of the service, is the same page, and a page whose boxes the résumé filled is not
/// the page whose boxes are empty).
pub fn page_key(page: &PageMap) -> String {
    let mut parts: Vec<String> = Vec::new();
    for node in &page.nodes {
        let name = shape_of(&node.name);
        let part = match node.role.as_str() {
            "heading" if !name.is_empty() => format!("h:{name}"),
            "textbox" | "searchbox" | "spinbutton" | "combobox" if !name.is_empty() => {
                format!("{}:{name}:{}", node.role, if node.value.trim().is_empty() { "empty" } else { "filled" })
            }
            "radio" | "checkbox" | "switch" if !name.is_empty() => {
                format!("{}:{name}:{}", node.role, if node.states.iter().any(|state| state == "checked") { "on" } else { "off" })
            }
            "button" | "listbox" if !name.is_empty() => format!("{}:{name}", node.role),
            _ => continue,
        };
        parts.push(part);
        if parts.len() >= MAX_KEY_NODES {
            break;
        }
    }
    if parts.is_empty() {
        return String::new();
    }
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in parts.join("\n").bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

/// Whether a page the run arrived at after a click went wrong: a field marked invalid. A plan whose click led there did not carry
/// the page on. Whether the site itself reports an error is not read from the page's words here: the decision model is asked that
/// when a run is held up (`ask.rs`, `Agent::shows_site_error`).
pub fn went_wrong(page: &PageMap) -> bool {
    page.nodes.iter().any(|node| node.states.iter().any(|state| state == "invalid"))
}

/// A page without the state of its fields: its headings alone, as the key keeps them. What tells the page a plan
/// was made on from the page it led to, while the boxes of the one are filling.
pub fn page_id(page: &PageMap) -> String {
    let mut text = String::new();
    for node in page.nodes.iter().filter(|node| node.role == "heading") {
        let name = shape_of(&node.name);
        if !name.is_empty() {
            text.push_str(&name);
            text.push('\n');
        }
    }
    if text.is_empty() {
        return String::new();
    }
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

/// A name in the form the key keeps: lower case, one space between words, digits as `#`, cut short.
fn shape_of(name: &str) -> String {
    let words: Vec<String> = name.split_whitespace().map(|word| word.chars().map(|c| if c.is_ascii_digit() { '#' } else { c }).collect::<String>().to_lowercase()).collect();
    words.join(" ").chars().take(MAX_NAME_CHARS).collect()
}

/// What the model answered for a page, as a plan to keep: its line for the person and its actions, and the
/// controls the actions name. Nothing when any action could not be made again safely (see the module).
pub fn origin_of(site: &str, key: &str, content: &str, page: &PageMap, profile: &Profile, resources: &[Resource]) -> Option<PlanOrigin> {
    if site.is_empty() || key.is_empty() {
        return None;
    }
    let value: Value = serde_json::from_str(content).ok()?;
    if value.get("status").and_then(Value::as_str) != Some("working") {
        return None;
    }
    let actions = value.get("actions")?.as_array()?;
    if actions.is_empty() {
        return None;
    }
    let ground = ground_of(profile);
    let mut ids: BTreeSet<u32> = BTreeSet::new();
    for action in actions {
        if !safe_action(action, &ground, resources) {
            return None;
        }
        collect_ids(action, &mut ids);
    }
    let identities = anchor::targets_of(page, &ids)?;
    let kept = json!({
        "observation": "",
        "memo": null,
        "status": "working",
        "message": value.get("message").and_then(Value::as_str).unwrap_or(""),
        "proof": null, "answer": null, "source": null, "learned": null, "stop": null, "question": null,
        // What the model took for the person on this page is told again with the page, in the report, as it was.
        "assumed": value.get("assumed").cloned().unwrap_or(Value::Null),
        "actions": actions,
    });
    Some(PlanOrigin { site: site.to_string(), key: key.to_string(), page_id: page_id(page), reply: kept.to_string(), identities, replayed: false })
}

/// The plan made again for this page: its numbers are the page's own, found by what the controls are. Nothing
/// when a control cannot be found (or is one of several alike), or when an action is no longer safe to make (the
/// person's details changed), or a file it names is no longer the person's.
pub fn replay_of(plan: &Plan, page: &PageMap, profile: &Profile, resources: &[Resource]) -> Option<(String, PlanOrigin)> {
    let mut value: Value = serde_json::from_str(&plan.reply).ok()?;
    let ground = ground_of(profile);
    let numbers = anchor::find_nodes(page, &plan.identities)?;
    let actions = value.get_mut("actions")?.as_array_mut()?;
    for action in actions.iter_mut() {
        if !safe_action(action, &ground, resources) {
            return None;
        }
        filled::renumber(action, &numbers)?;
        let object = action.as_object_mut()?;
        if let Some(old) = object.get("target").and_then(Value::as_u64) {
            let new = numbers.get(&u32::try_from(old).ok()?)?;
            object.insert("target".to_string(), json!(new));
        }
        // The point the model read the node's place off is where it was; the browser aims at the node.
        if object.contains_key("target") && !object["target"].is_null() {
            object.insert("x".to_string(), Value::Null);
            object.insert("y".to_string(), Value::Null);
        }
        if let Some(check) = object.get("check").and_then(Value::as_str) {
            let rewritten = rewrite_refs(check, &numbers)?;
            object.insert("check".to_string(), json!(rewritten));
        }
    }
    value["observation"] = json!("The plan this page had when it was filled before, made again.");
    let content = value.to_string();
    let origin = PlanOrigin { site: plan.site.clone(), key: plan.key.clone(), page_id: page_id(page), reply: plan.reply.clone(), identities: plan.identities.clone(), replayed: true };
    Some((content, origin))
}

/// Every number an action names: its target, and the `[N]` of its check.
fn collect_ids(action: &Value, ids: &mut BTreeSet<u32>) {
    if let Some(target) = action.get("target").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()) {
        ids.insert(target);
    }
    filled::ids(action, ids);
    if let Some(check) = action.get("check").and_then(Value::as_str) {
        for number in refs_in(check) {
            ids.insert(number);
        }
    }
}

/// The numbers written as `[N]` in a text.
fn refs_in(text: &str) -> Vec<u32> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'[' {
            let digits: String = text[at + 1..].chars().take_while(char::is_ascii_digit).collect();
            if !digits.is_empty() && text[at + 1 + digits.len()..].starts_with(']') {
                if let Ok(number) = digits.parse() {
                    out.push(number);
                }
                at += digits.len() + 2;
                continue;
            }
        }
        at += 1;
    }
    out
}

/// The text with each `[N]` replaced by the number the page gives that control; nothing when one has none.
fn rewrite_refs(text: &str, numbers: &BTreeMap<u32, u32>) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('[') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
        if !digits.is_empty() && after[digits.len()..].starts_with(']') {
            out.push_str(&format!("[{}]", numbers.get(&digits.parse().ok()?)?));
            rest = &after[digits.len() + 1..];
        } else {
            out.push('[');
            rest = after;
        }
    }
    out.push_str(rest);
    Some(out)
}

/// What is the person's own, in lower case: their details as the model reads them.
fn ground_of(profile: &Profile) -> String {
    format!("{}\n{}", profile.facts, profile.vault.prompt_block()).to_lowercase()
}

/// Whether one action of a reply may be made again: only kinds that touch the page and nothing beyond it, and
/// only text that is the person's own.
fn safe_action(action: &Value, ground: &str, resources: &[Resource]) -> bool {
    let text = |key: &str| action.get(key).and_then(Value::as_str).unwrap_or("").trim();
    // Only the click that goes on may be made again; one that sends, pays, posts, deletes, signs up or certifies is
    // the person's setting and the model's judgment of the page, each time.
    if !matches!(text("commit"), "" | "next") {
        return false;
    }
    match action.get("kind").and_then(Value::as_str).unwrap_or("") {
        // A key that sends a form (Enter) is not made again: a held click is held for a reason.
        "key" => !text("keys").to_lowercase().split(|c: char| !c.is_alphanumeric()).any(|key| key == "enter" || key == "return"),
        "click" | "double_click" | "scroll" | "wait" => true,
        "type" => {
            let vaulted = !text("vault").is_empty();
            let secret = action.get("secret").and_then(Value::as_bool).unwrap_or(false);
            if vaulted {
                // The value is the vault's, typed by the runner: nothing of it is in the reply.
                return text("text").is_empty();
            }
            // A secret the model wrote itself (a password it made up) is never kept.
            !secret && is_theirs(text("text"), ground)
        }
        "choose" => {
            let option = text("option");
            matches!(option.to_lowercase().as_str(), "yes" | "no") || is_theirs(option, ground)
        }
        "upload" => {
            let named = text("resource");
            !named.is_empty() && resources.iter().any(|resource| resource.id == named)
        }
        "fill" => filled::safe(action, ground, resources),
        _ => false,
    }
}

/// Whether a text is the person's own: found whole in their details, or, for a short name or phrase, each of its
/// words is. A text with no letter in it (a date, a number) must be found whole: today's date is nobody's detail.
fn is_theirs(text: &str, ground: &str) -> bool {
    let lower = text.trim().to_lowercase();
    if lower.is_empty() {
        return true;
    }
    if lower.chars().count() > MAX_TEXT_CHARS && !ground.contains(&lower) {
        return false;
    }
    if ground.contains(&lower) {
        return true;
    }
    let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
    words.len() <= MAX_TEXT_WORDS && words.iter().any(|word| word.chars().any(char::is_alphabetic)) && words.iter().all(|word| word.chars().count() >= 2 && ground.contains(*word))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page::PageNode;

    fn node(id: u32, role: &str, name: &str, value: &str, states: &[&str]) -> PageNode {
        PageNode { id, role: role.into(), name: name.into(), value: value.into(), states: states.iter().map(|s| s.to_string()).collect(), ..Default::default() }
    }

    fn profile() -> Profile {
        Profile::new("Name: Stanley Wang\nEmail: stan@example.com\nCity: Fresno")
    }

    #[test]
    fn a_page_is_the_same_page_across_jobs_and_a_different_one_when_its_boxes_hold_something() {
        let empty = PageMap { nodes: vec![node(1, "heading", "My Information", "", &[]), node(2, "textbox", "First Name", "", &[]), node(3, "button", "Save and Continue", "", &[])] };
        // The numbers, the values' words and the order of unnamed text do not make another page.
        let renumbered = PageMap { nodes: vec![node(9, "heading", "My Information", "", &[]), node(8, "textbox", "First Name", "", &[]), node(7, "button", "Save and Continue", "", &[]), node(6, "text", "Some other line", "", &[])] };
        assert_eq!(page_key(&empty), page_key(&renumbered));
        // A box that holds something is another state of the page.
        let filled = PageMap { nodes: vec![node(1, "heading", "My Information", "", &[]), node(2, "textbox", "First Name", "STANLEY", &[]), node(3, "button", "Save and Continue", "", &[])] };
        assert_ne!(page_key(&empty), page_key(&filled));
        assert_eq!(page_key(&PageMap { nodes: vec![node(1, "text", "words", "", &[])] }), "");
    }

    #[test]
    fn only_what_is_the_persons_own_and_touches_the_page_is_kept() {
        let page = PageMap { nodes: vec![node(1, "textbox", "Email", "", &[]), node(2, "button", "Next", "", &[])] };
        let keep = |reply: &str| origin_of("jobs.example", "k", reply, &page, &profile(), &[]).is_some();
        let plan = |actions: &str| format!(r#"{{"status":"working","message":"Filling.","actions":[{actions}]}}"#);
        // The person's own address, then the click that goes on.
        assert!(keep(&plan(r#"{"kind":"click","target":1,"check":"[1] focused"},{"kind":"type","text":"stan@example.com","secret":false,"check":"[1] value=\"stan@example.com\""},{"kind":"click","target":2,"commit":"next","check":"the next page opens"}"#)));
        // A text that is nobody's detail (a letter written for one job, today's date), a password the model made up,
        // a page read out of sight: none of it is kept.
        assert!(!keep(&plan(r#"{"kind":"type","text":"I am the ideal candidate for this role because","secret":false}"#)));
        assert!(!keep(&plan(r#"{"kind":"type","text":"10","secret":false}"#)));
        assert!(!keep(&plan(r#"{"kind":"type","text":"Xk9#hunter2","secret":true}"#)));
        assert!(!keep(&plan(r#"{"kind":"navigate","url":"https://elsewhere.example"}"#)));
        // The click that sends is the person's setting and the model's judgment each time; Enter in a field sends too.
        assert!(!keep(&plan(r#"{"kind":"click","target":2,"commit":"send"}"#)));
        assert!(!keep(&plan(r#"{"kind":"click","target":1},{"kind":"key","keys":"Enter"}"#)));
        assert!(keep(&plan(r#"{"kind":"click","target":1},{"kind":"key","keys":"Control+a"}"#)));
        // A number that names no node of the page is not a plan of this page.
        assert!(!keep(&plan(r#"{"kind":"click","target":99}"#)));
        // A choice is yes, no, or the person's own.
        assert!(keep(&plan(r#"{"kind":"click","target":1},{"kind":"choose","option":"No"}"#)));
        assert!(!keep(&plan(r#"{"kind":"click","target":1},{"kind":"choose","option":"Job Board"}"#)));
    }

    #[test]
    fn a_kept_plan_is_made_again_with_the_numbers_of_the_page_it_meets() {
        let before = PageMap { nodes: vec![node(1, "textbox", "Email", "", &[]), node(2, "button", "Next", "", &[])] };
        let reply = r#"{"status":"working","message":"Filling.","actions":[{"kind":"click","target":1,"x":5,"y":6,"check":"[1] focused"},{"kind":"type","text":"stan@example.com","secret":false,"check":"[1] value~=\"stan\""},{"kind":"click","target":2,"commit":"next","check":"the next page opens"}]}"#;
        let origin = origin_of("jobs.example", "k", reply, &before, &profile(), &[]).unwrap();
        let plan = Plan { site: origin.site, key: origin.key, reply: origin.reply, identities: origin.identities, ok: 1, ..Default::default() };
        // The same page, redrawn with other numbers.
        let after = PageMap { nodes: vec![node(40, "textbox", "Email", "", &[]), node(41, "button", "Next", "", &[])] };
        let (content, again) = replay_of(&plan, &after, &profile(), &[]).unwrap();
        assert!(again.replayed);
        let value: Value = serde_json::from_str(&content).unwrap();
        let actions = value["actions"].as_array().unwrap();
        assert_eq!(actions[0]["target"], 40);
        assert_eq!(actions[0]["check"], "[40] focused");
        assert_eq!(actions[1]["check"], "[40] value~=\"stan\"");
        assert_eq!(actions[2]["target"], 41);
        assert!(actions[0]["x"].is_null());
        // A page with the control twice, or without it, is not made again; nor is one whose details changed.
        let twice = PageMap { nodes: vec![node(40, "textbox", "Email", "", &[]), node(42, "textbox", "Email", "", &[]), node(41, "button", "Next", "", &[])] };
        assert!(replay_of(&plan, &twice, &profile(), &[]).is_none());
        assert!(replay_of(&plan, &PageMap { nodes: vec![node(41, "button", "Next", "", &[])] }, &profile(), &[]).is_none());
        assert!(replay_of(&plan, &after, &Profile::new("Name: Someone Else"), &[]).is_none());
    }

    #[test]
    fn a_plan_that_failed_as_often_as_it_worked_is_dropped_and_the_newest_that_worked_is_kept() {
        let kept = |ok: u32, fail: u32, reply: &str, at: &str| Plan { site: "s.example".into(), key: "k".into(), reply: reply.into(), ok, fail, at: at.into(), ..Default::default() };
        let mut plans = Plans::default();
        plans.merge(&[kept(1, 0, "first", "2026-10-27")]);
        plans.merge(&[kept(1, 0, "second", "2026-10-28")]);
        assert_eq!(plans.find("s.example", "k").map(|p| (p.ok, p.reply.as_str())), Some((2, "second")));
        plans.merge(&[kept(0, 2, "", "2026-10-29")]);
        assert!(plans.find("s.example", "k").is_none(), "it failed as often as it worked");
    }
}
