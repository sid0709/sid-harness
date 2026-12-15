//! Where the map stops listing what a scrolling pane holds. The browser maps a pane only so far below the screen. A run took the last
//! block listed in a long page's pane (2,646 px of content, listed down to y=1,375) for the end of the page, wrote there, and its
//! record landed in the middle of an older one (2026-12-10).

use super::*;

impl PageMap {
    /// A line for each scrolling pane whose content goes on more than a screen past the lowest of its nodes the map lists.
    pub(super) fn unlisted_panes(&self, viewport: &Viewport) -> Vec<String> {
        let screen = (viewport.height as f64).max(1.0);
        let mut out = Vec::new();
        for (at, pane) in self.nodes.iter().enumerate() {
            let Some(scroll) = &pane.scroll else { continue };
            let end = pane.y - scroll.top + scroll.height;
            let listed = self.nodes[at + 1..]
                .iter()
                .take_while(|node| node.depth > pane.depth)
                .filter(|node| !node.boxless())
                .map(|node| node.y + node.h)
                .fold(f64::NEG_INFINITY, f64::max);
            if !listed.is_finite() || end - listed <= screen {
                continue;
            }
            out.push(format!(
                "({}[{}] holds {:.0} px, and the map lists it only down to y={listed:.0}: the last of it listed is not its end. Scroll it to read what lies below.)",
                pane.role, pane.id, scroll.height
            ));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: u32, role: &str, depth: u32, y: f64, h: f64) -> PageNode {
        PageNode { id, role: role.into(), name: format!("node {id}"), depth, x: 300.0, y, w: 400.0, h, ..Default::default() }
    }

    #[test]
    fn a_pane_listed_well_short_of_its_end_says_so() {
        let mut pane = node(81, "pane", 1, 44.0, 683.0);
        pane.scroll = Some(Scrolls { top: 0.0, view: 683.0, height: 2646.0, label: String::new() });
        let page = PageMap { nodes: vec![pane.clone(), node(83, "textbox", 2, 156.0, 48.0), node(101, "textbox", 2, 1323.0, 52.0), node(102, "button", 1, 656.0, 40.0)] };
        let viewport = Viewport { width: 874, height: 727, ..Default::default() };
        assert_eq!(page.unlisted_panes(&viewport), ["(pane[81] holds 2646 px, and the map lists it only down to y=1375: the last of it listed is not its end. Scroll it to read what lies below.)"]);
        // Listed nearly to its end, it says nothing.
        let page = PageMap { nodes: vec![pane, node(83, "textbox", 2, 156.0, 48.0), node(101, "textbox", 2, 2400.0, 52.0)] };
        assert!(page.unlisted_panes(&viewport).is_empty());
    }
}
