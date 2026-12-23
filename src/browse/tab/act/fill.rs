//! A `fill`: the controls of one list (`action::Entry`) brought to hold what they were given, all in one go. The page script does
//! it (`page_fill.js`): it types, chooses and sets in the page itself, one control after the other with the page's own work in
//! between, waits for what an answer brings, and reads all of them back. What no script can do, or may see, goes by the
//! browser's own input: a file, and the words of a private detail. A control that does not take its value holds nothing else up,
//! and what is told of each is what the page then shows.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::{ActionResult, Error, browser_error};
use crate::{
    act::fill::on_of,
    action::{Action, Entry, Kind, Target},
    anchor,
    browse::{PageId, tab::Tab},
    mission::Told,
    page::PageMap,
    words::t,
};

/// Why what was planned on a page the person has used since is not done.
pub(super) const TAKEN: &str = "The person used the page since the last look: a fresh look is needed.";
/// How long a control that was on no look yet is waited for, and how often it is looked for.
const COMES: Duration = Duration::from_millis(2500);
const COMES_LOOK: Duration = Duration::from_millis(250);
/// How many calls in a row may bring no control to its end before the rest is given up.
const IDLE: usize = 3;

/// The control of an entry as the page script is told it, for `kind`.
fn control(action: &Action, kind: &str) -> Value {
    let target = action.target.clone().unwrap_or_default();
    json!({ "id": target.id, "role": target.role, "name": target.name, "kind": kind })
}

/// An entry as the page script takes it. `None` for one that is not the script's to do.
fn scripted(action: &Action) -> Option<Value> {
    let (kind, key, held) = match (&action.entry, &action.kind) {
        (Some(Entry { on: Some(on), .. }), _) => ("set", "on", json!(on)),
        (_, Kind::Choose { option, .. }) => ("choose", "text", json!(option)),
        (_, Kind::Type { text, secret, vault: None }) if !*secret || text.is_empty() => ("type", "text", json!(text)),
        _ => return None,
    };
    let mut entry = control(action, kind);
    entry[key] = held;
    if action.entry.as_ref().is_some_and(|entry| entry.anew) {
        entry["anew"] = json!(true);
    }
    Some(entry)
}

/// What the page says of an entry, as the result of its action. What the control shows is told where it is not what was given in
/// the same words, and then the browser has not proved it.
fn read(found: &Value, result: &mut ActionResult) {
    let words = |key: &str| found[key].as_str().filter(|words| !words.is_empty());
    if found["holds"] != true {
        result.error = words("why").unwrap_or("the page did not say what became of it").to_owned();
        return;
    }
    let near = words("picked").filter(|_| found["near"] == true);
    let told = [
        near.map(|picked| format!("it took {picked:?}, the one option like it")),
        words("shows").map(|shown| format!("it shows {shown:?}")),
        words("offers").map(|offers| format!("it keeps the words as written, and its list offers {offers}")),
        (found["unsure"] == true).then(|| "it was given it, and nothing on the page shows that it took it".to_owned()),
        words("marks").map(|said| format!("the page says of it: {said:?}")),
    ];
    result.ok = true;
    result.skipped = found["was"] == true;
    result.detail = told.into_iter().flatten().collect::<Vec<_>>().join("; ");
    result.proved = result.detail.is_empty();
}

impl Tab {
    /// Brings about the entries of one fill, and says of each what became of it.
    pub(super) fn fill(&mut self, actions: &[Action]) -> Result<Vec<ActionResult>, Error> {
        let started = Instant::now();
        self.teller.tell(Told::Action(t("Filling in the form").into()));
        let mut results: Vec<ActionResult> = actions.iter().map(|action| ActionResult { id: action.id.clone(), ..ActionResult::default() }).collect();
        let mut seen = Vec::new();
        let mut unseen = Vec::new();
        for (at, action) in actions.iter().enumerate() {
            match self.barred(action)?.or_else(|| self.missing_detail(action)) {
                Some(why) => results[at].error = why,
                None if action.target.is_some() => seen.push((at, action.clone())),
                None => unseen.push(at),
            }
        }
        self.bring(&seen, &mut results)?;
        // A control named by its words that no look showed: an answer just given may have brought it.
        let until = Instant::now() + COMES;
        while !unseen.is_empty() && self.goes_on()? {
            let found = self.find_named(actions, &mut unseen, &mut results);
            self.bring(&found, &mut results)?;
            if unseen.is_empty() || Instant::now() >= until {
                break;
            }
            self.wait(COMES_LOOK).map_err(browser_error)?;
        }
        if self.pace.taken() != self.taken_at_look {
            for result in results.iter_mut().filter(|result| !result.ok && result.error.is_empty()) {
                result.skipped = true;
                result.error = TAKEN.into();
            }
        }
        self.filled = true;
        let ms = started.elapsed().as_millis() as u64;
        self.diagnostic(json!({"phase": "fill", "controls": results.len(), "hold": results.iter().filter(|result| result.ok).count(), "ms": ms}));
        if let Some(last) = results.last_mut() {
            last.ms = ms;
        }
        Ok(results)
    }

    /// Whether the run still has the page as it was when it looked.
    fn goes_on(&self) -> Result<bool, Error> {
        self.check().map_err(browser_error)?;
        Ok(self.pace.taken() == self.taken_at_look)
    }

    /// Brings about entries whose controls are on the last map. Files go first: what a page reads out of one it may write into its
    /// other fields. Private details go last, by the browser's own input.
    fn bring(&mut self, entries: &[(usize, Action)], results: &mut [ActionResult]) -> Result<(), Error> {
        let (by_script, rest): (Vec<_>, Vec<_>) = entries.iter().partition(|(_, action)| scripted(action).is_some());
        let (files, private): (Vec<_>, Vec<_>) = rest.into_iter().partition(|(_, action)| matches!(action.kind, Kind::Upload { .. }));
        for (at, action) in files {
            if self.goes_on()? {
                self.give_file(action, &mut results[*at]);
            }
        }
        self.write(&by_script, results)?;
        let left = !private.is_empty();
        for (at, action) in private {
            if self.goes_on()?
                && let Err(why) = self.type_private(action, &mut results[*at])
            {
                results[*at].error = why;
            }
        }
        if left {
            // With nothing to fill, the script leaves the last field, which the page may check only then.
            let _ = self.page.script(PageId::Run, "fill", json!({"entries": []}));
        }
        Ok(())
    }

    /// Has the page script fill what it can, call after call until each control had its turn: a call answers within a few seconds,
    /// so that the person can stop the run or take the page in the middle of a long form.
    fn write(&mut self, entries: &[&(usize, Action)], results: &mut [ActionResult]) -> Result<(), Error> {
        let mut asked: Vec<Value> = entries.iter().filter_map(|(_, action)| scripted(action)).collect();
        let mut left = asked.len();
        let mut idle = 0;
        while left > 0 && idle < IDLE && self.goes_on()? {
            if let Some(next) = asked.iter().position(|entry| entry["done"].is_null())
                && let Ok((x, y)) = self.point(&entries[next].1, (-1.0, -1.0))
            {
                self.move_cursor(x, y, false);
            }
            let answer = self.page.script(PageId::Run, "fill", json!({"entries": asked}));
            let found = match &answer {
                Ok(Value::Array(found)) if found.len() == asked.len() => found,
                other => {
                    let why = other.as_ref().err().map_or("its answer cannot be read", |error| error.message.as_str());
                    for ((at, _), entry) in entries.iter().zip(&asked) {
                        match &entry["done"] {
                            Value::Null => results[*at].error = format!("the page went away while it was filled in: {why}"),
                            done => read(done, &mut results[*at]),
                        }
                    }
                    return Ok(());
                }
            };
            for (entry, found) in asked.iter_mut().zip(found) {
                let (at, other) = if found["more"] == true { ("more", "done") } else { ("done", "more") };
                entry[at] = found.clone();
                entry[other] = Value::Null;
            }
            let open = asked.iter().filter(|entry| entry["done"].is_null()).count();
            // A call brings at least one control to its end, unless the person stopped it before.
            idle = if open < left { 0 } else { idle + 1 };
            left = open;
        }
        for ((at, _), entry) in entries.iter().zip(&asked) {
            if !entry["done"].is_null() {
                read(&entry["done"], &mut results[*at]);
            } else if left > 0 && self.pace.taken() == self.taken_at_look {
                results[*at].error = entry["more"]["why"].as_str().unwrap_or("the page did not get to it").to_owned();
            }
        }
        Ok(())
    }

    /// The keyboard goes back to the last field that was filled in, which was left for the page to check it: what comes next without a
    /// control of its own is for that field.
    pub(super) fn back_to_last(&mut self) -> Result<(), String> {
        if std::mem::take(&mut self.filled) && self.measured()?["focusId"].as_u64() == Some(0) {
            self.page.script(PageId::Run, "fill", json!({"back": true}))?;
        }
        Ok(())
    }

    /// An option of a list that is no native one, for a choice by itself: of the list it names, else of the control that has the
    /// keyboard.
    pub(super) fn choose_drawn(&mut self, action: &Action) -> Result<String, String> {
        let mut action = action.clone();
        if action.target.is_none() {
            self.back_to_last()?;
            let id = self.measured()?["focusId"].as_u64().and_then(|id| u32::try_from(id).ok()).filter(|id| *id > 0);
            action.target = Some(Target { id: id.ok_or("No list has the keyboard: name the one to choose in by its target.")?, ..Target::default() });
        }
        let mut results = [ActionResult::default()];
        self.write(&[&(0, action.clone())], &mut results).map_err(|error| error.message)?;
        self.filled = true;
        let [result] = results;
        match (&action.kind, result.ok) {
            (Kind::Choose { option, .. }, true) if result.proved => Ok(option.clone()),
            (_, true) => Ok(result.detail),
            _ if result.error.is_empty() => Err(TAKEN.into()),
            _ => Err(result.error),
        }
    }

    /// Hands the page a file, and sees whether it says that it has it, which it may have said in part before.
    pub(super) fn give_file(&mut self, action: &Action, result: &mut ActionResult) {
        let Kind::Upload { x, y, resource, .. } = &action.kind else { return };
        let name = self.path_of(resource).and_then(|path| Some(path.file_name()?.to_string_lossy().into_owned())).unwrap_or_default();
        let mut asked = control(action, "file");
        asked["text"] = json!(name);
        let ask = |tab: &Self, entry: &Value| tab.page.script(PageId::Run, "fill", json!({"entries": [entry]})).map(|found| found[0].clone()).unwrap_or_default();
        let said = ask(self, &asked)["said"].as_u64().unwrap_or_default();
        match self.upload(action, resource, (*x, *y)) {
            Ok(given) => {
                asked["said"] = json!(said);
                let found = ask(self, &asked);
                result.ok = true;
                result.detail = given;
                if found["holds"] != true || found["unsure"] == true {
                    result.detail.push_str(", and the page does not show it");
                }
                if let Some(kinds) = found["takes"].as_str() {
                    result.detail.push_str(&format!(", and the page asks for another kind of file there: {kinds}"));
                }
                result.proved = found["holds"] == true && found["unsure"] != true && found["takes"].is_null();
            }
            Err(why) => result.error = why,
        }
    }

    /// Types what no script is given: the script makes the field ready and says afterwards how much of it the field holds.
    fn type_private(&mut self, action: &Action, result: &mut ActionResult) -> Result<(), String> {
        let Kind::Type { text, vault, .. } = &action.kind else { return Err("it is not a value to type".into()) };
        let ask = |kind: &str| self.page.script(PageId::Run, "fill", json!({"entries": [control(action, kind)]}));
        if let Some(why) = ask("enter")?[0]["why"].as_str() {
            return Err(why.to_owned());
        }
        let state = self.measured()?;
        if state["focusId"].as_u64() != action.target.as_ref().map(|target| u64::from(target.id)) {
            return Err("it did not take the keyboard".into());
        }
        let words = vault.as_ref().map_or_else(|| Some(text.clone()), |key| self.secrets.get(key)).unwrap_or_default();
        match vault {
            Some(key) => self.type_detail(key, &state)?,
            None => self.type_text(text, true, &state)?,
        }
        let (typed, held) = (words.encode_utf16().count() as u64, ask("length")?[0]["length"].as_u64().unwrap_or(0));
        if held == 0 {
            return Err("it stayed empty".into());
        }
        result.ok = true;
        result.proved = held == typed;
        if !result.proved {
            result.detail = format!("it holds {held} characters where {typed} were typed");
        }
        Ok(())
    }

    /// The entries whose controls the page has now, each aimed at its own, on a map read afresh: from then on the numbers are of
    /// this map. The others stay in `unseen`, each with why.
    fn find_named(&self, actions: &[Action], unseen: &mut Vec<usize>, results: &mut [ActionResult]) -> Vec<(usize, Action)> {
        let map = self.page.script(PageId::Run, "snapshot", Value::Null).ok();
        let map = map.and_then(|found| serde_json::from_value::<PageMap>(found["page"].clone()).ok()).unwrap_or_default();
        let identities = map.identities();
        let mut found = Vec::new();
        unseen.retain(|at| {
            let mut action = actions[*at].clone();
            match anchor::find_field(&map, &action.label, &action.within) {
                Ok(node) => {
                    let (node, identity) = (&map.nodes[node], &identities[node]);
                    action.target = Some(anchor::target_of(node, identity));
                    // Words for a box say which way it is to stand.
                    if let (Some(entry), Kind::Type { text, .. }) = (&mut action.entry, &action.kind)
                        && ["checkbox", "switch", "radio", "menuitemcheckbox", "menuitemradio"].contains(&node.role.as_str())
                    {
                        entry.on = on_of(text, &node.name);
                    }
                    results[*at].error.clear();
                    found.push((*at, action));
                    false
                }
                Err(why) => {
                    results[*at].error = why;
                    true
                }
            }
        });
        found
    }
}
