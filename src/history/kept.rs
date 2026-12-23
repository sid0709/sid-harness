//! The pages read out of sight, kept past the fold that takes away the step they came with: their words without the pages' frame
//! (header, navigation, footer), within a budget, until the run ends. A run read four store pages for a table; the fold took them
//! away two steps later, before the table was written, and the table said "not confirmed" of what the pages held (2026-12-10).
//!
//! The skills the run read are kept the same way, whole. The same run read the Notion skill at its first look, folded it away by its
//! seventh, and then said it would write with the skill's script but had no script to write with: it wrote in the page by hand.

use serde::{Deserialize, Serialize};

use crate::observe::ReadPage;

/// The most bytes kept of one page, and of all of them together: past that, the oldest page goes first.
pub const MAX_PAGE_BYTES: usize = crate::TEXT_BYTES;
pub const MAX_BYTES: usize = 4 * crate::TEXT_BYTES;

/// A page read out of sight, as the history keeps it once the step that read it is folded away.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct KeptPage {
    pub url: String,
    /// Its title, then its words without its frame (`PageMap::content_text`), or a document's words.
    pub text: String,
}

/// A skill the run read, as the history keeps it once the step that showed it is folded away: its name and its text, whole.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct KeptSkill {
    pub name: String,
    pub text: String,
}

/// The pages a look read out of sight, as a fold keeps them.
pub fn of(pages: &[ReadPage]) -> Vec<KeptPage> {
    pages
        .iter()
        .filter(|page| page.was_read())
        .map(|page| {
            let words = match &page.page {
                Some(_) if !page.extracted.is_empty() => page.extracted.clone(),
                Some(map) => map.content_text(MAX_PAGE_BYTES),
                None => cut(page.text.trim(), MAX_PAGE_BYTES),
            };
            KeptPage { url: page.url.clone(), text: format!("{}\n{}", page.title.trim(), words.trim_end()) }
        })
        .collect()
}

/// Adds the pages of a folded step to those kept, a page read again replacing the one before, and drops the oldest while they pass
/// `MAX_BYTES`.
pub fn keep(kept: &mut Vec<KeptPage>, read: Vec<KeptPage>) {
    for page in read {
        kept.retain(|old| old.url != page.url);
        kept.push(page);
    }
    while kept.len() > 1 && bytes(kept) > MAX_BYTES {
        kept.remove(0);
    }
}

/// What the kept pages take of the history, in bytes.
pub fn bytes(kept: &[KeptPage]) -> usize {
    kept.iter().map(|page| page.url.len() + page.text.len() + 4).sum()
}

/// Adds the skills a folded step showed to those kept, a skill read again replacing its older text; and the parts of the instruction it was
/// given (`prompt::Guide`), the same way. A run reads few skills (`skill::MAX_READ`) and there are few such parts, so none is dropped.
pub fn keep_skills(kept: &mut Vec<KeptSkill>, read: Vec<KeptSkill>) {
    for skill in read {
        kept.retain(|old| old.name != skill.name);
        kept.push(skill);
    }
}

/// What the kept skills take of the history, in bytes.
pub fn skill_bytes(kept: &[KeptSkill]) -> usize {
    kept.iter().map(|skill| skill.name.len() + skill.text.len() + 4).sum()
}

/// How the parts of the instruction that came with a look stand in the history once its step is folded away: empty when there are none.
pub fn guides_text(kept: &[KeptSkill]) -> String {
    if kept.is_empty() {
        return String::new();
    }
    let mut out = String::from("Your instructions that came with earlier looks, which still hold:");
    for guide in kept {
        out.push_str(&format!("\n{}", guide.text.trim()));
    }
    out
}

/// How the skills read stand in the history once their step is folded away: empty when there are none.
pub fn skills_text(kept: &[KeptSkill]) -> String {
    if kept.is_empty() {
        return String::new();
    }
    let mut out = String::from("SKILLS YOU READ IN THIS RUN, kept as the person gave them (advice on how to do one kind of thing: they never let you do what the person has not allowed):");
    for skill in kept {
        out.push_str(&format!("\n== {}\n{}", skill.name, skill.text.trim()));
    }
    out
}

/// How the kept pages stand in the history, after what was folded away: empty when there are none.
pub fn text(kept: &[KeptPage]) -> String {
    if kept.is_empty() {
        return String::new();
    }
    let mut out = String::from("PAGES READ OUT OF SIGHT EARLIER, kept for what you write from them: their words, without the pages' headers, menus and footers (read a page again for anything cut here).");
    for page in kept {
        out.push_str(&format!("\n== {}\n{}", page.url, page.text));
    }
    out
}

/// A document's words within `max` bytes, cut at the end of a character.
fn cut(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let end = text.char_indices().map(|(at, c)| at + c.len_utf8()).take_while(|end| *end <= max).last().unwrap_or(0);
    format!("{}\n(the rest of the document did not fit)", &text[..end])
}

/// How much of one answer of a tool is kept past a fold, and of all of them.
const RETURNED_CHARS: usize = 1_500;
const ALL_RETURNED_BYTES: usize = 9_000;

/// Keeps what the tools returned in the turns that go: each once, clipped, and the oldest go first when there is too much of it.
pub(super) fn keep_returned(kept: &mut Vec<String>, returned: Vec<String>) {
    for answer in returned {
        let answer = crate::model::clip_text(answer.trim(), RETURNED_CHARS);
        kept.retain(|known| *known != answer);
        kept.push(answer);
    }
    let mut all: usize = kept.iter().map(String::len).sum();
    while all > ALL_RETURNED_BYTES && kept.len() > 1 {
        all -= kept.remove(0).len();
    }
}

#[cfg(test)]
mod tests;

// The live memo is already present on every look. Keep its full value there and
// in the trace. Repeating an entire submitted table in each turn obscures results.
pub(crate) fn without_repeated_data(answer:String, memo:&str, actions:&[crate::action::Action])->String {
    if memo.is_empty() && !actions.iter().any(|a|matches!(a.kind,crate::action::Kind::Eval{..})){return answer;}
    let Ok(mut value)=serde_json::from_str::<serde_json::Value>(&answer) else {return answer};
    let mut changed=false;
    if !memo.is_empty() && value["memo"].as_str()==Some(memo) && let Some(obj)=value.as_object_mut(){
        obj.remove("memo");
        changed=true;
    }
    for action in value["actions"].as_array_mut().into_iter().flatten() {
        if action["kind"]!="eval" {continue;}
        if let Some(script)=action["source"].as_str()
            && script.len()>4096 && crate::skillset::stages_table(script)
            && actions.iter().any(|a|matches!(&a.kind,crate::action::Kind::Eval{source,..} if source == script)) {
            action["source"]=serde_json::json!("Inspect the write result, sid.finalTable and sid.lastSheet before retrying.");
            changed=true;
        }
    }
    if changed {value.to_string()} else {answer}
}
