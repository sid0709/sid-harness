//! The rest of a page with joined frames (`browse/rest.rs`): a look reads them with the page, so they are to be at rest as well.

use std::{sync::atomic::Ordering, time::Instant};

use serde_json::{Value, json};

use super::{Framed, number};
use crate::browse::{Asked, PageError, PageId};

impl Framed {
    /// Notes whether what the run does now is done in a joined frame.
    pub(super) fn works_at(&self, page: PageId, operation: &str, args: &Value) {
        let node = match operation {
            "target" => number(&args[0]),
            "scroll" => number(&args[3]),
            "paste" => number(&args["target"]["id"]),
            "input" | "form_field" => number(&args["id"]),
            "fill" => {
                let entries = args["entries"].as_array().into_iter().flatten().filter_map(|entry| number(&entry["id"]));
                let (mut any, mut inside) = (false, false);
                for id in entries {
                    any = true;
                    inside |= self.holder(page, id).is_some();
                }
                if any {
                    self.inside.store(inside, Ordering::Relaxed);
                }
                return;
            }
            _ => None,
        };
        if let Some(id) = node {
            self.inside.store(self.holder(page, id).is_some(), Ordering::Relaxed);
        }
    }

    /// What the page asked for. The platform knows it of the page alone: of what a joined frame asked for after the run worked in it,
    /// nothing is told.
    pub(super) fn asks(&self, page: PageId) -> Option<Vec<Asked>> {
        if self.inside.load(Ordering::Relaxed) { None } else { self.inner.asked(page) }
    }

    /// Waits until the page and the frames joined to its last map are at rest. A frame that has gone since is not waited for.
    pub(super) fn rest(&self, page: PageId, args: Value) -> Result<Value, PageError> {
        let began = Instant::now();
        let mut at = self.inner.script(page, "rest", args.clone())?;
        let joined = self.parts(page);
        if joined.is_empty() || !at.is_object() {
            return Ok(at);
        }
        let listed = self.inner.frames(page).unwrap_or_default();
        for part in joined.iter().filter(|part| listed.iter().any(|frame| frame.id == part.frame)) {
            // They had the time that the page took as well.
            let mut ask = args.clone();
            for name in ["least", "typed", "most", "load"] {
                if let Some(ms) = args[name].as_u64() {
                    ask[name] = json!(ms.saturating_sub(began.elapsed().as_millis() as u64));
                }
            }
            let Ok(frame) = self.inner.frame_script(page, &part.frame, "rest", ask) else { continue };
            if !frame.is_object() {
                continue;
            }
            at["still"] = json!(at["still"] == true && frame["still"] == true);
            for either in ["restless", "loading"] {
                at[either] = json!(at[either] == true || frame[either] == true);
            }
            at["quiet"] = json!(at["quiet"].as_u64().min(frame["quiet"].as_u64()));
        }
        Ok(at)
    }
}
