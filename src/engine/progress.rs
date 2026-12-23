//! What the run has done to each control, so that a run going round in circles is told so, and
//! then stopped.
//!
//! A form that moves under the agent (a section added, a field hidden by a tick) can send it
//! round: tick a box, see it wrong, tick it again. A recorded run ticked "I currently work here"
//! eighteen times for three jobs, one of which should have been ticked, and typed a date into
//! the same box ten times. The model cannot see the circle from inside it, since each step reads
//! sensibly; the harness can, since it holds every action and what it did to the control.
//!
//! So it counts, for each control (named across looks by its role, name, section and place:
//! `Target::identity`), how many times its tick flipped and how many times the same text was typed
//! into it. Past a few, the model is told the history, with a picture where it can have one, and to
//! leave the control until it has read what it holds. Past a few more, the run ends and says which
//! control would not settle, since another step would be the same step.
//!
//! Nothing here knows a site, a caption or a widget: it counts what was done to what.

use std::collections::{BTreeMap, HashMap};

use crate::action::{Action, Kind};
use crate::observe::ActionResult;
use crate::session::Session;

/// The most entries of a control's history kept, and told.
const MAX_LOG: usize = 6;
/// The most characters of a typed text told in a history.
const TEXT_CHARS: usize = 24;

/// What was done to one control.
#[derive(Clone, Debug, Default)]
pub struct Touched {
    /// The control as the model is told it: `checkbox "I currently work here" in "Work Experience 2"`.
    pub label: String,
    /// How many times its tick changed.
    pub flips: u32,
    /// How many times each text was typed into it.
    pub typed: HashMap<String, u32>,
    /// What was done to it, newest last, as far as it is kept.
    pub log: Vec<String>,
    /// Whether the model was told it goes round in circles.
    pub warned: bool,
}

impl Touched {
    /// The most times one thing was repeated on the control.
    fn worst(&self) -> u32 {
        self.flips.max(self.typed.values().copied().max().unwrap_or(0))
    }

    fn history(&self) -> String {
        self.log.join("; ")
    }
}

/// What a control that goes round in circles earns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trip {
    /// The model is told, and shown the screen.
    Warn { label: String, times: u32, history: String },
    /// The run ends.
    Stop { label: String, times: u32, history: String },
}

/// A pick that failed and that no later pick on the same control made good.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Unmade {
    /// The control as the page labels it.
    control: String,
    option: String,
    why: String,
    /// The browser named no control for it, and it was filed under the one the action before took hold of: a
    /// guess, which a pick sent while no list had the keyboard never reached.
    guessed: bool,
}

/// The roles of the items of a list, which a click picks.
const OPTION_ROLES: &[&str] = &["option", "menuitem", "menuitemradio", "treeitem", "listitem", crate::page::SEEN];

/// The longest reason of a failed pick that is told.
const WHY_CHARS: usize = 90;

/// The run's record of what it did to each control.
#[derive(Clone, Debug, Default)]
pub struct Progress {
    /// The page the run plans on, and the tab it is in: the same field of the same form is another control on another page, and a
    /// run that fills in one form after the other does not go round in circles. One was ended at the fifth of six (2026-12-23).
    page: String,
    controls: HashMap<String, Touched>,
    /// The control the last action took hold of, which the typing that follows goes to.
    holding: Option<String>,
    /// The picks that failed, by control, until one on that control took.
    unmade: BTreeMap<String, Unmade>,
}

impl Progress {
    /// What is done from here on is done to this page.
    pub fn on(&mut self, page: String) {
        if self.page != page {
            self.page = page;
            self.holding = None;
        }
    }

    /// Takes in what the actions just done did. `warn` and `stop` are how many repeats of one thing
    /// on one control earn the model a word and end the run; 0 turns either off.
    pub fn note(&mut self, results: &[ActionResult], by_id: &HashMap<String, Action>, warn: u32, stop: u32) -> Vec<Trip> {
        let page = self.page.clone();
        let here = |control: String| format!("{page} {control}");
        let mut touched: Vec<String> = Vec::new();
        for result in results {
            let Some(action) = by_id.get(&result.id) else { continue };
            // What a fill left as it was, since it held its value, was not changed; and each of its entries is for a control of
            // its own, which it names itself when the map had none for it.
            if action.entry.is_some() {
                self.holding = None;
                if result.skipped {
                    continue;
                }
                if action.target.is_none() && !action.label.is_empty() {
                    let key = here(action.label.to_ascii_lowercase());
                    self.controls.entry(key.clone()).or_default().label = crate::act::fill::control_of(action);
                    self.holding = Some(key);
                }
            }
            // A click at a point of the screen (a control the map has no node for) takes hold of
            // something this does not name: the typing after it is not put to the one before.
            if action.target.is_none() && action.point().is_some() {
                self.holding = None;
                continue;
            }
            if let Some(target) = &action.target {
                // An option clicked straight in its list makes good a pick that `choose` could not make:
                // the item is chosen, whichever way.
                if result.ok && OPTION_ROLES.contains(&target.role.as_str()) && !target.name.trim().is_empty() {
                    self.unmade.retain(|_, unmade| !crate::action::labels_overlap(&unmade.option, &target.name));
                }
                let key = here(target.identity());
                self.holding = Some(key.clone());
                let entry = self.controls.entry(key.clone()).or_default();
                if entry.label.is_empty() {
                    entry.label = target.describe();
                }
                if result.ok
                    && let Some((was, now)) = ticked(&result.detail)
                {
                    entry.flips += 1;
                    push_log(&mut entry.log, format!("{was} → {now}"));
                    touched.push(key);
                }
                // What an entry types or chooses goes to its target. Typing with a target of its own is counted by the click
                // that took hold of the control.
                if action.entry.is_none() {
                    continue;
                }
            }
            // A pick: made when it took, unmade when it failed and nothing since made it good. The control is
            // the one the browser says it acted on, else the one the action before took hold of. What was
            // not run for an earlier failure is not a failure of its own, and nor is a batch that was held.
            if let Kind::Choose { option, .. } = &action.kind {
                let guessed = result.control.trim().is_empty();
                let control = if guessed { self.holding.clone().unwrap_or_default() } else { result.control.trim().to_string() };
                let key = if control.is_empty() { option.to_ascii_lowercase() } else { control.to_ascii_lowercase() };
                if result.ok {
                    self.unmade.remove(&key);
                    // A failure filed under a guessed control is made good by the same option taken in whatever list the
                    // browser names: a run of 2026-10-29 sent a city with no list focused, filed under the button it had
                    // pressed before, chose the city in its list two steps later, and was told at its end it had not.
                    self.unmade.retain(|_, unmade| !(unmade.guessed && crate::action::labels_overlap(&unmade.option, option)));
                } else if !result.held && !result.skipped && result.needs != "pick" {
                    let label = if guessed { self.controls.get(&control).map(|touched| touched.label.clone()).unwrap_or_default() } else { control };
                    self.unmade.insert(key, Unmade { control: label, option: option.clone(), why: crate::model::clip_text(result.error.trim(), WHY_CHARS), guessed });
                }
                continue;
            }
            if let Kind::Type { text, secret: false, vault: None } = &action.kind
                && result.ok
                && !result.unreached
                && let Some(key) = self.holding.clone()
                && let Some(entry) = self.controls.get_mut(&key)
            {
                let count = entry.typed.entry(text.clone()).or_insert(0);
                *count += 1;
                push_log(&mut entry.log, format!("typed {:?}", crate::model::clip_text(text.trim(), TEXT_CHARS)));
                touched.push(key);
            }
        }
        let mut trips = Vec::new();
        touched.dedup();
        for key in touched {
            let Some(entry) = self.controls.get_mut(&key) else { continue };
            let times = entry.worst();
            if stop > 0 && times >= stop && entry.warned {
                trips.push(Trip::Stop { label: entry.label.clone(), times, history: entry.history() });
            } else if warn > 0 && times >= warn && !entry.warned {
                entry.warned = true;
                trips.push(Trip::Warn { label: entry.label.clone(), times, history: entry.history() });
            }
        }
        trips
    }

    /// The picks the run could not make, one line each, for the person: what was to be chosen, where, and
    /// what stood in the way. Empty when every pick that failed was made good by a later one.
    pub fn unresolved(&self) -> Vec<String> {
        self.unmade
            .values()
            .map(|unmade| {
                let place = if unmade.control.trim().is_empty() { "a list".to_string() } else { unmade.control.trim().to_string() };
                format!("{place}: {:?} was not chosen ({})", unmade.option, unmade.why)
            })
            .collect()
    }

    /// What was done to the control: for the trace and the tests.
    pub fn of(&self, identity: &str) -> Option<&Touched> {
        self.controls.get(identity)
    }
}

/// A tick that changed, from what a result says of the control (`checked: false → true`).
fn ticked(detail: &str) -> Option<(String, String)> {
    let part = detail.split(", ").find_map(|part| part.strip_prefix("checked: "))?;
    let (was, now) = part.split_once(" → ")?;
    let (was, now) = (was.trim(), now.trim());
    (!was.is_empty() && was != now).then(|| (was.to_string(), now.to_string()))
}

fn push_log(log: &mut Vec<String>, line: String) {
    log.push(line);
    if log.len() > MAX_LOG {
        log.remove(0);
    }
}

impl Session {
    /// Takes in what the actions just done did to the controls, and what the model must be told
    /// of a control that goes round in circles.
    pub(crate) fn note_progress(&mut self, results: &[ActionResult], warn: u32, stop: u32) -> Vec<Trip> {
        self.progress.note(results, &self.by_id, warn, stop)
    }
}

/// What the model is told of a control it keeps changing.
pub fn warning(label: &str, times: u32, history: &str) -> String {
    format!(
        "You have now changed {label} {times} times ({history}). Something is not settling: your reading of this control, or of which one is which, may be wrong. Do not touch it again until you have read what it holds now (the screen, when one comes with this look); set it once, to what the task needs, and leave it. What you set on one entry of a repeated part of the page (one job, one address) is not set on the next."
    )
}

/// What the model is told when the page keeps coming back to how it looked two looks ago.
pub fn going_back(times: u32) -> String {
    format!(
        "The page has now gone back to how it looked two looks before, {times} times: what you did in one step was undone by the next (a list opened and then closed, a box ticked and then cleared). Do not do it again. Read the picture and the map, the seen lines too: when a list is open, click the row you mean; when nothing you can see does what you want, ask the person."
    )
}

/// How many of the last screens are kept for telling that the page has come back to one.
pub const RECENT_SCREENS: usize = 6;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::Target;

    fn click(id: &str, name: &str, section: &str) -> Action {
        let mut action = Action::new(id, Kind::Click { x: 1.0, y: 1.0, modifiers: String::new() });
        action.target = Some(Target { id: 5, role: "checkbox".into(), name: name.into(), section: section.into(), nth: 0, frame: 0 });
        action
    }

    fn typing(id: &str, text: &str) -> Action {
        Action::new(id, Kind::Type { text: text.into(), secret: false, vault: None })
    }

    fn done(id: &str, detail: &str) -> ActionResult {
        ActionResult { id: id.into(), ok: true, detail: detail.into(), ..Default::default() }
    }

    fn plan(actions: Vec<Action>) -> HashMap<String, Action> {
        actions.into_iter().map(|a| (a.id.clone(), a)).collect()
    }

    #[test]
    fn a_tick_flipped_again_and_again_is_told_once_and_then_ends_the_run() {
        let mut progress = Progress::default();
        let flips: Vec<Action> = (1..=6).map(|n| click(&format!("a{n}"), "I currently work here", "Work Experience 2")).collect();
        let by_id = plan(flips);
        let result = |n: u32| done(&format!("a{n}"), if n % 2 == 1 { "checked: false → true, focused: false → true" } else { "checked: true → false" });
        // Two flips are ordinary, the third is told, with what was done.
        assert!(progress.note(&[result(1), result(2)], &by_id, 3, 5).is_empty());
        let trips = progress.note(&[result(3)], &by_id, 3, 5);
        assert_eq!(
            trips,
            vec![Trip::Warn { label: "checkbox \"I currently work here\" in \"Work Experience 2\"".into(), times: 3, history: "false → true; true → false; false → true".into() }]
        );
        // Not told twice; the fifth ends the run.
        assert!(progress.note(&[result(4)], &by_id, 3, 5).is_empty());
        let trips = progress.note(&[result(5)], &by_id, 3, 5);
        assert!(matches!(trips.as_slice(), [Trip::Stop { times: 5, .. }]), "{trips:?}");
        // Turned off, it says nothing.
        assert!(Progress::default().note(&(1..=6).map(result).collect::<Vec<_>>(), &by_id, 0, 0).is_empty());
    }

    /// One form after the other, each on a page of its own: the same name is typed into the same field of each. On one page it is a
    /// circle, also when the run was on another page in between.
    #[test]
    fn the_same_field_of_another_page_is_another_field() {
        let by_id = plan(vec![click("c", "Full name", ""), typing("t", "Ada Lamp")]);
        let typed = [done("c", ""), done("t", "a control took the text")];
        let mut progress = Progress::default();
        for page in 1..=9 {
            progress.on(format!("{page} https://garden.example/offer?of={page}"));
            assert!(progress.note(&typed, &by_id, 3, 5).is_empty(), "page {page}");
        }
        let mut told = Vec::new();
        for page in [1, 2, 1, 2, 1, 2, 1] {
            progress.on(format!("{page} https://garden.example/offer?of={page}"));
            told.extend(progress.note(&typed, &by_id, 3, 5));
        }
        assert!(matches!(told.as_slice(), [Trip::Warn { times: 3, .. }, Trip::Warn { times: 3, .. }, Trip::Stop { times: 5, .. }]), "{told:?}");
    }

    #[test]
    fn typing_after_a_click_at_a_point_is_not_put_to_the_control_clicked_before() {
        let mut progress = Progress::default();
        let mut point = Action::new("p", Kind::Click { x: 5.0, y: 5.0, modifiers: String::new() });
        point.target = None;
        let mut actions = vec![click("c", "Year", "From"), point, typing("t", "2022")];
        actions.push(typing("u", "2022"));
        let by_id = plan(actions);
        let mut trips = Vec::new();
        for _ in 0..3 {
            trips.extend(progress.note(&[done("c", ""), done("p", ""), done("t", "a control took the text")], &by_id, 3, 5));
        }
        assert!(trips.is_empty(), "{trips:?}");
        assert!(progress.of(&format!(" {}", click("c", "Year", "From").target.unwrap().identity())).is_some_and(|touched| touched.typed.is_empty()));
    }

    #[test]
    fn the_same_text_typed_into_the_same_control_again_counts_too_and_another_control_starts_afresh() {
        let mut progress = Progress::default();
        let mut actions = Vec::new();
        for n in 1..=3 {
            actions.push(click(&format!("c{n}"), "Year", "From"));
            actions.push(typing(&format!("t{n}"), "2022"));
        }
        actions.push(click("other", "Month", "From"));
        actions.push(typing("other-t", "2022"));
        let by_id = plan(actions);
        let mut trips = Vec::new();
        for n in 1..=3 {
            trips = progress.note(&[done(&format!("c{n}"), ""), done(&format!("t{n}"), "a control took the text")], &by_id, 3, 5);
        }
        assert!(matches!(trips.as_slice(), [Trip::Warn { times: 3, history, .. }] if history == "typed \"2022\"; typed \"2022\"; typed \"2022\""), "{trips:?}");
        // The same text typed once into another control is nothing.
        assert!(progress.note(&[done("other", ""), done("other-t", "a control took the text")], &by_id, 3, 5).is_empty());
        // Typing that reached no control, and a secret, are not counted.
        let mut secret = typing("s", "hunter2");
        secret.kind = Kind::Type { text: "hunter2".into(), secret: true, vault: None };
        let by_id = plan(vec![click("c", "Year", "From"), secret]);
        let mut progress = Progress::default();
        let unreached = ActionResult { id: "s".into(), ok: false, unreached: true, ..Default::default() };
        assert!(progress.note(&[done("c", ""), unreached, done("s", "")], &by_id, 1, 2).is_empty());
    }

    fn choosing(id: &str, option: &str) -> Action {
        Action::new(id, Kind::Choose { option: option.into(), hint: String::new() })
    }

    fn picked(id: &str, ok: bool, control: &str, error: &str) -> ActionResult {
        ActionResult { id: id.into(), ok, control: control.into(), error: error.into(), ..Default::default() }
    }

    #[test]
    fn a_pick_that_never_took_is_told_and_one_made_good_on_the_same_control_is_not() {
        let mut progress = Progress::default();
        let by_id = plan(vec![choosing("c1", "Bachelor's Degree"), choosing("c2", "BS"), choosing("c3", "Computer Science"), choosing("c4", "Yes")]);
        let no_option = |what: &str| format!("no option of the list is {what}; the list has \"Accounting\", \"Actuarial Science\"");
        progress.note(&[picked("c1", false, "Degree", &no_option("\"Bachelor's Degree\"")), picked("c3", false, "Field of Study", &no_option("\"Computer Science\""))], &by_id, 3, 5);
        assert_eq!(progress.unresolved().len(), 2);
        // The right wording took on the first control; what was not run for a failure is no failure of its own.
        let not_run = ActionResult { skipped: true, ..picked("c4", false, "Work authorization", "not run: no option of the list is \"Computer Science\"") };
        progress.note(&[picked("c2", true, "Degree", ""), not_run], &by_id, 3, 5);
        let told = progress.unresolved();
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(told[0].starts_with("Field of Study: \"Computer Science\" was not chosen (no option of the list is"), "{}", told[0]);
        // A held batch is not a failure either.
        let held = ActionResult { id: "c4".into(), ok: false, held: true, error: "not run: the page changed".into(), ..Default::default() };
        progress.note(&[held], &by_id, 3, 5);
        assert_eq!(progress.unresolved().len(), 1);
        // A pick the browser could not name the control of is told by what was to be chosen, and made good by it.
        progress.note(&[picked("c4", false, "", "the list did not open")], &by_id, 3, 5);
        assert!(progress.unresolved().iter().any(|line| line.starts_with("a list: \"Yes\" was not chosen")));
        progress.note(&[picked("c4", true, "", "")], &by_id, 3, 5);
        assert_eq!(progress.unresolved().len(), 1);
    }

    #[test]
    fn a_pick_sent_with_no_list_focused_is_made_good_by_the_same_option_taken_in_its_list() {
        // The recorded run: the city sent with no list focused, filed under the button pressed before; then chosen in its list.
        let mut progress = Progress::default();
        let mut button = click("b", "Save and Continue", "");
        button.target.as_mut().unwrap().role = "button".into();
        let by_id = plan(vec![button, choosing("c1", "Fresno"), choosing("c2", "Fresno")]);
        progress.note(&[done("b", ""), picked("c1", false, "", "no dropdown has the focus: click the dropdown first")], &by_id, 3, 5);
        assert!(progress.unresolved().iter().any(|line| line.starts_with("button \"Save and Continue\": \"Fresno\" was not chosen")), "{:?}", progress.unresolved());
        progress.note(&[picked("c2", true, "Nearest Metropolitan Area/City", "")], &by_id, 3, 5);
        assert!(progress.unresolved().is_empty(), "{:?}", progress.unresolved());
    }

    #[test]
    fn an_option_clicked_straight_makes_good_a_pick_choose_could_not_make() {
        let mut progress = Progress::default();
        let mut option = click("o1", "BS", "");
        option.target.as_mut().unwrap().role = "option".into();
        let mut other = click("o2", "MBA", "");
        other.target.as_mut().unwrap().role = "option".into();
        let by_id = plan(vec![choosing("c1", "BS"), choosing("c2", "Yes"), option, other]);
        progress.note(&[picked("c1", false, "Degree", "no option of the list is \"BS\""), picked("c2", false, "Citizen", "the list did not open")], &by_id, 3, 5);
        assert_eq!(progress.unresolved().len(), 2);
        // Another option of the list is another pick; the one named is the pick.
        progress.note(&[done("o2", "")], &by_id, 3, 5);
        assert_eq!(progress.unresolved().len(), 2);
        progress.note(&[done("o1", "")], &by_id, 3, 5);
        let told = progress.unresolved();
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(told[0].contains("\"Yes\""), "{}", told[0]);
    }

    #[test]
    fn a_pick_that_took_the_list_down_a_level_is_not_a_pick_that_failed_and_a_row_clicked_makes_good_the_one_that_did() {
        let mut progress = Progress::default();
        let choose = |id: &str, option: &str| Action::new(id, Kind::Choose { option: option.into(), hint: String::new() });
        let went_down = ActionResult { id: "c1".into(), ok: false, error: "clicked \"External Career Site Sources\"; the list went down a level".into(), needs: "pick".into(), control: "How Did You Hear About Us?".into(), ..Default::default() };
        let by_id = plan(vec![choose("c1", "External Career Site Sources > Alumni Network")]);
        progress.note(&[went_down], &by_id, 3, 5);
        assert!(progress.unresolved().is_empty(), "the list is open at another level, and the model was told: {:?}", progress.unresolved());
        // A pick that failed for another reason is told, until a row of those words is clicked, on the page or only on the screen.
        let failed = ActionResult { id: "c2".into(), ok: false, error: "no row of the list is \"Alumni Network\"".into(), control: "How Did You Hear About Us?".into(), ..Default::default() };
        let by_id = plan(vec![choose("c2", "Alumni Network")]);
        progress.note(&[failed], &by_id, 3, 5);
        assert_eq!(progress.unresolved().len(), 1);
        let mut row = Action::new("k1", Kind::Click { x: 1.0, y: 1.0, modifiers: String::new() });
        row.target = Some(Target { id: 9, role: "seen".into(), name: "Alumni Network".into(), section: String::new(), nth: 0, frame: 0 });
        progress.note(&[done("k1", "clicked the words \"Alumni Network\" where the screen shows them")], &plan(vec![row]), 3, 5);
        assert!(progress.unresolved().is_empty(), "{:?}", progress.unresolved());
    }
}
