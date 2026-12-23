//! The maps of a page's frames of other sites put into the page's own, each under the frame element that shows it.

use std::collections::HashMap;

use serde_json::{Value, json};

use super::{MOST_JOINED, Part, SIZE_SLACK, number, shifted};
use crate::browse::ChildFrame;

/// The scheme, host and port of an address.
fn origin(url: &str) -> &str {
    let after = url.find("://").map_or(0, |at| at + 3);
    url[after..].find('/').map_or(url, |end| &url[..after + end])
}

/// A frame element of the page's own map whose document the page script could not enter.
struct Host {
    /// Its place in the map's nodes.
    at: usize,
    id: u32,
    depth: u64,
    /// Its document's box, in the page's coordinates.
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    origin: String,
}

/// Where the numbers of a frame's nodes may begin: at a round one past the page's own, so that they stay as they are while the page, or a
/// frame before it, gets new things (`page.js` numbers a thing once).
const NUMBERS: u32 = 10_000;

/// Joins the maps of `frames`, each measured (its size and address) and read by `read`, to the page's own `map`: each
/// under the frame element whose box fits it (the same size, of the same site when several do), its nodes moved to
/// where the frame is on the page, numbered well after the page's own (`NUMBERS`), and cut to the frame's box; the fields it requires
/// join the page's, and the control that has the keyboard in it becomes the page's focus when the page passed the
/// keyboard on to it. A frame that fits no frame element (one the page hides, one of a frame of another site) is left
/// out, and so are all but the `MOST_JOINED` biggest.
pub(super) fn join(map: &mut Value, frames: &[(ChildFrame, Value)], read: impl Fn(&ChildFrame) -> Option<Value>) -> Vec<Part> {
    let Some(nodes) = map.pointer("/page/nodes").and_then(Value::as_array).cloned() else {
        return Vec::new();
    };
    let at = |node: &Value, key: &str| node[key].as_f64().unwrap_or(0.0);
    let hosts: Vec<Host> = nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| node["sealed"].is_object())
        .map(|(at_index, node)| Host {
            at: at_index,
            id: number(&node["id"]).unwrap_or(0),
            depth: node["depth"].as_u64().unwrap_or(0),
            x: at(node, "x") + at(&node["sealed"], "dx"),
            y: at(node, "y") + at(&node["sealed"], "dy"),
            w: at(&node["sealed"], "w"),
            h: at(&node["sealed"], "h"),
            origin: origin(node["sealed"]["src"].as_str().unwrap_or_default()).to_owned(),
        })
        .collect();
    let mut next = nodes.iter().filter_map(|node| number(&node["id"])).max().unwrap_or(0);
    let mut next_frame = nodes.iter().filter_map(|node| number(&node["frame"])).max().unwrap_or(0);
    let mut used = vec![false; hosts.len()];
    let mut parts = Vec::new();
    // The page passed the keyboard on to a frame of another site: the control that has it there is the focus, taken
    // from the frame whose document has the focus, else from the first with a focused control.
    let focus_in_frame = map["focus"]["tag"] == "iframe";
    let mut focus_from: Option<bool> = None;
    let mut under: HashMap<usize, Vec<Value>> = HashMap::new();
    let mut matched: Vec<(&ChildFrame, usize)> = Vec::new();
    for (frame, measured) in frames {
        let (width, height) = (at(&measured["viewport"], "width"), at(&measured["viewport"], "height"));
        if width <= 0.0 || height <= 0.0 {
            continue;
        }
        let url = measured["url"].as_str().unwrap_or(frame.url.as_str());
        let fits: Vec<usize> = (0..hosts.len())
            .filter(|&i| !used[i] && (hosts[i].w - width).abs() <= SIZE_SLACK && (hosts[i].h - height).abs() <= SIZE_SLACK)
            .collect();
        let Some(&i) = fits.iter().find(|&&i| hosts[i].origin == origin(url)).or(fits.first()) else { continue };
        used[i] = true;
        matched.push((frame, i));
    }
    matched.sort_by(|(_, a), (_, b)| (hosts[*b].w * hosts[*b].h).total_cmp(&(hosts[*a].w * hosts[*a].h)));
    matched.truncate(MOST_JOINED);
    matched.sort_by_key(|(_, i)| hosts[*i].at);
    for (frame, i) in matched {
        let Some(child) = read(frame) else { continue };
        let host = &hosts[i];
        let own = child.pointer("/page/nodes").and_then(Value::as_array).cloned().unwrap_or_default();
        let count = own.iter().filter_map(|node| number(&node["id"])).max().unwrap_or(0);
        let frames_inside = own.iter().filter_map(|node| number(&node["frame"])).max().unwrap_or(0);
        let (dx, dy) = (host.x - at(&child["viewport"], "scrollX"), host.y - at(&child["viewport"], "scrollY"));
        next = next.next_multiple_of(NUMBERS);
        let mut kept = Vec::new();
        for mut node in own {
            let (x, y, w, h) = (at(&node, "x") + dx, at(&node, "y") + dy, at(&node, "w"), at(&node, "h"));
            if x >= host.x + host.w || x + w < host.x || y >= host.y + host.h || y + h < host.y {
                continue;
            }
            node["id"] = json!(next + number(&node["id"]).unwrap_or(0));
            node["x"] = json!(x);
            node["y"] = json!(y);
            node["depth"] = json!(host.depth + 1 + node["depth"].as_u64().unwrap_or(0));
            node["frame"] = json!(next_frame + 1 + number(&node["frame"]).unwrap_or(0));
            kept.push(node);
        }
        under.insert(host.at, kept);
        if let Some(required) = child["required"].as_array() {
            let mut moved: Vec<Value> = required.iter().map(|field| shifted_y(field, dy)).collect();
            if let Some(page_required) = map["required"].as_array_mut() {
                page_required.append(&mut moved);
            }
        }
        let has_focus = child["hasFocus"] == true;
        if focus_in_frame && child["focus"].is_object() && (focus_from.is_none() || has_focus && focus_from == Some(false)) {
            map["focus"] = shifted(&child["focus"], dx, dy);
            focus_from = Some(has_focus);
        }
        parts.push(Part { frame: frame.id.clone(), host: host.id, base: next, count });
        next += count;
        next_frame += frames_inside + 1;
    }
    if !under.is_empty() {
        let mut joined = Vec::with_capacity(nodes.len());
        for (index, node) in nodes.into_iter().enumerate() {
            joined.push(node);
            if let Some(kept) = under.remove(&index) {
                joined.extend(kept);
            }
        }
        map["page"]["nodes"] = Value::Array(joined);
    }
    parts
}

/// A required field (`{label, answered, y}`) moved down by `dy`.
fn shifted_y(field: &Value, dy: f64) -> Value {
    let mut moved = field.clone();
    if let Some(y) = field["y"].as_f64() {
        moved["y"] = json!(y + dy);
    }
    moved
}
