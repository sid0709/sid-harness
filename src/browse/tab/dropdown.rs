//! A native dropdown (a `<select>` that shows one option) that the agent clicks is given the keyboard, without its
//! list. On a Mac Chromium shows a dropdown's list as a native menu: it ran its own loop on the app's main thread while
//! it was open, took the keyboard from the app in front, and twice the window server took the app's windows out of
//! every Space as one appeared (2026-12-20 and 2026-12-21; the app's `docs/diagnostics.md`). The model is told that a
//! click on a dropdown gives it the focus and opens no list, and that "choose" picks the option (`system.md`): here the
//! click does what that says, by the page script (`page_input.js`, `dropdown`), in the frame that holds the node when
//! the click names one (`frames.rs`). The keys that open the list on a Mac are not sent to a focused dropdown.

use serde_json::json;

use super::Tab;
use crate::{action::Action, browse::PageId};

/// What the model is told when it presses a key that opens a focused dropdown's list.
pub(super) const OPENS_LIST: &str = "Enter, Space and the up and down arrows open a dropdown's list, which Sid does \
    not use: pick the option with \"choose\".";

impl Tab {
    /// Gives the keyboard to the native dropdown a plain left click lands on, in place of the click: true when it did,
    /// and the click is done. Only where the platform has real input, whose click opens the list: the page script's
    /// own click opens none. A page script that cannot answer leaves the click as it was.
    pub(super) fn focus_dropdown(
        &mut self,
        action: &Action,
        point: (f64, f64),
    ) -> Result<bool, String> {
        if !self.page.real_input() {
            return Ok(false);
        }
        let args = match &action.target {
            // "seen" entries come from a picture and have no live node: the point finds what is there.
            Some(target) if target.role != "seen" => json!({"type": "dropdown", "id": target.id}),
            _ => json!({"type": "dropdown", "x": point.0, "y": point.1}),
        };
        let Ok(answer) = self.page.script(PageId::Run, "input", args) else {
            return Ok(false);
        };
        if answer["dropdown"].as_bool() != Some(true) {
            return Ok(false);
        }
        self.move_cursor(point.0, point.1, true);
        Ok(true)
    }

    /// Gives the keyboard to the native dropdown a choice names (its target: its own, or the node its check named when
    /// the plan came in, `llm/model/checks.rs`), where the platform has real input. A choice is made on the control that
    /// has the keyboard, and one made with no click on its dropdown before it was refused ("The focused native menu did
    /// not contain that option"), with the rest of its batch. Nothing happens for a target that is no native dropdown
    /// (a list the page draws is opened by a click) or when the page script cannot answer.
    pub(super) fn focus_chosen(&mut self, action: &Action) {
        if !self.page.real_input() {
            return;
        }
        let Some(target) = action
            .target
            .as_ref()
            .filter(|target| target.role != "seen")
        else {
            return;
        };
        let _ = self.page.script(
            PageId::Run,
            "input",
            json!({"type": "dropdown", "id": target.id}),
        );
    }

    /// Refuses a key that opens the list of the native dropdown that has the keyboard, before it is sent. A page script
    /// that cannot answer lets the key go.
    pub(super) fn dropdown_key(&self, chord: &str) -> Result<(), String> {
        if !self.page.real_input() || !opens_list(chord) {
            return Ok(());
        }
        let answer = self
            .page
            .script(PageId::Run, "input", json!({"type": "dropdown"}));
        if answer.is_ok_and(|answer| answer["dropdown"].as_bool() == Some(true)) {
            return Err(OPENS_LIST.into());
        }
        Ok(())
    }
}

/// Whether a key chord opens a focused dropdown's list on a Mac: Space, Enter (Return), or an up or down arrow, held
/// keys or not. A letter is not one: it picks the first option that starts with it, with no list.
fn opens_list(chord: &str) -> bool {
    let key = chord
        .rsplit('+')
        .next()
        .unwrap_or(chord)
        .to_ascii_lowercase();
    matches!(
        key.as_str(),
        "space" | "spacebar" | "enter" | "return" | "arrowdown" | "arrowup" | "down" | "up"
    )
}

#[cfg(test)]
mod tests {
    use super::opens_list;

    #[test]
    fn the_keys_that_open_a_list_are_known_held_keys_or_not() {
        for chord in [
            "space",
            "Space",
            "Enter",
            "Return",
            "ArrowDown",
            "ArrowUp",
            "Alt+ArrowDown",
            "Shift+Enter",
        ] {
            assert!(opens_list(chord), "{chord}");
        }
        for chord in [
            "j",
            "J",
            "Tab",
            "Escape",
            "Meta+a",
            "Backspace",
            "+",
            "ArrowLeft",
        ] {
            assert!(!opens_list(chord), "{chord}");
        }
    }
}
