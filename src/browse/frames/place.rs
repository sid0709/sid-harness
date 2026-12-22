//! Where a joined frame's nodes and points are on the screen: the frame's document is placed by the page's own script
//! (`frame_box`), and a node or a point of the frame is moved by where the frame is.

use serde_json::{Value, json};

use super::{Framed, Part, Placed, covered, shifted};
use crate::browse::{PageError, PageId};

impl Framed {
    /// Where the frame's document is on the screen now.
    pub(super) fn placed(&self, page: PageId, part: &Part) -> Option<Placed> {
        let found = self.inner.script(page, "frame_box", json!(part.host)).ok()?;
        let number = |key: &str| found[key].as_f64().filter(|n| n.is_finite());
        Some(Placed { x: number("x")?, y: number("y")?, w: number("w")?, h: number("h")?, vw: number("vw")?, vh: number("vh")? })
    }

    /// Where a node of a joined frame is to be clicked, on the screen: the frame's script finds it in the frame's
    /// document, and the point is moved by where the frame is. A frame taller than the screen holds nodes its own
    /// script sees as shown that the screen does not: the page is scrolled to them when they are to be revealed.
    pub(super) fn target(&self, page: PageId, part: &Part, local: u32, reveal: bool) -> Result<Value, PageError> {
        let mut found = self.inner.frame_script(page, &part.frame, "target", json!([local, reveal]))?;
        let (Some(x), Some(y)) = (found["x"].as_f64(), found["y"].as_f64()) else {
            crate::words::diagnostic("frames", &format!("frame {} gives node {local} no point: {found}", part.frame));
            return Ok(found);
        };
        let Some(mut placed) = self.placed(page, part) else {
            crate::words::diagnostic("frames", &format!("frame {} has no place for node {local} (host {})", part.frame, part.host));
            return Ok(covered(found));
        };
        if reveal && !(0.0..placed.vh).contains(&(placed.y + y)) {
            let by = placed.y + y - placed.vh / 2.0;
            if self.inner.script(page, "scroll", json!([0.0, by, false, Value::Null])).is_ok()
                && let Some(moved) = self.placed(page, part)
            {
                placed = moved;
            }
        }
        let (px, py) = (placed.x + x, placed.y + y);
        let shown = px >= placed.x.max(0.0)
            && px < (placed.x + placed.w).min(placed.vw)
            && py >= placed.y.max(0.0)
            && py < (placed.y + placed.h).min(placed.vh);
        if !shown {
            crate::words::diagnostic("frames", &format!("node {local} of frame {} at {px:.0},{py:.0} is off {placed:?}", part.frame));
            return Ok(covered(found));
        }
        found["x"] = json!(px);
        found["y"] = json!(py);
        Ok(found)
    }

    /// Where node `local` of a joined frame is on the page's screen: its place in the frame, moved to where the frame is.
    pub(super) fn box_of(&self, page: PageId, part: &Part, local: u32) -> Result<Value, PageError> {
        let found = self.inner.frame_script(page, &part.frame, "box", json!(local))?;
        Ok(self.placed(page, part).map_or(Value::Null, |placed| shifted(&found, placed.x, placed.y)))
    }

    /// A dropdown asked for at a point (`input` of `page_input.js`, `dropdown` with `x` and `y`) where the page has
    /// none and a joined frame is: the frame is asked at the point inside it. A dropdown of Apple's form clicked by its
    /// place takes the keyboard without its native list, as one clicked by its node does (the debug relay's run of
    /// 2026-12-21 09:04 opened three such lists, clicked by their places).
    pub(super) fn dropdown_at(&self, page: PageId, args: Value) -> Result<Value, PageError> {
        let own = self.inner.script(page, "input", args.clone())?;
        let (Some(x), Some(y)) = (args["x"].as_f64(), args["y"].as_f64()) else {
            return Ok(own);
        };
        if own["dropdown"] == true {
            return Ok(own);
        }
        for part in self.parts(page) {
            let Some(placed) = self.placed(page, &part) else { continue };
            if (placed.x..placed.x + placed.w).contains(&x) && (placed.y..placed.y + placed.h).contains(&y) {
                let mut inside = args;
                inside["x"] = json!(x - placed.x);
                inside["y"] = json!(y - placed.y);
                return self.inner.frame_script(page, &part.frame, "input", inside);
            }
        }
        Ok(own)
    }
}
