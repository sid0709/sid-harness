//! The forms of a page with joined frames (`tab/private_form.rs`): the script of each document finds its own, and each is told with the
//! numbers of the joined map.

use serde_json::{Value, json};

use super::{Framed, number};
use crate::browse::{PageError, PageId};

impl Framed {
    /// The page's own forms, then those of each joined frame, with the address of the page around it.
    pub(super) fn forms(&self, page: PageId) -> Result<Value, PageError> {
        let mut all = self.inner.script(page, "forms", Value::Null)?;
        let mut parts = self.parts(page);
        let Some(forms) = all.as_array_mut().filter(|_| !parts.is_empty()) else { return Ok(all) };
        let address = self.inner.frame(page)?.url;
        // The numbers of a frame end where those of the next one begin.
        let bases: Vec<u32> = parts.iter().map(|part| part.base).skip(1).chain([u32::MAX]).collect();
        for (part, next) in parts.iter_mut().zip(bases) {
            // One that has gone since has none.
            let Ok(Value::Array(found)) = self.inner.frame_script(page, &part.frame, "forms", Value::Null) else { continue };
            for mut form in found {
                let Some(last) = numbered_from(&mut form, part.base, next) else { continue };
                // A field that came since the last look has a number that the frame's map did not have.
                part.count = part.count.max(last - part.base);
                form["page"] = json!(address);
                forms.push(form);
            }
        }
        if let Ok(mut joined) = self.joined.lock() {
            joined.insert(page, parts);
        }
        Ok(all)
    }
}

/// Moves the numbers of a form on by `base`, and gives the last of them. None when one is not below `next`.
fn numbered_from(form: &mut Value, base: u32, next: u32) -> Option<u32> {
    let mut last = base;
    let mut moved = |id: &mut Value| {
        let on = number(id)?.checked_add(base).filter(|on| *on < next)?;
        last = last.max(on);
        *id = json!(on);
        Some(())
    };
    moved(&mut form["id"])?;
    for field in form["fields"].as_array_mut()? {
        moved(&mut field["id"])?;
    }
    if form["button"].is_object() {
        moved(&mut form["button"]["id"])?;
    }
    Some(last)
}
