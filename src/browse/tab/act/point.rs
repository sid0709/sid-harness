//! Where an action on a control of the page map lands on the live page: the control is looked up again as the action goes
//! out, and a pointer goes only to a place of it that it can reach.

use super::*;

pub(super) const COVERED: &str = "The control is covered on the live page. Scroll to uncover it or use a different control.";

/// Told as covered, a button that waited for the page's own check of a field sent a recorded run back to fill that field again.
pub(super) const DISABLED: &str = "The control is disabled on the live page, so nothing was done to it. A page enables it once it has what it waits for: an answer still missing, or its own check of one just given, which some pages make only when the field is left (key \"Tab\"). Look again before you use it.";

impl Tab {
    pub(in crate::browse::tab) fn point(
        &self,
        action: &Action,
        fallback: (f64, f64),
    ) -> Result<(f64, f64), String> {
        if let Some(target) = &action.target {
            let point = self
                .page
                .script(PageId::Run, "target", json!([target.id, true]))?;
            let role = point["role"].as_str().unwrap_or_default();
            let name = point["name"].as_str().unwrap_or_default();
            if role == target.role && (target.name.is_empty() || name == target.name) {
                // A pointer may still rest on a disabled control: the page can say there why it is.
                if point["disabled"].as_bool() == Some(true) && !matches!(action.kind, Kind::Hover { .. }) {
                    return Err(DISABLED.into());
                }
                if let (Some(x), Some(y)) = (point["x"].as_f64(), point["y"].as_f64()) {
                    return self.in_viewport(x, y);
                }
                if point["covered"].as_bool() == Some(true) {
                    if role == "link"
                        && !name.is_empty()
                        && matches!(&action.kind, Kind::Click { modifiers, .. } if modifiers.is_empty())
                        && !action.commits
                        && action.commit == crate::action::Commit::None
                        && let Some(href) = point["href"]
                            .as_str()
                            .filter(|href| href.len() <= 2048)
                            .and_then(web_address)
                    {
                        return Err(format!(
                            "The link is covered on the live page. Its verified destination is {href:?}. If the task only needs to read that page, open this address directly. Otherwise uncover the control first."
                        ));
                    }
                    return Err(COVERED.into());
                }
            }
            // "seen" entries come from a picture and have no live DOM node.
            if target.role != "seen" {
                return Err("The control moved, changed, or is covered.".into());
            }
        }
        self.in_viewport(fallback.0, fallback.1)
    }
}
