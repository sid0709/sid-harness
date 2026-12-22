//! A form filled in one go (`tab/act/fill.rs`) on a page with joined frames: the script of each document fills the controls it
//! holds, the page's own first, and what became of each is put back in the order it was asked.

use serde_json::{Value, json};

use super::{Framed, Part, number};
use crate::browse::{PageError, PageId};

impl Framed {
    pub(super) fn fill(&self, page: PageId, args: Value) -> Result<Value, PageError> {
        let ask = |part: Option<&Part>, args: Value| match part {
            Some(part) => self.inner.frame_script(page, &part.frame, "fill", args),
            None => self.inner.script(page, "fill", args),
        };
        let parts = self.parts(page);
        let documents = || std::iter::once(None).chain(parts.iter().map(Some));
        // The keyboard goes back to the field that was left, whichever document has it.
        if args["back"] == true {
            return Ok(json!(documents().any(|part| ask(part, args.clone()).is_ok_and(|back| back == true))));
        }
        let entries = args["entries"].as_array().cloned().unwrap_or_default();
        // With nothing to fill, the field that has the keyboard is left, in whichever document it is.
        if entries.is_empty() {
            for part in documents() {
                ask(part, args.clone())?;
            }
            return Ok(json!([]));
        }
        let holders: Vec<Option<(Part, u32)>> = entries.iter().map(|entry| number(&entry["id"]).and_then(|id| self.holder(page, id))).collect();
        let mut answers = vec![json!({"more": true}); entries.len()];
        for part in documents() {
            let held: Vec<usize> = (0..entries.len()).filter(|at| holders[*at].as_ref().map(|(holder, _)| holder) == part).collect();
            if held.is_empty() {
                continue;
            }
            let own = held.iter().map(|at| {
                let mut entry = entries[*at].clone();
                if let Some((_, local)) = &holders[*at] {
                    entry["id"] = json!(local);
                }
                entry
            });
            let mut asked = args.clone();
            asked["entries"] = own.collect();
            let found = ask(part, asked)?;
            for (at, found) in held.iter().zip(found.as_array().into_iter().flatten()) {
                answers[*at] = found.clone();
            }
            // The next document's turn comes when this one has nothing left to do.
            if held.iter().any(|at| answers[*at]["more"] == true) {
                break;
            }
        }
        Ok(Value::Array(answers))
    }
}
