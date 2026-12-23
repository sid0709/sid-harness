//! The looks of recorded runs: for each, its screenshot, the lines of its map that are on the screen, and what the driving model did next.

use std::path::{Path, PathBuf};

use serde_json::Value;

/// One line of a map: `role[number] "name" value="..." states @x,y wxh`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub role: String,
    pub number: u32,
    pub name: String,
    pub value: String,
    pub states: Vec<String>,
}

/// One recorded look.
#[derive(Clone, Debug, Default)]
pub struct Look {
    pub picture: PathBuf,
    /// The lines on the screen, in the page's order.
    pub shown: Vec<Line>,
    /// The number the driving model clicked first, when that is what it did.
    pub clicked: Option<u32>,
    /// The task and the run's notes, as the driving model was told them.
    pub task: String,
    pub notes: String,
}

/// Every look that has a picture and a map, oldest first.
pub fn looks(runs: &Path) -> Result<Vec<Look>, String> {
    let mut found = Vec::new();
    let mut folders = folders(runs)?;
    folders.sort();
    for run in folders {
        for leg in self::folders(&run).unwrap_or_default() {
            for step in 1..=999 {
                let at = |end: &str| leg.join(format!("{step:03}.{end}"));
                let (Ok(map), Ok(calls)) = (std::fs::read_to_string(at("page.txt")), std::fs::read_to_string(at("model.json"))) else {
                    if at("json").exists() { continue } else { break }
                };
                if !at("jpg").exists() {
                    continue;
                }
                if let Some(look) = look(at("jpg"), &map, &calls) {
                    found.push(look);
                }
            }
        }
    }
    Ok(found)
}

fn folders(at: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = std::fs::read_dir(at).map_err(|error| format!("{}: {error}", at.display()))?;
    Ok(entries.flatten().map(|entry| entry.path()).filter(|path| path.is_dir()).collect())
}

fn look(picture: PathBuf, map: &str, calls: &str) -> Option<Look> {
    let calls: Vec<Value> = serde_json::from_str(calls).ok()?;
    // A call with no kind is the driving model's; the last one is the answer that was used.
    let call = calls.iter().rfind(|call| call["kind"].is_null())?;
    let messages = call["messages"].as_array()?;
    let told = |message: Option<&Value>| message.and_then(|message| message["text"].as_str()).unwrap_or_default().to_owned();
    let (system, last) = (told(messages.first()), told(messages.last()));
    let reply: Value = serde_json::from_str(call["content"].as_str()?).unwrap_or(Value::Null);
    let first = &reply["actions"][0];
    Some(Look {
        picture,
        shown: shown(map),
        clicked: (first["kind"] == "click").then(|| first["target"].as_u64()).flatten().map(|number| number as u32),
        task: part(&system, "# The task", "\n# "),
        notes: part(&last, "Your notes so far:", "Answer with the JSON object."),
    })
}

/// What stands between two marks, without them.
fn part(text: &str, from: &str, to: &str) -> String {
    let Some((_, rest)) = text.split_once(from) else { return String::new() };
    rest.split_once(to).map_or(rest, |(inside, _)| inside).trim().to_owned()
}

/// The numbered lines of the part of a map that is on the screen, those the screen cuts left out.
pub fn shown(map: &str) -> Vec<Line> {
    map.lines()
        .skip_while(|line| !line.starts_with("VIEW "))
        .skip(1)
        .take_while(|line| !["ABOVE THE SCREEN", "BELOW THE SCREEN", "MINIMAP", "SEEN ON THE SCREEN"].iter().any(|head| line.starts_with(head)))
        .filter(|line| !line.contains("(cut off at the screen's"))
        .filter_map(line)
        .collect()
}

fn line(text: &str) -> Option<Line> {
    let text = text.trim_start();
    let (role, rest) = text.split_once('[')?;
    let (number, rest) = rest.split_once(']')?;
    if role.is_empty() || !role.chars().all(|c| c.is_ascii_lowercase()) {
        return None;
    }
    let mut line = Line { role: role.into(), number: number.parse().ok()?, ..Line::default() };
    let mut rest = rest.trim_start();
    if let Some((name, after)) = quoted(rest) {
        line.name = name;
        rest = after;
    }
    if let Some((before, after)) = rest.split_once("value=")
        && let Some((value, after)) = quoted(after)
    {
        line.states = words(before);
        line.value = value;
        rest = after;
    }
    line.states.extend(words(rest));
    Some(line)
}

/// The words of a quoted text at the start, and what follows it. A quote inside a name is not told from the last one, so such a line ends early.
fn quoted(text: &str) -> Option<(String, &str)> {
    let rest = text.strip_prefix('"')?;
    let end = rest.find('"')?;
    Some((rest[..end].to_owned(), &rest[end + 1..]))
}

/// The states among what is left of a line: its box, its address and the part it is in are none.
fn words(text: &str) -> Vec<String> {
    text.split_whitespace().take_while(|word| !word.starts_with('@')).filter(|word| word.chars().all(|c| c.is_ascii_lowercase())).map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lines_on_the_screen_are_read_with_their_values_and_states() {
        let map = "VIEW y=0..700 of 2000\nmain[1] @0,0 800x2000\n  textbox[2] \"Name\" required value=\"Jane\" focused @10,20 200x24\n  checkbox[3] \"Send news\" checked @10,60 20x20\n  \"some words\"\n  button[4] \"Go on\" @10,690 90x40 (cut off at the screen's bottom)\nBELOW THE SCREEN\n  button[5] \"Send\" @10,900 90x40\n";
        let lines = shown(map);
        assert_eq!(lines.iter().map(|line| line.number).collect::<Vec<_>>(), [1, 2, 3]);
        assert_eq!((lines[1].name.as_str(), lines[1].value.as_str()), ("Name", "Jane"));
        assert_eq!((lines[1].states.clone(), lines[2].states.clone()), (vec!["required".to_owned(), "focused".into()], vec!["checked".to_owned()]));
    }

    #[test]
    fn a_look_knows_what_was_clicked_and_what_the_run_was_told() {
        let calls = serde_json::json!([
            {"kind": "decision", "messages": [], "content": "{}"},
            {"messages": [{"role": "system", "text": "Rules.\n# The task\n\nOrder it.\n# What the person allows\nall"}, {"role": "user", "text": "Step 2\nYour notes so far:\nin the basket\nAnswer with the JSON object."}],
             "content": "{\"actions\":[{\"kind\":\"click\",\"target\":4}]}"},
        ]);
        let look = look("1.jpg".into(), "VIEW y=0..700 of 700\n  button[4] \"Pay\" @1,1 5x5\n", &calls.to_string()).unwrap();
        assert_eq!((look.clicked, look.task.as_str(), look.notes.as_str()), (Some(4), "Order it.", "in the basket"));
        assert_eq!(look.shown.len(), 1);
    }
}
