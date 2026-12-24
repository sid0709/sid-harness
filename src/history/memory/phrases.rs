//! What a step did, in the one line that stands for it once it is folded away, and in the trace.

use crate::action::{Action, Kind};

/// The one line that stands for a step once it is folded: its number, the model's message, and
/// what its actions did.
pub fn summary_line(number: u32, message: &str, actions: &[Action]) -> String {
    let mut line = format!("step {number}: {}", message.trim());
    if !actions.is_empty() {
        line.push_str(&format!(" [{}]", crate::act::fill::phrases(actions, describe).join("; ")));
    }
    line
}

/// The node an action targets, as `[id] "name"`, or nothing.
fn target_name(action: &Action) -> String {
    action.target.as_ref().map(|t| format!("[{}] {:?}", t.id, clip(&t.name, 40))).unwrap_or_default()
}

/// One short phrase saying what an action did, for the history and the trace.
pub(crate) fn describe(action: &Action) -> String {
    if let Some(entry) = &action.entry {
        let what = match entry.on {
            Some(on) => format!("set to {on}"),
            None => describe(&Action { entry: None, deferred: false, ..action.clone() }),
        };
        return format!("fill {}: {what}", crate::act::fill::control_of(action));
    }
    if action.deferred {
        return format!("click {:?}, a control found on the look it runs on", clip(&action.label, 60));
    }
    match &action.kind {
        Kind::Type { vault: Some(key), .. } => format!("type [vault: {key}]"),
        Kind::Type { text, secret: true, .. } => format!("type [{} secret characters]", text.chars().count()),
        Kind::Type { text, secret: false, .. } => format!("type {:?}", clip(text, 60)),
        Kind::Key { keys } => format!("key {keys}"),
        Kind::Scroll { node: Some(node), to: Some(_), .. } => format!("scroll to [{}]", node.id),
        Kind::Scroll { to: Some(to), .. } => format!("scroll to {to:.0}"),
        Kind::Scroll { node: Some(node), dx, dy, .. } => format!("scroll {dx:.0},{dy:.0} in [{}]", node.id),
        Kind::Scroll { x: Some(x), y: Some(y), dx, dy, .. } => format!("scroll {dx:.0},{dy:.0} at {x:.0},{y:.0}"),
        Kind::Scroll { dx, dy, .. } => format!("scroll {dx:.0},{dy:.0}"),
        Kind::Wait { ms } => format!("wait {ms}ms"),
        Kind::Navigate { url } => format!("go to {url}"),
        Kind::Choose { option, .. } => format!("choose {:?}", clip(option, 60)),
        Kind::Back => "go back".to_string(),
        Kind::Forward => "go forward".to_string(),
        Kind::Reload { hard: true } => "reload ignoring the cache".to_string(),
        Kind::Reload { .. } => "reload".to_string(),
        Kind::Stop => "stop loading".to_string(),
        Kind::Find { text, next: true } => format!("find next {:?}", clip(text, 40)),
        Kind::Find { text, .. } => format!("find {:?}", clip(text, 40)),
        Kind::Eval { origin, skills, .. } if origin.is_empty() => format!("run a script with {}", crate::skillset::named(skills)),
        Kind::Eval { origin, .. } => format!("run a script at {origin}"),
        Kind::SwitchTab { tab } => format!("go to tab {tab}"),
        Kind::NewTab { url, background: true } => format!("open {url} in a new tab alongside"),
        Kind::NewTab { url, .. } => format!("open {url} in a new tab"),
        Kind::CloseTab { tab: Some(tab) } => format!("close tab {tab}"),
        Kind::CloseTab { tab: None } => "close this tab".to_string(),
        Kind::ParkTab { tab } => format!("park tab {tab}"),
        Kind::Read => format!("read {}", target_name(action)),
        Kind::Capture { name, whole } => {
            let of = if *whole { "the whole page".to_string() } else if action.target.is_some() { target_name(action) } else { "the page".to_string() };
            if name.is_empty() { format!("keep a picture of {of}") } else { format!("keep a picture of {of} as {name}") }
        }
        Kind::Download { .. } if action.target.is_some() => format!("download what {} leads to", target_name(action)),
        Kind::Download { url } => format!("download {url}"),
        Kind::Survey => "survey".to_string(),
        Kind::Resume => "resume the kept plan".to_string(),
        Kind::Recall { key } => format!("recall {key}"),
        Kind::Skill { name } => format!("read the skill {name}"),
        Kind::Captcha { .. } => "ask the CAPTCHA model".to_string(),
        Kind::Upload { x, y, file_name, .. } if !file_name.is_empty() => format!("upload {file_name} at {x:.0},{y:.0}"),
        other => {
            let name = match other {
                Kind::Click { .. } => "click",
                Kind::DoubleClick { .. } => "double_click",
                Kind::TripleClick { .. } => "triple_click",
                Kind::RightClick { .. } => "right_click",
                Kind::Hover { .. } => "hover",
                Kind::Drag { .. } => "drag",
                Kind::Upload { .. } => "upload",
                _ => "action",
            };
            match other.point() {
                Some(p) => format!("{name} at {:.0},{:.0}", p.x, p.y),
                None => name.to_string(),
            }
        }
    }
}

pub(super) fn clip(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => text[..end].to_string(),
        None => text.to_string(),
    }
}
