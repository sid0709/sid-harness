//! What a run is told of the Memory Vault: one block of its system prompt, read as the run starts, so the front of the
//! prompt stays the same while it works. The memories are grouped by kind (instructions, then preferences, then facts)
//! and, past the budget, chosen in this order: the pinned ones, those about the site in view, the most used, the most
//! recently changed. Each carries its reference, which the model names when it reports using it (`MemoryUse`).

use std::cmp::Reverse;

use super::{Kind, Memory};

/// The most characters of the block's memories.
pub const PROMPT_CHARS: usize = 8_000;

/// The reference the model names a memory by.
pub fn reference(id: &str) -> String {
    format!("memory:{id}")
}

/// What the block says before the memories.
const HEADING: &str = "The person's Memory Vault: what they told you in earlier orders that lasts. Follow their instructions and keep to their preferences unless this request says otherwise, and use the facts where a task needs them. A memory marked with a site holds on that site only.";

/// The block of the system prompt for `memories`, as a run on `site_in_view` (an address, or empty) is told it, and
/// the ids of the memories it shows. Empty, with none, when there are no memories.
pub fn block(memories: &[Memory], site_in_view: &str) -> (String, Vec<String>) {
    let site = super::site_name(site_in_view);
    let mut ranked: Vec<&Memory> = memories.iter().filter(|memory| !memory.text.trim().is_empty()).collect();
    ranked.sort_by_key(|memory| {
        let here = !memory.site.is_empty() && memory.site == site;
        (!memory.pinned, !here, Reverse(memory.used), Reverse(memory.updated_ms))
    });
    let mut chosen: Vec<(&Memory, String)> = Vec::new();
    let mut spent = 0;
    for memory in &ranked {
        let line = line(memory);
        let size = line.chars().count();
        if spent + size <= PROMPT_CHARS {
            spent += size;
            chosen.push((memory, line));
        }
    }
    if chosen.is_empty() {
        return (String::new(), Vec::new());
    }
    let mut out = String::from(HEADING);
    for kind in Kind::ALL {
        let lines: Vec<&String> = chosen.iter().filter(|(memory, _)| memory.kind == kind).map(|(_, line)| line).collect();
        if lines.is_empty() {
            continue;
        }
        out.push_str(match kind {
            Kind::Instruction => "\nInstructions:\n",
            Kind::Preference => "\nPreferences:\n",
            Kind::Fact => "\nFacts:\n",
        });
        for line in lines {
            out.push_str(line);
        }
    }
    let left = ranked.len() - chosen.len();
    if left > 0 {
        out.push_str(&format!("{left} more memor{} not shown, for room.\n", if left == 1 { "y is" } else { "ies are" }));
    }
    let shown = chosen.iter().map(|(memory, _)| memory.id.clone()).collect();
    (out.trim_end().to_string(), shown)
}

/// One memory as the block shows it; a memory of many lines keeps them under its first.
fn line(memory: &Memory) -> String {
    let text = memory.text.trim().lines().collect::<Vec<_>>().join("\n  ");
    let site = if memory.site.is_empty() { String::new() } else { format!("(on {}) ", memory.site) };
    format!("- {site}{text} [{}]\n", reference(&memory.id))
}
