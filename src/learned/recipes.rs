//! What runs learned of how to work a kind of control on a site, kept between runs.
//!
//! A list a page draws is worked in one of several ways, and which one no page says: some are
//! picked by the mouse alone, some are typed in and then picked, and some run their search only
//! when Enter is pressed (a key that, in a field of a form that does not search, sends the form
//! round it, so the browser does not press it on a guess). The first time such a control is met
//! the model is told what was tried and why Enter was not pressed, and presses it itself; when
//! that works, and the control then shows what was chosen, the run keeps one line: this kind of
//! control, on this site, is worked that way. The next run is told it with the pick, and the
//! browser presses Enter where it learned it works.
//!
//! The kind of control is its structure and nothing else (`PageNode::sig`: its role, the type of
//! its input, which popup attributes it carries), never a label or a caption, and the site is the
//! last two labels of its host, so what was learned on one tenant of a vendor's service serves the
//! next. A recipe is data in a file the person can read and delete, not code; it is a hint tried
//! first and never a rule: a pick it fails is counted against it, and one that fails more than
//! it works is dropped.

use serde::{Deserialize, Serialize};

use crate::action::{Action, Kind};
use crate::observe::ActionResult;
use crate::page::PageMap;
use crate::session::Session;

/// The most recipes kept.
const MAX_RECIPES: usize = 200;

/// One thing learned.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recipe {
    /// The site it was learned on: the last two labels of its host.
    pub site: String,
    /// The kind of control, by structure.
    pub sig: String,
    /// What worked: `enter`.
    pub rung: String,
    /// How many times it worked, and how many times it failed after.
    #[serde(default)]
    pub ok: u32,
    #[serde(default)]
    pub fail: u32,
    /// The day it last worked or failed, as `2026-10-27`.
    #[serde(default)]
    pub at: String,
}

/// The recipes of every site.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recipes {
    #[serde(default)]
    pub recipes: Vec<Recipe>,
}

impl Recipes {
    /// What worked on this kind of control on this site, when it has worked more than it failed.
    pub fn rung_for(&self, site: &str, sig: &str) -> Option<&str> {
        if site.is_empty() || sig.is_empty() {
            return None;
        }
        self.recipes.iter().find(|recipe| recipe.site == site && recipe.sig == sig && recipe.ok > recipe.fail).map(|recipe| recipe.rung.as_str())
    }

    /// Takes in what a run learned: the same thing on the same kind of control adds its counts, a new
    /// one is added; what has failed more than it worked is dropped, and the oldest go past the most kept.
    pub fn merge(&mut self, learned: &[Recipe]) {
        for new in learned {
            match self.recipes.iter_mut().find(|had| had.site == new.site && had.sig == new.sig && had.rung == new.rung) {
                Some(had) => {
                    had.ok += new.ok;
                    had.fail += new.fail;
                    if new.at > had.at {
                        had.at = new.at.clone();
                    }
                }
                None => self.recipes.push(new.clone()),
            }
        }
        self.recipes.retain(|recipe| recipe.ok > recipe.fail);
        self.recipes.sort_by(|a, b| b.at.cmp(&a.at));
        self.recipes.truncate(MAX_RECIPES);
    }
}

/// The recipes as the file holds them; an unreadable or missing file is none.
pub fn load(path: &std::path::Path) -> Recipes {
    std::fs::read_to_string(path).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default()
}

/// Writes the recipes, whole, through a temporary file beside it.
pub fn save(path: &std::path::Path, recipes: &Recipes) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("make {}: {e}", parent.display()))?;
    }
    let text = serde_json::to_string_pretty(recipes).map_err(|e| format!("encode the recipes: {e}"))?;
    let temporary = crate::kept::temporary(path);
    std::fs::write(&temporary, text).map_err(|e| format!("write {}: {e}", temporary.display()))?;
    std::fs::rename(&temporary, path).map_err(|e| format!("replace {}: {e}", path.display()))
}

/// The site of an address: the last two labels of its host (`vendor.example` for
/// `https://tenant.region5.vendor.example/en-US/careers`). Empty when it has none.
pub fn site_of(url: &str) -> String {
    let rest = url.trim().split("://").nth(1).unwrap_or("");
    let host = rest.split(['/', '?', '#']).next().unwrap_or("").split('@').next_back().unwrap_or("");
    let host = host.split(':').next().unwrap_or("").trim().to_lowercase();
    let labels: Vec<&str> = host.split('.').filter(|label| !label.is_empty()).collect();
    let n = labels.len();
    if n < 2 {
        return String::new();
    }
    // A country's registry that sells names at a second level of its own (`example.co.uk`) is one
    // label longer: its second level is shared by every site under it.
    let second_level = ["co", "com", "org", "net", "ac", "gov", "edu", "ne", "or", "go", "ltd", "plc"];
    let longer = n >= 3 && labels[n - 1].len() == 2 && second_level.contains(&labels[n - 2]);
    labels[n - if longer { 3 } else { 2 }..].join(".")
}

/// Gives each choose of a plan what the run knows of the control before it: the control the nearest
/// action before it took hold of, found on the map by its number. The kind of that control is kept on
/// the action, for what the run learns of it, and what worked on it before is its `hint`.
pub fn hint_choices(actions: &mut [Action], page: &PageMap, site: &str, recipes: &Recipes) {
    let mut holding = String::new();
    for action in actions.iter_mut() {
        if let Some(target) = &action.target {
            holding = page.nodes.iter().find(|node| node.id == target.id).map(|node| node.sig.clone()).unwrap_or_default();
            continue;
        }
        if action.entry.is_none()
            && let Kind::Choose { hint, .. } = &mut action.kind
        {
            action.recipe_sig = holding.clone();
            if let Some(rung) = recipes.rung_for(site, &holding) {
                *hint = rung.to_string();
            }
        }
    }
}

/// How a pick that took shows: what the control says it shows now (the browser read it back).
fn showed(detail: &str) -> bool {
    ["the field now holds it", "the control now shows it", "a chip of it stands beside the control"].iter().any(|sign| detail.contains(sign))
}

impl Session {
    /// Takes in what the choose actions just done say of the kind of control they worked on: a pick
    /// that Enter made, and that the control then showed, is learned; a hint that failed is counted
    /// against; and when the browser did not press Enter on a control that may need it, and the model
    /// pressed it itself and then picked, that is learned too.
    pub(crate) fn note_recipes(&mut self, results: &[ActionResult], site: &str, today: &str) {
        for result in results {
            let Some(action) = self.by_id.get(&result.id) else { continue };
            match &action.kind {
                Kind::Key { keys } if result.ok => {
                    if !self.wants_enter.is_empty() && keys.split_whitespace().any(|key| key.eq_ignore_ascii_case("Enter")) {
                        self.enter_pressed = true;
                    }
                }
                Kind::Choose { hint, .. } => {
                    let sig = action.recipe_sig.clone();
                    if sig.is_empty() || site.is_empty() {
                        continue;
                    }
                    let learn = |ok: u32, fail: u32| Recipe { site: site.to_string(), sig: sig.clone(), rung: "enter".to_string(), ok, fail, at: today.to_string() };
                    if !result.ok {
                        if result.needs == "enter" {
                            self.wants_enter.insert(sig);
                        } else if hint == "enter" {
                            self.recipes_learned.push(learn(0, 1));
                        }
                    } else if result.rung == "enter" && showed(&result.detail) {
                        self.recipes_learned.push(learn(1, 0));
                    } else if self.enter_pressed && self.wants_enter.remove(&sig) && showed(&result.detail) {
                        self.recipes_learned.push(learn(1, 0));
                        self.enter_pressed = false;
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::action::Target;
    use crate::page::PageNode;

    fn recipe(site: &str, sig: &str, ok: u32, fail: u32, at: &str) -> Recipe {
        Recipe { site: site.into(), sig: sig.into(), rung: "enter".into(), ok, fail, at: at.into() }
    }

    #[test]
    fn what_worked_more_than_it_failed_is_given_back_and_what_failed_more_is_dropped() {
        let mut recipes = Recipes::default();
        recipes.merge(&[recipe("a.com", "s1", 1, 0, "2026-10-26"), recipe("b.com", "s1", 1, 0, "2026-10-25")]);
        assert_eq!(recipes.rung_for("a.com", "s1"), Some("enter"));
        // Another site's, another kind's, and an empty one's are not.
        assert_eq!((recipes.rung_for("c.com", "s1"), recipes.rung_for("a.com", "s2"), recipes.rung_for("", "s1"), recipes.rung_for("a.com", "")), (None, None, None, None));
        // Counts add up, the newest day stays, and two failures against one success end it.
        recipes.merge(&[recipe("a.com", "s1", 1, 0, "2026-10-27")]);
        assert_eq!((recipes.recipes[0].ok, recipes.recipes[0].at.as_str()), (2, "2026-10-27"));
        recipes.merge(&[recipe("b.com", "s1", 0, 2, "2026-10-27")]);
        assert_eq!(recipes.rung_for("b.com", "s1"), None);
        assert_eq!(recipes.recipes.len(), 1);
        assert_eq!(site_of("https://tenant.region5.vendor.example/en-US/x?y#z"), "vendor.example");
        assert_eq!(site_of("about:blank"), "");
        // A registry with a second level of its own: the site is one label longer, not every site under it.
        assert_eq!((site_of("https://www.shop.co.uk/a").as_str(), site_of("https://jobs.firm.com.au/").as_str(), site_of("https://a.b.example.co/").as_str()), ("shop.co.uk", "firm.com.au", "example.co"));
    }

    #[test]
    fn a_pick_enter_made_and_the_control_showed_is_learned_and_a_hint_that_failed_is_counted_against() {
        use crate::profile::Profile;
        use crate::run::{Agent, Config};
        use crate::task::Task;
        use crate::testing::Replying;
        let (model, _) = Replying::new(r#"{"status":"working","message":"","actions":[]}"#);
        let agent = Agent::new(Config::default(), model);
        let id = agent.start(Task::new("x"), Profile::default());
        let session = agent.session(&id).unwrap();
        let mut s = session.lock().unwrap();
        let with_sig = |id: &str, hint: &str, sig: &str| {
            let mut action = Action::new(id, Kind::Choose { option: "Computer Science".into(), hint: hint.into() });
            action.recipe_sig = sig.into();
            (id.to_string(), action)
        };
        s.by_id = [with_sig("p1", "", "s1"), with_sig("p2", "enter", "s1"), with_sig("p3", "", "s9"), with_sig("p4", "", "s9"), ("k1".to_string(), Action::new("k1", Kind::Key { keys: "Enter".into() }))].into_iter().collect();
        let result = |id: &str, ok: bool, rung: &str, needs: &str, detail: &str| ActionResult { id: id.into(), ok, rung: rung.into(), needs: needs.into(), detail: detail.into(), ..Default::default() };
        // Enter made the pick and the control then showed it: learned. One it did not show is not.
        s.note_recipes(&[result("p1", true, "enter", "", "typed CS, pressed Enter; clicked \"CS\" in the list the page draws; the field now holds it")], "a.com", "2026-10-27");
        assert_eq!(s.recipes_learned, vec![recipe("a.com", "s1", 1, 0, "2026-10-27")]);
        s.recipes_learned.clear();
        s.note_recipes(&[result("p1", true, "enter", "", "typed CS, pressed Enter; clicked \"CS\" in the list the page draws; the control does not show it yet")], "a.com", "2026-10-27");
        assert!(s.recipes_learned.is_empty());
        // A hint that failed counts against it.
        s.note_recipes(&[result("p2", false, "", "", "")], "a.com", "2026-10-27");
        assert_eq!(s.recipes_learned, vec![recipe("a.com", "s1", 0, 1, "2026-10-27")]);
        s.recipes_learned.clear();
        // The browser did not press Enter on a control that may need it; the model pressed it, and the pick after it showed.
        s.note_recipes(&[result("p3", false, "", "enter", "")], "a.com", "2026-10-27");
        assert!(s.wants_enter.contains("s9") && s.recipes_learned.is_empty());
        s.note_recipes(&[result("k1", true, "", "", ""), result("p4", true, "list", "", "clicked \"CS\" in the list the page draws; a chip of it stands beside the control")], "a.com", "2026-10-27");
        assert_eq!(s.recipes_learned, vec![recipe("a.com", "s9", 1, 0, "2026-10-27")]);
        assert!(s.wants_enter.is_empty());
        // On a page with no site there is nothing to keep it under.
        s.recipes_learned.clear();
        s.note_recipes(&[result("p1", true, "enter", "", "x; the field now holds it")], "", "2026-10-27");
        assert!(s.recipes_learned.is_empty());
    }

    fn pick(id: &str, option: &str) -> Action {
        Action::new(id, Kind::Choose { option: option.into(), hint: String::new() })
    }

    #[test]
    fn a_choose_is_given_the_kind_of_the_control_before_it_and_what_worked_on_it() {
        let node = |id: u32, sig: &str| PageNode { id, role: "textbox".into(), name: "Field".into(), sig: sig.into(), ..Default::default() };
        let page = PageMap { nodes: vec![node(1, "s1"), node(2, "s2")] };
        let mut click = Action::new("a1", Kind::Click { x: 0.0, y: 0.0, modifiers: String::new() });
        click.target = Some(Target { id: 1, role: "textbox".into(), name: "Field".into(), ..Default::default() });
        let mut second = click.clone();
        second.id = "a3".into();
        second.target = Some(Target { id: 2, ..click.target.clone().unwrap() });
        let mut actions = vec![pick("a0", "nothing before it"), click, pick("a2", "Computer Science"), second, pick("a4", "Mobile")];
        let mut recipes = Recipes::default();
        recipes.merge(&[recipe("a.com", "s1", 1, 0, "2026-10-26")]);
        hint_choices(&mut actions, &page, "a.com", &recipes);
        let seen: Vec<(&str, &str, &str)> = actions
            .iter()
            .filter_map(|a| if let Kind::Choose { hint, .. } = &a.kind { Some((a.id.as_str(), a.recipe_sig.as_str(), hint.as_str())) } else { None })
            .collect();
        assert_eq!(seen, vec![("a0", "", ""), ("a2", "s1", "enter"), ("a4", "s2", "")]);
    }
}
