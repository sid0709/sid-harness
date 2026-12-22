//! Local recovery for a plain click followed by typing into the same named control.
//! Never replay input: all repairs happen before the first keystroke.
use super::*;
use crate::action::Commit;
use serde_json::Value;

#[derive(Clone, Copy, Default)]
pub(super) enum FieldStep<'a> {
    #[default]
    Other,
    Click,
    Type(&'a Action),
}

fn pair(click: &Action, typing: &Action) -> bool {
    matches!(&click.kind, Kind::Click { modifiers, .. } if modifiers.is_empty())
        && matches!(typing.kind, Kind::Type { .. })
        && [click, typing]
            .iter()
            .all(|a| !a.commits && a.commit == Commit::None && a.scroll_to.is_none())
        && click.target.as_ref().is_some_and(|t| {
            t.id != 0
                && !t.name.trim().is_empty()
                && matches!(t.role.as_str(), "textbox" | "searchbox" | "spinbutton")
                && typing.target.as_ref().is_none_or(|other| other == t)
        })
}

pub(super) fn step(actions: &[Action], i: usize) -> FieldStep<'_> {
    if i > 0 && pair(&actions[i - 1], &actions[i]) {
        FieldStep::Type(&actions[i - 1])
    } else if actions
        .get(i + 1)
        .is_some_and(|next| pair(&actions[i], next))
    {
        FieldStep::Click
    } else {
        FieldStep::Other
    }
}

/// The field the text of action `i` is for, when the plan leaves to the run where in the field it goes: a plain click right before gave that field
/// the keyboard, or the action names it and is the first of its batch. After a key or other text, the plan has placed the caret itself.
pub(super) fn field_to_fill(actions: &[Action], i: usize) -> Option<u32> {
    let before = actions[..i].iter().rev().find(|action| !matches!(action.kind, Kind::Wait { .. }));
    let gave = match before {
        None => &actions[i],
        Some(click) if matches!(&click.kind, Kind::Click { modifiers, .. } if modifiers.is_empty()) => click,
        Some(_) => return None,
    };
    gave.target.as_ref().map(|target| target.id)
}

/// Said of text that took the place of what the run had typed there before.
const REPLACED: &str = "this text replaced what was typed there before";

impl Tab {
    /// Types the action's words into the field that has the keyboard. Typed again into the field `to_fill`, they replace what the run typed there
    /// before: a recorded run that clicked a box and typed its code again sent the old code and the new one as one.
    pub(super) fn type_in(&self, action: &Action, to_fill: Option<u32>, state: &Value) -> Result<String, String> {
        let field = state["focusId"].as_u64().filter(|id| *id != 0);
        let replaced = field.is_some_and(|id| {
            let asked = json!({"type": "retype", "id": id, "select": to_fill.map(u64::from) == Some(id), "scripted": !self.page.real_input()});
            self.page.script(PageId::Run, "input", asked).is_ok_and(|selected| selected == true)
        });
        match &action.kind {
            Kind::Type { vault: Some(key), .. } => self.type_detail(key, state)?,
            Kind::Type { text, secret, .. } => self.type_text(text, *secret, state)?,
            _ => return Err("This action types no text.".into()),
        }
        Ok(if replaced { REPLACED.into() } else { String::new() })
    }

    // An anchored text field needs no cursor animation delay. Still check the live
    // page and dispatch its real mouse events; the next action verifies the focus.
    pub(super) fn click_field(
        &mut self,
        action: &Action,
        fallback: (f64, f64),
    ) -> Result<(), String> {
        let point = self.field_point(action, fallback)?;
        if self.focus_dropdown(action, point)? {
            return Ok(());
        }
        self.ensure_current_field(&self.measured()?)?;
        self.send_click(point, "left", 1, 0)
    }

    fn field_point(&self, action: &Action, fallback: (f64, f64)) -> Result<(f64, f64), String> {
        let Some(target) = action.target.as_ref() else {
            return self.point(action, fallback);
        };
        match self.point(action, fallback) {
            Err(error) if error == COVERED => {
                // A control can be inside the viewport but clipped by a nested scroll pane.
                self.scroll(0., 0., true, Some(target.id))?;
                self.measured()?;
                let point = self.point(action, fallback);
                self.diagnostic(
                    json!({"phase":"form.reveal","action":action.id,"ok":point.is_ok()}),
                );
                point
            }
            result => result,
        }
    }

    // A type carrying its own target can be the first action, or resume on a
    // new look. It must never append to a different field that kept focus.
    pub(super) fn direct_field(&self, action: &Action, state: Value) -> Result<Value, String> {
        let Some(t) = action.target.as_ref() else {
            return Ok(state);
        };
        if !matches!(t.role.as_str(), "textbox" | "searchbox" | "spinbutton") {
            return Ok(state);
        }
        self.ensure_current_field(&state)?;
        let expected = u64::from(t.id);
        if expected == 0 || action.scroll_to.is_some() {
            return Err("No live input target. Look again before typing.".into());
        }
        if state["focusId"].as_u64() == Some(expected) {
            return Ok(state);
        }
        let (x, y) = self.field_point(action, (-1., -1.))?;
        self.ensure_current_field(&self.measured()?)?;
        let focused = self.page.script(
            PageId::Run,
            "input",
            json!({
                "type":"focusField","id":t.id,"role":t.role,"name":t.name,"x":x,"y":y
            }),
        )?;
        let state = self.measured()?;
        self.ensure_current_field(&state)?;
        if focused != true || state["focusId"].as_u64() != Some(expected) {
            return Err(
                "The named field is not empty or did not take focus. No text was sent.".into(),
            );
        }
        Ok(state)
    }

    pub(super) fn check_field(&self, click: &Action, mut state: Value) -> Result<Value, String> {
        let Some(target) = click.target.as_ref() else {
            return Ok(state);
        };
        let expected = u64::from(target.id);
        // Older page adapters do not report an id; retain their editable/secret checks.
        let Some(id) = state["focusId"].as_u64() else {
            return Ok(state);
        };
        self.ensure_current_field(&state)?;
        if id == expected {
            return Ok(state);
        }
        if id == 0 && state["editable"] != true && state["secretField"] != true {
            let (x, y) = self.point(click, (-1., -1.))?;
            self.page.script(PageId::Run, "input", json!({
                "type":"refocus","id":target.id,"role":target.role,"name":target.name,"x":x,"y":y
            }))?;
            state = self.measured()?;
            self.diagnostic(json!({"phase":"form.refocus","action":click.id,
                "ok":state["focusId"].as_u64() == Some(expected)}));
            self.ensure_current_field(&state)?;
            if state["focusId"].as_u64() == Some(expected) {
                return Ok(state);
            }
        }
        if state["editable"] != true && state["secretField"] != true {
            return Err("No editable field has focus.".into());
        }
        Err("Focus moved to another control. No text was sent.".into())
    }

    pub(super) fn ensure_current_field(&self, state: &Value) -> Result<(), String> {
        self.check()?;
        if self.pace.taken() != self.taken_at_look
            || state["revision"]
                .as_u64()
                .is_some_and(|r| r != self.look.layout_revision())
        {
            return Err(
                "The page changed while locating the field. A fresh look is needed.".into(),
            );
        }
        Ok(())
    }
}
