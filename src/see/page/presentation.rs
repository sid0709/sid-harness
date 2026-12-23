use super::*;

impl PageMap {
    /// The identity of every node, in the map's order. A labelled part is any node that is not a
    /// control, text or a landmark of the page's frame, and has a name: a group, a list, a dialog.
    pub fn identities(&self) -> Vec<Identity> {
        let norm = |text: &str| text.trim().to_lowercase();
        let mut out: Vec<Identity> = Vec::with_capacity(self.nodes.len());
        // The open ancestors, as (depth, the name when it labels a part of the page).
        let mut open: Vec<(u32, Option<String>)> = Vec::new();
        let mut places: std::collections::HashMap<(String, String, String), u32> = std::collections::HashMap::new();
        let mut alike: std::collections::HashMap<(String, String), usize> = std::collections::HashMap::new();
        for node in &self.nodes {
            while open.last().is_some_and(|(depth, _)| *depth >= node.depth) {
                open.pop();
            }
            let names: Vec<&str> = open.iter().filter_map(|(_, name)| name.as_deref()).collect();
            let section = section_of(&names);
            let place = places.entry((node.role.clone(), norm(&node.name), section.clone())).or_insert(0);
            *place += 1;
            if node.is_control() {
                *alike.entry((node.role.clone(), norm(&node.name))).or_insert(0) += 1;
            }
            out.push(Identity { section, nth: *place, alike: 0 });
            let labels = !node.is_control() && !node.is_text() && !CHROME_ROLES.contains(&node.role.as_str()) && !node.name.trim().is_empty();
            open.push((node.depth, labels.then(|| cut(node.name.trim(), SECTION_NAME_CHARS))));
        }
        for (node, identity) in self.nodes.iter().zip(out.iter_mut()) {
            let twins = places.get(&(node.role.clone(), norm(&node.name), identity.section.clone())).copied().unwrap_or(1);
            if twins == 1 {
                identity.nth = 0;
            }
            if node.is_control() {
                identity.alike = alike.get(&(node.role.clone(), norm(&node.name))).copied().unwrap_or(1);
            }
        }
        out
    }

    /// The identity of the node with this number, with its index in the map.
    pub fn identity(&self, id: u32) -> Option<(usize, Identity)> {
        let at = self.nodes.iter().position(|node| node.id == id)?;
        Some((at, self.identities().swap_remove(at)))
    }

    /// Writes into each control that has twins on the page what tells it from them (`scope`), so
    /// that the map the model reads says `checkbox[56] "I currently work here" in "Work Experience
    /// 2"`, and the model takes the number of the one it means.
    pub fn annotate(&mut self) {
        let identities = self.identities();
        for (node, identity) in self.nodes.iter_mut().zip(identities) {
            node.scope = scope_text(node, &identity);
        }
    }

    /// How many controls the page's own map holds (not the lines read off the screen).
    pub fn controls(&self) -> usize {
        self.nodes.iter().filter(|n| n.is_control() && !n.is_seen()).count()
    }

    /// How many nodes the page's own map holds (not the lines read off the screen): a page that drew little has few.
    pub fn mapped(&self) -> usize {
        self.nodes.iter().filter(|n| !n.is_seen()).count()
    }

    /// For each node, whether it is a landmark of the page's frame or sits inside one.
    fn in_frame(&self) -> Vec<bool> {
        // The open ancestors, as (depth, whether it is part of the frame).
        let mut open: Vec<(u32, bool)> = Vec::new();
        let mut out = Vec::with_capacity(self.nodes.len());
        for node in &self.nodes {
            while open.last().is_some_and(|(depth, _)| *depth >= node.depth) {
                open.pop();
            }
            let chrome = CHROME_ROLES.contains(&node.role.as_str());
            out.push(chrome || open.iter().any(|(_, chrome)| *chrome));
            open.push((node.depth, chrome));
        }
        out
    }

    /// The controls in view that the browser could read nothing from (`PageNode::opaque`), outside
    /// the frame of the page, each as its identity (what `Target::identity` gives it) and number.
    pub fn unreadable_in_view(&self, viewport: &Viewport) -> Vec<(String, u32)> {
        let (top, bottom) = (viewport.scroll_y, viewport.scroll_y + viewport.height as f64);
        let (identities, framed) = (self.identities(), self.in_frame());
        self.nodes
            .iter()
            .zip(identities)
            .zip(framed)
            .filter(|((node, _), framed)| node.opaque && !framed && !node.boxless() && node.y + node.h / 2.0 >= top && node.y + node.h / 2.0 < bottom)
            .map(|((node, identity), _)| {
                let (section, nth) = identity.placed();
                (format!("{} {:?} {} #{}", node.role, node.name, section, nth), node.id)
            })
            .collect()
    }

    /// Where each node lies against the view: on it (a control when its centre is, text when
    /// any of it is), above it or below it. A node with no box follows its parent.
    fn placements(&self, viewport: &Viewport) -> Vec<Place> {
        let top = viewport.scroll_y;
        let bottom = viewport.scroll_y + viewport.height as f64;
        let mut out = Vec::with_capacity(self.nodes.len());
        // The nearest line above at each depth, to find a node's parent.
        let mut parents: Vec<Place> = Vec::new();
        for node in &self.nodes {
            parents.truncate(node.depth as usize);
            let place = if node.boxless() {
                parents.last().copied().unwrap_or(Place::View)
            } else if node.is_text() {
                if node.y + node.h <= top {
                    Place::Above
                } else if node.y >= bottom {
                    Place::Below
                } else {
                    Place::View
                }
            } else {
                let centre = node.y + node.h / 2.0;
                if centre < top {
                    Place::Above
                } else if centre >= bottom {
                    Place::Below
                } else {
                    Place::View
                }
            };
            out.push(place);
            parents.push(place);
        }
        out
    }

    /// The map as the model reads it, within the default budget.
    pub fn text(&self, viewport: &Viewport) -> String {
        self.text_within(viewport, BUDGET)
    }

    /// The same, with what it says of each node, for a later look to be told by what differs (`Written::since`).
    pub fn written(&self, viewport: &Viewport) -> Written {
        self.written_within(viewport, BUDGET)
    }

    /// The map as the model reads it, within `budget` bytes: the view, then the rest of the
    /// page in the same form (BELOW THE SCREEN, then ABOVE THE SCREEN), so a page that fits is
    /// read whole without a scroll and any node of it acted on by number; what does not fit
    /// is summed up in a minimap, one line per screen's worth. Over budget, the lines farthest
    /// from the screen go first (the part above it, then the part below from its far end),
    /// then the text lines of the view from its bottom up, then the minimap is cut short;
    /// controls in view are always kept.
    pub fn text_within(&self, viewport: &Viewport, budget: usize) -> String {
        self.written_within(viewport, budget).text
    }

    pub(super) fn written_within(&self, viewport: &Viewport, budget: usize) -> Written {
        let places = self.placements(viewport);
        let top = viewport.scroll_y;
        let bottom = viewport.scroll_y + viewport.height as f64;
        let header = format!("VIEW y={top:.0}..{bottom:.0} of {:.0}", viewport.page_height);
        let of = |place: Place| -> Vec<&PageNode> { self.nodes.iter().zip(&places).filter(|(node, p)| **p == place && !node.is_seen()).map(|(node, _)| node).collect() };
        let mut view = fold(&of(Place::View), viewport);
        // What the screen shows that the map has no node for, after the page's own lines of the view, top to bottom.
        let mut on_screen: Vec<&PageNode> = self.nodes.iter().filter(|node| node.is_seen()).collect();
        on_screen.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
        let seen: Vec<Line> = on_screen.iter().map(|node| Line { text: false, line: node.line(), y: node.y, of: vec![node.id], whole: true }).collect();
        let mut above = fold(&of(Place::Above), viewport);
        let mut below = fold(&of(Place::Below), viewport);
        // Nodes above `above_from`, and from `below_to` down, are not listed and go to the minimap.
        let mut above_from = f64::NEG_INFINITY;
        let mut below_to = f64::INFINITY;
        let mut minimap = self.minimap(viewport, &places, above_from, below_to);
        let size = |view: &[Line], below: &[Line], above: &[Line], minimap: &[String]| {
            let lines = |part: &[Line]| part.iter().map(|l| l.line.len() + 1).sum::<usize>();
            let section = |part: &[Line]| if part.is_empty() { 0 } else { BELOW_HEADER.len() + 1 + lines(part) };
            let on_screen = if seen.is_empty() { 0 } else { SEEN_HEADER.len() + 1 + lines(&seen) };
            header.len() + lines(view) + on_screen + section(below) + section(above) + if minimap.is_empty() { 0 } else { 8 + minimap.iter().map(|l| l.len() + 1).sum::<usize>() } + 32
        };
        let mut left_out = 0;
        while size(&view, &below, &above, &minimap) > budget {
            if !above.is_empty() {
                above.remove(0);
                above_from = above.first().map(|l| l.y).unwrap_or(f64::INFINITY);
                minimap = self.minimap(viewport, &places, above_from, below_to);
            } else if let Some(last) = below.pop() {
                below_to = last.y;
                minimap = self.minimap(viewport, &places, above_from, below_to);
            } else if let Some(i) = view.iter().rposition(|l| l.text) {
                view.remove(i);
            } else if minimap.len() > MIN_MINIMAP_LINES {
                minimap.pop();
            } else {
                break;
            }
            left_out += 1;
        }
        let mut out = header.clone();
        for line in &view {
            out.push('\n');
            out.push_str(&line.line);
        }
        if !seen.is_empty() {
            out.push('\n');
            out.push_str(SEEN_HEADER);
            for line in &seen {
                out.push('\n');
                out.push_str(&line.line);
            }
        }
        for (name, lines) in [(BELOW_HEADER, &below), (ABOVE_HEADER, &above)] {
            if lines.is_empty() {
                continue;
            }
            out.push('\n');
            out.push_str(name);
            for line in lines {
                out.push('\n');
                out.push_str(&line.line);
            }
        }
        if !minimap.is_empty() {
            out.push_str("\nMINIMAP");
            for line in &minimap {
                out.push('\n');
                out.push_str(line);
            }
        }
        if left_out > 0 {
            out.push_str(&format!("\n({left_out} lines left out for room)"));
        }
        let panes = self.unlisted_panes(viewport);
        for note in &panes {
            out.push('\n');
            out.push_str(note);
        }
        let on_view = view.iter().chain(&seen).flat_map(|line| line.of.iter().copied()).collect();
        let lines = view.into_iter().chain(seen).chain(below).chain(above).map(|line| (line.of, line.whole, line.line)).collect();
        Written::new(self, out, header, lines, on_view, [minimap, panes].concat())
    }

    /// One line per screen's worth of the page for the nodes the map does not list: those above
    /// `above_from` and those from `below_to` down.
    fn minimap(&self, viewport: &Viewport, places: &[Place], above_from: f64, below_to: f64) -> Vec<String> {
        let height = (viewport.height as f64).max(1.0);
        let mut bands: std::collections::BTreeMap<i64, Band> = std::collections::BTreeMap::new();
        for (node, &place) in self.nodes.iter().zip(places) {
            let summed = match place {
                Place::View => false,
                Place::Above => node.y < above_from,
                Place::Below => node.y >= below_to,
            };
            if !summed || node.is_text() || node.is_seen() || node.boxless() {
                continue;
            }
            let band = bands.entry((node.y / height).floor() as i64).or_default();
            if node.is_control() {
                band.controls += 1;
                let name = cut(&node.name, MINIMAP_NAME_CHARS);
                if !name.is_empty() && band.names.len() < MINIMAP_NAMES && !band.names.contains(&name) {
                    band.names.push(name);
                }
            } else if node.role == "heading" && band.headings.len() < MINIMAP_HEADINGS {
                band.headings.push(cut(&node.name, MINIMAP_HEADING_CHARS));
            }
        }
        bands
            .iter()
            .filter(|(_, band)| band.controls > 0 || !band.headings.is_empty())
            .map(|(i, band)| {
                let mut line = format!("  y={:.0}..{:.0}  {} controls", *i as f64 * height, (*i + 1) as f64 * height, band.controls);
                if !band.headings.is_empty() {
                    line.push_str(&format!("  headings: {}", quoted(&band.headings)));
                }
                if !band.names.is_empty() {
                    line.push_str(&format!("  e.g. {}", quoted(&band.names)));
                }
                line
            })
            .collect()
    }
}

/// The part names a node sits in as one section: the nearest [`SECTION_NAMES`], outermost first,
/// without a name that only begins the next one's words ("Work Experience" before "Work Experience 2").
fn section_of(names: &[&str]) -> String {
    let near: Vec<&str> = names.iter().rev().take(SECTION_NAMES).rev().copied().collect();
    let mut kept: Vec<&str> = Vec::new();
    for (i, name) in near.iter().enumerate() {
        let begins_next = near.get(i + 1).is_some_and(|next| next.to_lowercase().strip_prefix(&name.to_lowercase()).is_some_and(|rest| rest.is_empty() || rest.starts_with(' ')));
        if !begins_next {
            kept.push(name);
        }
    }
    kept.join(" > ")
}

/// What the line of a control says of its twins: its section and its place there, only for a
/// control that has twins (the same role and name) on the page.
fn scope_text(node: &PageNode, identity: &Identity) -> String {
    if !node.is_control() || identity.alike < 2 {
        return String::new();
    }
    let mut text = String::new();
    if !identity.section.is_empty() {
        text.push_str(&format!("in \"{}\"", identity.section));
    }
    if identity.nth > 0 {
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(&format!("#{}", identity.nth));
    }
    text
}

/// Where a node lies against the view.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    Above,
    View,
    Below,
}

const BELOW_HEADER: &str = "BELOW THE SCREEN";
const ABOVE_HEADER: &str = "ABOVE THE SCREEN";

/// One line of the map's text, with what it stands for: whether it is plain text (the first to
/// go for room) and where on the page it is.
struct Line {
    text: bool,
    line: String,
    y: f64,
    /// The nodes it is of: one, or those of a block folded into it.
    of: Vec<u32>,
    /// Whether it says all there is to say of its node.
    whole: bool,
}

/// The lines of the view, with runs of blocks of the same shape folded: a list of results is
/// many cards alike, and the model needs the first few whole and the rest one line each, with
/// the number to act on. A block is a list item with what is under it, or, with no list round
/// them, one period of a run of nodes whose roles repeat.
fn fold(nodes: &[&PageNode], viewport: &Viewport) -> Vec<Line> {
    let blocks = blocks_of(nodes);
    let mut out = Vec::new();
    let mut i = 0;
    let whole = |block: &Block| -> Vec<Line> { block.nodes.iter().map(|node| Line { text: node.is_text(), line: node.line_in(viewport), y: node.y, of: vec![node.id], whole: true }).collect() };
    while i < blocks.len() {
        // How many blocks from here have the same shape as this one; a table's parts are
        // never folded (`TABLE_ROLES`).
        let shape = &blocks[i].shape;
        let foldable = shape.len() > 1 && !shape.iter().any(|role| TABLE_ROLES.contains(role));
        let mut run = 1;
        while foldable && i + run < blocks.len() && blocks[i + run].shape == *shape {
            run += 1;
        }
        if run < FOLD_AFTER {
            for block in &blocks[i..i + run] {
                out.extend(whole(block));
            }
        } else {
            for (k, block) in blocks[i..i + run].iter().enumerate() {
                if k < FULL_BLOCKS || block.holds_set_control() {
                    out.extend(whole(block));
                } else {
                    out.push(Line { text: false, line: block.folded(), y: block.nodes[0].y, of: block.nodes.iter().map(|node| node.id).collect(), whole: false });
                }
            }
        }
        i += run;
    }
    out
}

/// A block of the view: nodes that go together, and the shape they make.
pub(super) struct Block<'a> {
    pub(super) nodes: Vec<&'a PageNode>,
    pub(super) shape: Vec<&'a str>,
}

impl Block<'_> {
    /// Whether a control of the block is set (`SET_STATES`).
    fn holds_set_control(&self) -> bool {
        self.nodes.iter().any(|node| node.is_control() && node.states.iter().any(|state| SET_STATES.contains(&state.as_str())))
    }

    /// The block in one line: its first control, its texts with a number in them (a price, a
    /// rating), and how many more controls it holds.
    pub(super) fn folded(&self) -> String {
        let depth = self.nodes.first().map(|n| n.depth).unwrap_or(0);
        let mut parts: Vec<String> = Vec::new();
        let mut controls = 0;
        // The texts with a number in them, prices first: what tells the cards apart.
        let mut texts: Vec<&str> = self.nodes.iter().filter(|n| n.is_text() && n.name.chars().any(|c| c.is_ascii_digit())).map(|n| n.name.as_str()).collect();
        texts.sort_by_key(|t| !t.contains(['$', '£', '€', '¥', '₩']));
        for node in &self.nodes {
            if node.is_control() {
                controls += 1;
                if controls == 1 {
                    // What the control holds and its state are kept: a run of boxes alike (a code, a row
                    // of fields) folded to its numbers read as empty boxes, and the model believed them.
                    let mut first = format!("{}[{}]", node.role, node.id);
                    if !node.name.is_empty() {
                        first.push_str(&format!(" \"{}\"", node.name));
                    }
                    if !node.value.is_empty() {
                        first.push_str(&format!(" value=\"{}\"", cut(&node.value, FOLDED_VALUE_CHARS)));
                    }
                    if !node.states.is_empty() {
                        first.push_str(&format!(" {}", node.states.join(" ")));
                    }
                    if let Some(href)=node.destination() {
                        first.push_str(&format!(" href={href}"));
                    }
                    parts.push(first);
                } else if let Some(href)=node.destination() {
                    // A folded block may contain several adjacent detail links.
                    parts.push(format!("{}[{}] \"{}\" href={href}",node.role,node.id,node.name));
                }
            }
        }
        // A block with no control keeps the number of its first node, when that is more than a line of text: what a
        // person sees as one thing to press (a header that opens its part of a list of filters, a card the page takes a
        // click on) stays a thing to act on by number, folded or not, with its first words.
        if controls == 0
            && let Some(head) = self.nodes.first().filter(|n| !n.is_text())
        {
            match self.nodes.iter().find(|n| !n.name.is_empty()) {
                Some(named) => parts.push(format!("{}[{}] \"{}\"", head.role, head.id, named.name)),
                None => parts.push(format!("{}[{}]", head.role, head.id)),
            }
        }
        parts.extend(texts.iter().take(FOLDED_TEXTS).map(|t| format!("\"{t}\"")));
        // A block with no control and no figure still says what it is: its first words.
        if parts.is_empty()
            && let Some(first) = self.nodes.iter().find(|n| !n.name.is_empty())
        {
            parts.push(format!("\"{}\"", first.name));
        }
        if controls > 1 {
            parts.push(format!("(+{} controls)", controls - 1));
        }
        format!("{}· {}", indent(depth), parts.join("  "))
    }
}

/// Cuts the view into blocks: each list item with what is under it is one; a run of nodes with
/// roles that repeat with a period is cut at that period; anything else is a block of its own.
fn blocks_of<'a>(nodes: &[&'a PageNode]) -> Vec<Block<'a>> {
    let mut out: Vec<Block<'a>> = Vec::new();
    let mut i = 0;
    while i < nodes.len() {
        if nodes[i].role == "listitem" {
            let depth = nodes[i].depth;
            let mut end = i + 1;
            while end < nodes.len() && nodes[end].depth > depth {
                end += 1;
            }
            out.push(Block { nodes: nodes[i..end].to_vec(), shape: nodes[i..end].iter().map(|n| n.role.as_str()).collect() });
            i = end;
            continue;
        }
        // A run from here whose roles repeat with the shortest period that holds for at least
        // FOLD_AFTER periods.
        let roles: Vec<&str> = nodes[i..].iter().map(|n| n.role.as_str()).collect();
        let found = (2..=MAX_PERIOD.min(roles.len() / FOLD_AFTER)).find(|&p| {
            roles[p..].iter().zip(&roles).take(p * (FOLD_AFTER - 1)).all(|(a, b)| a == b) && roles[0] != "text" && nodes[i].depth <= nodes[i + p].depth
        });
        match found {
            Some(p) => {
                // As many whole periods as hold, cut one block each.
                let mut periods = 1;
                while (periods + 1) * p <= roles.len() && roles[periods * p..(periods + 1) * p] == roles[..p] {
                    periods += 1;
                }
                for k in 0..periods {
                    let slice = &nodes[i + k * p..i + (k + 1) * p];
                    out.push(Block { nodes: slice.to_vec(), shape: slice.iter().map(|n| n.role.as_str()).collect() });
                }
                i += periods * p;
            }
            None => {
                out.push(Block { nodes: vec![nodes[i]], shape: vec![nodes[i].role.as_str()] });
                i += 1;
            }
        }
    }
    out
}

fn cut(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

fn quoted(names: &[String]) -> String {
    names.iter().map(|n| format!("\"{n}\"")).collect::<Vec<_>>().join(" ")
}
