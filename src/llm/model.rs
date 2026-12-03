//! Talking to the driving model: the reply it must give, the JSON schema that shapes it, reading
//! it, and turning the actions it wrote into ones the browser can run.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::action::{Action, Commit, Kind, Point, Target};
use crate::anchor;
use crate::check::Check;
use crate::observe::Viewport;
use crate::page::{PageMap, PageNode};
use crate::run::{Status, StopInfo};

/// The name the reply schema is sent under.
pub const REPLY_SCHEMA_NAME: &str = "step";
/// The most characters the model's memo may hold.
pub const MAX_MEMO_CHARS: usize = 2000;

// Limits on what one step may ask for.
const MAX_TYPE_CHARS: usize = 2000;
const MAX_KEY_TOKENS: usize = 12;
/// The most points a drag's path may have: a long stroke is many close points.
const MAX_PATH_POINTS: usize = 400;
const MIN_WAIT_MS: u64 = 100;
const MAX_WAIT_MS: u64 = 30_000;
/// The longest address the model may go to.
const MAX_URL_CHARS: usize = 2000;
/// The longest a search's query is: a search engine takes no more than a few words to heart.
const MAX_SEARCH_CHARS: usize = 200;
/// The most pages one read_pages opens out of sight.
pub const MAX_READ_PAGES: usize = 5;
const MAX_SCROLL_PAGES: f64 = 3.0;
const MAX_CHECK_CHARS: usize = 300;
const MAX_LABEL_CHARS: usize = 80;
const DEFAULT_WAIT_MS: u64 = 1000;

/// What the model answers at each step.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Reply {
    /// What the model sees on the screen, in a sentence or two: it reads before it decides.
    #[serde(default)]
    pub observation: String,
    /// The model's notes to itself for the rest of the run. `None` leaves the notes as they were.
    #[serde(default)]
    pub memo: Option<String>,
    pub status: Status,
    /// One line for the person: what the model is doing, or why it stopped.
    #[serde(default)]
    pub message: String,
    /// With "done": what on the screen shows the task done, in the model's words, for the
    /// checker to look for. `None` when the model gave none.
    #[serde(default)]
    pub proof: Option<String>,
    /// With "done" (or with a stop, for what was found so far): the answer to what the task
    /// asks, in words read from the page: the figure, the name, the count, the conclusion. For
    /// a task that asks for a state rather than a fact, what was done and what the page shows.
    #[serde(default)]
    pub answer: Option<String>,
    /// With a status that ends the run: the lines of the map (or the words on the screen) the
    /// answer, or the new state, was read from, quoted as they stand. The harness looks them up
    /// in the map: a figure the page does not hold is a figure the model made up.
    #[serde(default)]
    pub source: Option<Vec<RawSource>>,
    /// With a status that ends the run: what a run on this site should know next time, one to
    /// three lines: the address of the page that answered, a control that mattered, a trap.
    #[serde(default)]
    pub learned: Option<Vec<String>>,
    /// Why the run ends for the person, when it does.
    #[serde(default)]
    pub stop: Option<StopInfo>,
    /// A question for the person; `None` when there is none this step. A question for a detail of
    /// theirs that a form needs says what it is (`Asking::about`), and the run waits for the answer
    /// before it leaves the page; any other the run goes on without.
    #[serde(default)]
    pub question: Option<Asking>,
    /// The facts and choices the model took for the person on this step without being told, one
    /// line each; `None` when it took none.
    #[serde(default)]
    pub assumed: Option<Vec<String>>,
    /// For a task with milestones: what became of the one in progress on this step; `None` when nothing did.
    #[serde(default)]
    pub milestone: Option<MilestoneReport>,
    /// The screens of a survey the model will not need to come back to; `None` when the look is
    /// not a survey.
    #[serde(default)]
    pub settled: Option<Vec<u32>>,
    /// Every question of the form as the model reads it on a survey, with where it is and whether
    /// it is answered; `None` when the look is not a survey.
    #[serde(default)]
    pub fields: Option<Vec<RawField>>,
    /// The actions as written; `check_actions` turns them into ones the browser can run.
    #[serde(default)]
    pub actions: Vec<RawAction>,
}

/// A question for the person, as the model writes it (`Reply::question`). For a detail of theirs that a
/// form needs and that must not be made up (a number to reach them by, an identity or licence number):
/// what their details call it, which is the name the answer is kept under for later runs; the answers
/// the page offers, when it offers a list; and whether it is kept private, so that the model never reads
/// it. A question written as a sentence alone is read too: it is a choice the run goes on without.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Asking {
    pub text: String,
    pub about: Option<String>,
    pub options: Option<Vec<String>>,
    pub private: Option<bool>,
}

impl<'de> Deserialize<'de> for Asking {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Written {
            Sentence(String),
            Whole {
                #[serde(default)]
                text: String,
                #[serde(default)]
                about: Option<String>,
                #[serde(default)]
                options: Option<Vec<String>>,
                #[serde(default)]
                private: Option<bool>,
            },
        }
        Ok(match Written::deserialize(deserializer)? {
            Written::Sentence(text) => Asking { text, ..Default::default() },
            Written::Whole { text, about, options, private } => Asking { text, about, options, private },
        })
    }
}

/// What became of the milestone in progress, as the model writes it (`Reply::milestone`): "done" or "failed", and one
/// sentence of what it found or did. A status the model wrote otherwise is read as nothing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MilestoneReport {
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub result: String,
}

impl MilestoneReport {
    /// Whether the milestone was reached: `Some(true)` for done, `Some(false)` for failed.
    pub fn reached(&self) -> Option<bool> {
        match self.status.trim() {
            "done" => Some(true),
            "failed" => Some(false),
            _ => None,
        }
    }
}

/// One line the answer was read from: the line's number on the map, when it has one, and its
/// words as the model quotes them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RawSource {
    #[serde(default)]
    pub node: Option<u32>,
    #[serde(default)]
    pub text: String,
}

/// One question of the form as the model reads it: its label, where it is on the survey, and its
/// state (`filled`, `empty`, `optional`, `needs_person`).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RawField {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub screen: Option<u32>,
    #[serde(default)]
    pub y: Option<f64>,
    #[serde(default)]
    pub state: String,
}

/// One action as the model wrote it: every field optional, checked before it becomes an
/// [`Action`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RawAction {
    #[serde(default)]
    pub kind: String,
    /// The survey screen the point is measured on, from 1.
    #[serde(default)]
    pub screen: Option<u32>,
    #[serde(default)]
    pub x: Option<f64>,
    #[serde(default)]
    pub y: Option<f64>,
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub secret: Option<bool>,
    /// The key of the vault entry to type instead of `text`.
    #[serde(default)]
    pub vault: Option<String>,
    /// The id of the saved answer to read, for a recall.
    #[serde(default)]
    pub key: Option<String>,
    /// The name of the skill to read, for a skill.
    #[serde(default)]
    pub name: Option<String>,
    /// What a mail_code takes from the e-mail: "code" or "link".
    #[serde(default)]
    pub want: Option<String>,
    #[serde(default)]
    pub keys: Option<String>,
    #[serde(default)]
    pub dx: Option<f64>,
    #[serde(default)]
    pub dy: Option<f64>,
    #[serde(default)]
    pub ms: Option<u64>,
    #[serde(default)]
    pub resource: Option<String>,
    #[serde(default)]
    pub check: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
    /// For a click named by its label alone: the part of the page the control is in, as the map names
    /// the parts (`in "Work Experience 2"`).
    #[serde(default, rename = "in")]
    pub within: Option<String>,
    #[serde(default)]
    pub commit: Option<String>,
    /// Keys held during a click or a drag: "Shift", "Meta+Shift".
    #[serde(default)]
    pub modifiers: Option<String>,
    /// A drag's points, in order.
    #[serde(default)]
    pub path: Option<Vec<RawPoint>>,
    /// Where to go, for a navigate.
    #[serde(default)]
    pub url: Option<String>,
    /// The option to choose in a native dropdown, as its text.
    #[serde(default)]
    pub option: Option<String>,
    /// The node of the page map to act on, by its number, in DOM mode.
    #[serde(default)]
    pub target: Option<u32>,
    /// The pages to read out of sight, for a read_pages.
    #[serde(default)]
    pub urls: Option<Vec<String>>,
    /// What a search asks the web search for.
    #[serde(default)]
    pub query: Option<String>,
    /// Where to scroll to, in page pixels from the top, in DOM mode.
    #[serde(default)]
    pub to: Option<f64>,
    /// The number of a tab of the run, for switch_tab, close_tab and park_tab.
    #[serde(default)]
    pub tab: Option<u32>,
    /// For a new_tab: true leaves the tab loading while the run stays where it is.
    #[serde(default)]
    pub background: Option<bool>,
}

/// A point of a drag's path as the model writes it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct RawPoint {
    #[serde(default)]
    pub x: Option<f64>,
    #[serde(default)]
    pub y: Option<f64>,
}

/// Reads the model's answer. The answer may carry text before the JSON; it is skipped.
pub fn parse_reply(content: &str) -> Result<Reply, String> {
    parse_json(content)
}

/// Reads a JSON object of any shape from a model's answer, past any text before it.
pub fn parse_json<T: serde::de::DeserializeOwned>(content: &str) -> Result<T, String> {
    let content = content.trim();
    if content.is_empty() {
        return Err("the model sent an empty answer".to_string());
    }
    let content = match content.find('{') {
        Some(start) => &content[start..],
        None => return Err("the model's answer holds no JSON object".to_string()),
    };
    // The object, and nothing it is followed by: a model asked for JSON in words, not by a
    // schema, may close a code fence or add a citation after it.
    match serde_json::Deserializer::from_str(content).into_iter::<T>().next() {
        Some(Ok(value)) => Ok(value),
        Some(Err(e)) => Err(format!("the model's answer is not the requested JSON: {e}")),
        None => Err("the model's answer holds no JSON object".to_string()),
    }
}

/// Turns the model's actions into ones the browser can run, and says why it refused the rest.
/// An action that would land outside the screenshot, type nothing, or press no key is refused
/// here, so the browser never receives a nonsense command. `screens` are the scroll positions
/// of the survey the look was, empty for a plain look. `page` is the map the look carried: an
/// action that names a node of it by number (`target`) gets the node's centre as its point,
/// and a check that names one is bound to the node's role and name (`check.rs`).
/// An action whose label may name another control than the node it points at is put to the `resolver` (the decision
/// model, in the engine): the words of the label only find the controls it may mean, and which of them is meant is the
/// resolver's to say. The control it names is the one clicked (the words are what the model read on the page, and a
/// number is easily one off); when it names none, the number stands. No action is refused for its label, and no plan
/// with it.
pub fn check_actions(step: u32, raw: Vec<RawAction>, vp: &Viewport, max_actions: usize, screens: &[f64], page: Option<&PageMap>, resolver: &dyn LabelResolver) -> (Vec<Action>, Vec<String>) {
    let mut valid = Vec::new();
    let mut dropped = Vec::new();
    // The action that went to another tab, or let one go: what the model planned after it was made for the page it left.
    let mut tab_action: Option<usize> = None;
    let mut mail_action: Option<usize> = None;
    for (i, input) in raw.into_iter().enumerate() {
        let n = i + 1;
        if let Some(first) = tab_action {
            dropped.push(format!("action {n} ({}): not sent, since action {first} is a tab action and the rest of the plan was made for the page it leaves; plan it again at the next look", input.kind));
            continue;
        }
        if let Some(first) = mail_action {
            dropped.push(format!("action {n} ({}): not sent, since action {first} takes a code or a link from the mail, which comes with the next look; plan it again then", input.kind));
            continue;
        }
        if valid.len() >= max_actions {
            dropped.push(format!("action {n} ({}): only {max_actions} actions run per step", input.kind));
            continue;
        }
        let mut input = input;
        let mut target = match aim(&input, vp, page) {
            Ok(target) => target,
            Err(why) => {
                dropped.push(format!("action {n} ({}): {why}", input.kind));
                continue;
            }
        };
        let says = match (&target, page) {
            (Some((node, _)), Some(page)) => {
                let candidates = label_candidates(&input, node, page);
                if candidates.is_empty() { None } else { Some((node.id, candidates, page)) }
            }
            _ => None,
        };
        if let Some((old, candidates, page)) = says
            && let Some(numbered) = page.nodes.iter().find(|node| node.id == old)
            && let Some(id) = resolver.which(input.label.as_deref().unwrap_or("").trim(), numbered, &candidates, page)
            && id != old
        {
            // The words win over the number: the control the label names is the one clicked, and a check that named
            // the number names that control now. No look, no refusal and no second planning call are spent on it.
            if let Some(check) = input.check.as_mut() {
                *check = check.replace(&format!("[{old}]"), &format!("[{id}]"));
            }
            input.target = Some(id);
            target = match aim(&input, vp, page.into()) {
                Ok(target) => target,
                Err(why) => {
                    dropped.push(format!("action {n} ({}): {why}", input.kind));
                    continue;
                }
            };
        }
        // A click that names its control by the model's words alone. With nothing before it in the plan,
        // the map the plan was made on is the look it runs on: the one control of that name is it, and
        // none is the model's mistake. With actions before it, what they do may bring the control (the
        // option of a list the click before it opens), and a control of the same name that is there
        // already is another one: it is bound on the look right before it runs (`anchor::bind`).
        let mut deferred = false;
        let target = match (target, page) {
            (None, Some(page)) if names_by_words(&input) => {
                if valid.is_empty() {
                    let commits = input.commit.as_deref().map(str::trim).is_some_and(|commit| !commit.is_empty());
                    match anchor::find_by_label(page, input.label.as_deref().unwrap_or(""), commits, input.within.as_deref().unwrap_or("")) {
                        Ok(at) => {
                            let identity = page.identities().swap_remove(at);
                            Some((anchor::target_of(&page.nodes[at], &identity), anchor::centre_of(&page.nodes[at], vp)))
                        }
                        Err(why) => {
                            dropped.push(format!("action {n} ({}): {why}", input.kind));
                            continue;
                        }
                    }
                } else {
                    deferred = true;
                    None
                }
            }
            (target, _) => target,
        };
        let aimed = target.as_ref().map(|(_, point)| *point).or(deferred.then_some(Point { x: 0.0, y: 0.0 }));
        let kind = match fill(&input, vp, aimed) {
            Ok(kind) => kind,
            Err(why) => {
                dropped.push(format!("action {n} ({}): {why}", input.kind));
                continue;
            }
        };
        let mut action = Action::new(format!("s{step}a{n}"), kind);
        // A targeted action is placed by the browser, on the node, wherever the page is scrolled.
        if target.is_none()
            && !deferred
            && let Err(why) = place_on_screen(&mut action, input.screen, vp, screens)
        {
            dropped.push(format!("action {n} ({}): {why}", input.kind));
            continue;
        }
        // A scroll keeps its node in its kind (`Kind::Scroll::node`), for the browser to bring it into view or to scroll
        // the part of the page that holds it, and no target: a target only gives the gates a control to find again and
        // refuse, and a radio group with twins stopped a run's scroll six times in eight looks ("is now one of 3
        // controls alike"), each costing the driving model a call. Re-aiming never moves a scroll. A line read off the
        // screen has no node behind it: its point is where the wheel turns.
        if let Kind::Scroll { node, .. } = &mut action.kind {
            *node = target.as_ref().filter(|(target, _)| target.role != crate::page::SEEN).map(|(target, _)| target.clone());
        }
        action.target = if matches!(action.kind, Kind::Scroll { .. }) { None } else { target.map(|(target, _)| target) };
        action.deferred = deferred;
        action.within = clip_text(input.within.as_deref().unwrap_or("").trim(), MAX_LABEL_CHARS);
        let check = clip_text(&clean_check(input.check.as_deref().unwrap_or("")), MAX_CHECK_CHARS);
        action.check = match page {
            Some(page) => Check::bind(&check, page),
            None => check,
        };
        action.label = clip_text(input.label.as_deref().unwrap_or("").trim(), MAX_LABEL_CHARS);
        action.commit = commit_of(&input, &action.kind);
        if action.kind.is_tab() {
            tab_action = Some(n);
        }
        if action.kind.is_mail() {
            mail_action = Some(n);
        }
        valid.push(action);
    }
    if let Some(page) = page {
        withhold_secrets_from_checks(&mut valid, page);
        derive_typing_checks(&mut valid, page);
    }
    (valid, dropped)
}

/// A check as the model wrote it, without what a broken reply leaves in it. A reply whose string was closed too early
/// (a quote inside a check, unescaped) is repaired to JSON that holds the rest of the reply in the check: a recorded plan
/// had checks like `[75] value=""},{`, which no page could ever show. A check is a sentence or a bracketed claim about the
/// page and holds no braces; the text is cut where a brace begins, and a check left with a quote unclosed is no check.
pub fn clean_check(check: &str) -> String {
    let cut = check.find(['{', '}']).map_or(check, |at| &check[..at]);
    let cut = cut.trim().trim_end_matches([',', ';']).trim();
    if cut.matches('"').count() % 2 == 1 {
        return String::new();
    }
    cut.to_string()
}

/// The most characters of what was typed that a derived check holds.
const DERIVED_CHECK_CHARS: usize = 48;

/// The roles of the controls that take typed text and show it as their value.
const TYPED_INTO: &[&str] = &["textbox", "searchbox", "spinbutton", "clickable"];

/// Gives the typing that went into a control the map shows a check the model did not write: the control
/// is to hold what was typed, in the way the page writes it (`check::Test::Typed`). A plan whose typing
/// has no check is cut after a few actions for the model to look, and typing is the part of a form that
/// the map can answer for at no cost. The control is the one the nearest action before the typing took
/// hold of; a secret is never checked (`withhold_secrets_from_checks`).
fn derive_typing_checks(actions: &mut [Action], page: &PageMap) {
    let mut holding: Option<u32> = None;
    for action in actions.iter_mut() {
        if let Some(target) = &action.target {
            holding = Some(target.id);
            continue;
        }
        let typed = match &action.kind {
            Kind::Type { text, secret: false, vault: None } => text.trim().to_string(),
            _ => continue,
        };
        if typed.is_empty() || !action.check.trim().is_empty() || typed.contains('\n') {
            continue;
        }
        let Some(node) = holding.and_then(|id| page.nodes.iter().find(|node| node.id == id)) else { continue };
        if node.kind == "password" || node.opaque || !TYPED_INTO.contains(&node.role.as_str()) {
            continue;
        }
        let typed = clip_text(&typed, DERIVED_CHECK_CHARS);
        action.check = Check::bind(&format!("[{}] value~={typed:?}", node.id), page);
    }
}

/// A check that names what was typed into a password box (`value="…"`) holds the password: it is sent
/// to the checker and kept in the trace, and it could never be met, since the map never shows a
/// password and nor does the screen. What goes into a password box, or is typed from the vault by its
/// key, gets no check on its value. (A code typed as a secret into boxes the page shows is another
/// matter: its boxes are read, and the check says which character each holds.) The control the
/// nearest action before the typing took hold of is the one it goes into.
fn withhold_secrets_from_checks(actions: &mut [Action], page: &PageMap) {
    let mut holding: Option<u32> = None;
    for action in actions.iter_mut() {
        if let Some(target) = &action.target {
            holding = Some(target.id);
            continue;
        }
        let Kind::Type { vault, .. } = &action.kind else { continue };
        let into_password = holding.and_then(|id| page.nodes.iter().find(|node| node.id == id)).is_some_and(|node| node.kind == "password");
        if vault.is_some() || into_password {
            action.check.clear();
        }
    }
}

/// The node an action names on the page map, with the centre of its box in screenshot pixels
/// (which may lie off the screen: the browser scrolls to it). `None` when the action names
/// none; an error when it names one the map does not have.
fn aim(input: &RawAction, vp: &Viewport, page: Option<&PageMap>) -> Result<Option<(Target, Point)>, String> {
    let Some(id) = input.target else { return Ok(None) };
    let Some(page) = page else { return Err(format!("target [{id}] named, but the look carried no page map")) };
    let Some(node) = page.nodes.iter().find(|node| node.id == id) else { return Err(format!("there is no node [{id}] on the page map")) };
    // Text is read, never pressed.
    if node.is_text() && input.kind != "read" {
        return Err(format!("node [{id}] is plain text, not a control"));
    }
    let point = anchor::centre_of(node, vp);
    // A control with twins on the page is told from them by its section and place: the page redrawn,
    // the number means another node, and the section and place still mean this one.
    let identity = page.identity(id).map(|(_, identity)| identity).unwrap_or_default();
    Ok(Some((anchor::target_of(node, &identity), point)))
}

/// Gives the typing that goes into a control the map cannot read a check of its own: the text typed
/// is to show in that control, which only the screen can say. A model that wrote no check for it
/// (it sees nothing in the map to check) would otherwise go on blind and, finding nothing, type again.
/// The control is the one the nearest action before the typing took hold of.
pub fn check_typing_into_unreadable(actions: &mut [Action], page: &PageMap) {
    let mut holding: Option<u32> = None;
    for action in actions.iter_mut() {
        if let Some(target) = &action.target {
            holding = Some(target.id);
            continue;
        }
        let typed = match &action.kind {
            Kind::Type { text, secret: false, vault: None } => text.trim().to_string(),
            _ => continue,
        };
        if typed.is_empty() || !action.check.trim().is_empty() {
            continue;
        }
        let Some(node) = holding.and_then(|id| page.nodes.iter().find(|node| node.id == id)) else { continue };
        if node.opaque {
            action.check = Check::bind(&format!("[{}] value={typed:?}", node.id), page);
        }
    }
}

/// Whether a pointed action names its control by the model's words alone: a label, and neither a
/// number nor a point.
fn names_by_words(input: &RawAction) -> bool {
    input.target.is_none() && input.x.is_none() && input.y.is_none() && input.label.as_deref().is_some_and(|label| !label.trim().is_empty()) && matches!(input.kind.as_str(), "click" | "double_click" | "triple_click" | "right_click" | "hover")
}

/// What says which control an action's label names, when the label does not fit the control the number points at: the
/// decision model, in the engine (`run.rs`). It is given the label, the control the number points at and the controls the
/// words of the label may point at, and answers with the id of the control that is meant when that is another than the
/// numbered one. The label's words are never compared here to decide: they only find the controls to put to it.
pub trait LabelResolver {
    fn which(&self, label: &str, numbered: &PageNode, candidates: &[&PageNode], page: &PageMap) -> Option<u32>;
}

/// A resolver that names none: the number is the control.
pub struct NoResolver;

impl LabelResolver for NoResolver {
    fn which(&self, _label: &str, _numbered: &PageNode, _candidates: &[&PageNode], _page: &PageMap) -> Option<u32> {
        None
    }
}

/// The most controls put to the resolver for one label.
pub const MAX_LABEL_CANDIDATES: usize = 4;

/// The controls of the map other than the numbered one that the words of an action's label may point at: the controls
/// with the label's very words, else, when the numbered node shares no word with the label (or has no name to share one
/// with), the controls that agree with the label as a page's own label does (`labels_agree`). Nothing when the label is
/// the numbered node's own words, or when the numbered node has a word in common with it and no other control has the
/// label's very words, so that a label that merely words its control loosely ("the search box") goes through. This is a
/// search for what to put to the resolver; what it finds is not taken for an answer.
fn label_candidates<'a>(input: &RawAction, target: &Target, page: &'a PageMap) -> Vec<&'a PageNode> {
    let label = input.label.as_deref().unwrap_or("").trim();
    if label.is_empty() {
        return Vec::new();
    }
    let wanted = crate::action::label_words(label);
    let named = !target.name.trim().is_empty();
    // The numbered node has the label's words: the number and the label say the same.
    if named && !wanted.is_empty() && crate::action::label_words(&target.name) == wanted {
        return Vec::new();
    }
    let others = || page.nodes.iter().filter(|node| node.id != target.id && node.is_control());
    let exact: Vec<&PageNode> = others().filter(|node| !wanted.is_empty() && crate::action::label_words(&node.name) == wanted).take(MAX_LABEL_CANDIDATES).collect();
    if !exact.is_empty() {
        return exact;
    }
    if named && crate::action::labels_overlap(label, &target.name) {
        return Vec::new();
    }
    others().filter(|node| crate::action::labels_agree(label, &node.name)).take(MAX_LABEL_CANDIDATES).collect()
}

/// The kind an action is, with what it carries, once its fields are checked. `aimed` is the
/// point of the node the action targets, in place of any point the model wrote.
fn fill(input: &RawAction, vp: &Viewport, aimed: Option<Point>) -> Result<Kind, String> {
    let point = |input: &RawAction| -> Result<(f64, f64), String> {
        match aimed {
            Some(p) => Ok((p.x, p.y)),
            None => point(input, vp),
        }
    };
    Ok(match input.kind.as_str() {
        "click" => {
            let (x, y) = point(input)?;
            Kind::Click { x, y, modifiers: modifiers(input)? }
        }
        "double_click" => {
            let (x, y) = point(input)?;
            Kind::DoubleClick { x, y, modifiers: modifiers(input)? }
        }
        "triple_click" => {
            let (x, y) = point(input)?;
            Kind::TripleClick { x, y, modifiers: modifiers(input)? }
        }
        "right_click" => {
            let (x, y) = point(input)?;
            Kind::RightClick { x, y, modifiers: modifiers(input)? }
        }
        "hover" => {
            let (x, y) = point(input)?;
            Kind::Hover { x, y, modifiers: modifiers(input)? }
        }
        "drag" => {
            let raw = input.path.as_deref().unwrap_or(&[]);
            if raw.len() < 2 {
                return Err("a drag needs a path of at least two points".to_string());
            }
            if raw.len() > MAX_PATH_POINTS {
                return Err(format!("the path has more than {MAX_PATH_POINTS} points"));
            }
            let mut path = Vec::with_capacity(raw.len());
            for p in raw {
                match (p.x, p.y) {
                    (Some(x), Some(y)) if inside(x, y, vp) => path.push(Point { x, y }),
                    (Some(x), Some(y)) => return Err(format!("the point ({x:.0}, {y:.0}) lies outside the {}x{} screenshot", vp.width, vp.height)),
                    _ => return Err("a point of the path has no x or y".to_string()),
                }
            }
            Kind::Drag { path, modifiers: modifiers(input)? }
        }
        "upload" => {
            let (x, y) = point(input)?;
            Kind::Upload { x, y, resource: input.resource.as_deref().unwrap_or("").trim().to_string(), file_name: String::new() }
        }
        "type" if input.vault.as_deref().is_some_and(|key| !key.trim().is_empty()) => {
            // The value is the runner's to put in: the model names the key and writes no text.
            Kind::Type { text: String::new(), secret: true, vault: input.vault.as_deref().map(|key| key.trim().to_string()) }
        }
        "recall" => {
            let key = input.key.as_deref().unwrap_or("").trim().to_string();
            if key.is_empty() {
                return Err("there is no saved answer named to recall".to_string());
            }
            Kind::Recall { key }
        }
        "skill" => {
            let name = input.name.as_deref().unwrap_or("").trim().to_string();
            if name.is_empty() {
                return Err("there is no skill named to read".to_string());
            }
            Kind::Skill { name }
        }
        "type" => {
            let text = input.text.clone().unwrap_or_default();
            if text.is_empty() {
                // Typing nothing is how a person empties a box: select what is in it, delete it.
                return Ok(Kind::Key { keys: "Control+a Backspace".to_string() });
            }
            if text.chars().count() > MAX_TYPE_CHARS {
                return Err(format!("the text is longer than {MAX_TYPE_CHARS} characters"));
            }
            Kind::Type { text, secret: input.secret.unwrap_or(false), vault: None }
        }
        "key" => {
            let keys = input.keys.as_deref().unwrap_or("").trim().to_string();
            if keys.is_empty() {
                return Err("there is no key to press".to_string());
            }
            if keys.split_whitespace().count() > MAX_KEY_TOKENS {
                return Err(format!("more than {MAX_KEY_TOKENS} keys"));
            }
            Kind::Key { keys }
        }
        "scroll" => {
            let (dx, dy) = (input.dx.unwrap_or(0.0), input.dy.unwrap_or(0.0));
            let moves = dx != 0.0 || dy != 0.0;
            // Straight to a height of the page; or, for a node and no distance, to where the node is, a third of the
            // screen down so what is round it shows too. The browser brings the node into view in whatever part of the
            // page holds it (a list beside a map scrolls, the page does not): the height is for a node it cannot find again.
            let to = match (input.to, aimed) {
                (Some(to), _) => Some(to.max(0.0).min(vp.page_height.max(0.0))),
                (None, Some(p)) if !moves => Some((p.y + vp.scroll_y - vp.height as f64 / 3.0).max(0.0)),
                _ => None,
            };
            if let Some(to) = to {
                return Ok(Kind::Scroll { x: None, y: None, dx: 0.0, dy: 0.0, to: Some(to), node: None });
            }
            if !moves {
                return Err("there is no distance to scroll".to_string());
            }
            // A distance scrolls the part of the page that holds the node, whose centre is where the wheel turns when the
            // browser cannot find it again; or turns the wheel at the point given. With neither, the browser scrolls the
            // page's own scrolling part: the middle of the screen may be a map, which takes the wheel as a zoom, and a
            // scroll aimed there zooms the map and never moves the list beside it.
            let (x, y) = match (aimed, input.x, input.y) {
                (Some(p), _, _) => (Some(p.x), Some(p.y)),
                (None, Some(x), Some(y)) if inside(x, y, vp) => (Some(x), Some(y)),
                _ => (None, None),
            };
            Kind::Scroll {
                x,
                y,
                dx: dx.clamp(-MAX_SCROLL_PAGES * vp.width as f64, MAX_SCROLL_PAGES * vp.width as f64),
                dy: dy.clamp(-MAX_SCROLL_PAGES * vp.height as f64, MAX_SCROLL_PAGES * vp.height as f64),
                to: None,
                node: None,
            }
        }
        "read" => {
            if aimed.is_none() {
                return Err("read needs a target node".to_string());
            }
            Kind::Read
        }
        "wait" => Kind::Wait { ms: input.ms.unwrap_or(DEFAULT_WAIT_MS).clamp(MIN_WAIT_MS, MAX_WAIT_MS) },
        "navigate" => {
            let url = input.url.as_deref().unwrap_or("").trim().to_string();
            if url.is_empty() {
                return Err("there is no address to go to".to_string());
            }
            if url.chars().count() > MAX_URL_CHARS {
                return Err("the address is too long".to_string());
            }
            let lower = url.to_ascii_lowercase();
            if !(lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("file://")) {
                return Err(format!("{url:?} is not a web address: write it whole, starting with https://"));
            }
            Kind::Navigate { url }
        }
        "choose" => {
            let option = input.option.as_deref().unwrap_or("").trim().to_string();
            if option.is_empty() {
                return Err("there is no option to choose".to_string());
            }
            if option.chars().count() > MAX_LABEL_CHARS {
                return Err(format!("the option is longer than {MAX_LABEL_CHARS} characters"));
            }
            Kind::Choose { option, hint: String::new() }
        }
        "read_pages" => {
            let mut urls: Vec<String> = Vec::new();
            for url in input.urls.as_deref().unwrap_or(&[]).iter().map(|url| url.trim()) {
                let lower = url.to_ascii_lowercase();
                if !(lower.starts_with("http://") || lower.starts_with("https://")) || url.chars().count() > MAX_URL_CHARS {
                    return Err(format!("{url:?} is not a web address to read: write it whole, starting with https://"));
                }
                if !urls.iter().any(|known| known == url) {
                    urls.push(url.to_string());
                }
            }
            if urls.is_empty() {
                return Err("there is no page to read".to_string());
            }
            if urls.len() > MAX_READ_PAGES {
                return Err(format!("more than {MAX_READ_PAGES} pages at once"));
            }
            Kind::ReadPages { urls }
        }
        "search" => {
            let query = input.query.as_deref().unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ");
            if query.is_empty() {
                return Err("there is nothing to search for".to_string());
            }
            if query.chars().count() > MAX_SEARCH_CHARS {
                return Err(format!("the search is longer than {MAX_SEARCH_CHARS} characters: a few words find more"));
            }
            Kind::Search { query }
        }
        "read_document" => {
            let url = input.url.as_deref().unwrap_or("").trim().to_string();
            let lower = url.to_ascii_lowercase();
            if !(lower.starts_with("http://") || lower.starts_with("https://")) || url.chars().count() > MAX_URL_CHARS {
                return Err(format!("{url:?} is not a web address to read: write it whole, starting with https://"));
            }
            Kind::ReadDocument { url }
        }
        "back" => Kind::Back,
        "switch_tab" => Kind::SwitchTab { tab: input.tab.ok_or_else(|| "switch_tab needs the number of a tab from the list of tabs".to_string())? },
        "new_tab" => {
            let url = input.url.as_deref().unwrap_or("").trim().to_string();
            let lower = url.to_ascii_lowercase();
            if !(lower.starts_with("http://") || lower.starts_with("https://")) || url.chars().count() > MAX_URL_CHARS {
                return Err(format!("{url:?} is not a web address to open in a new tab: write it whole, starting with https://"));
            }
            Kind::NewTab { url, background: input.background.unwrap_or(false) }
        }
        "close_tab" => Kind::CloseTab { tab: input.tab },
        "park_tab" => Kind::ParkTab { tab: input.tab.ok_or_else(|| "park_tab needs the number of a tab from the list of tabs".to_string())? },
        "mail_code" => Kind::MailCode { want: if input.want.as_deref().map(str::trim) == Some("link") { crate::action::Want::Link } else { crate::action::Want::Code } },
        "survey" => Kind::Survey,
        "resume" => Kind::Resume,
        _ => return Err("that is not an action the harness can send".to_string()),
    })
}

/// The keys held during the action, in one spelling (`Shift+Meta`), or empty for none.
fn modifiers(input: &RawAction) -> Result<String, String> {
    let text = input.modifiers.as_deref().unwrap_or("").trim();
    if text.is_empty() {
        return Ok(String::new());
    }
    let mut held: Vec<&str> = Vec::new();
    for part in text.split('+').map(str::trim).filter(|p| !p.is_empty()) {
        let name = match part.to_ascii_lowercase().as_str() {
            "shift" => "Shift",
            "control" | "ctrl" => "Control",
            "alt" | "option" => "Alt",
            "meta" | "command" | "cmd" => "Meta",
            _ => return Err(format!("{part:?} is not a key that can be held (Shift, Control, Alt, Meta)")),
        };
        if !held.contains(&name) {
            held.push(name);
        }
    }
    Ok(held.join("+"))
}

/// The action's point, when it has one inside the screenshot.
fn point(input: &RawAction, vp: &Viewport) -> Result<(f64, f64), String> {
    match (input.x, input.y) {
        (Some(x), Some(y)) if inside(x, y, vp) => Ok((x, y)),
        (Some(x), Some(y)) => Err(format!("the point ({x:.0}, {y:.0}) lies outside the {}x{} screenshot", vp.width, vp.height)),
        _ => Err("the action has no point".to_string()),
    }
}

fn inside(x: f64, y: f64, vp: &Viewport) -> bool {
    x.is_finite() && y.is_finite() && x >= 0.0 && x <= vp.width as f64 && y >= 0.0 && y <= vp.height as f64
}

/// Binds a point action to the survey screen its point was measured on: the browser scrolls
/// there before the action. Typing and keys follow the action before them.
fn place_on_screen(action: &mut Action, screen: Option<u32>, vp: &Viewport, screens: &[f64]) -> Result<(), String> {
    let Some(screen) = screen else { return Ok(()) };
    if action.point().is_none() || screens.is_empty() {
        return Ok(());
    }
    let index = screen.max(1) as usize;
    if index > screens.len() {
        return Err(format!("there is no screen {screen} (the survey has {})", screens.len()));
    }
    action.scroll_to = Some(screens[index - 1]);
    action.page_height = vp.page_height;
    action.zone = index as u32;
    Ok(())
}

/// What a click does beyond the click, when the model said and the action is a click.
fn commit_of(input: &RawAction, kind: &Kind) -> Commit {
    if !matches!(kind, Kind::Click { .. }) {
        return Commit::None;
    }
    match input.commit.as_deref().map(str::trim) {
        Some("next") => Commit::Next,
        Some("send") => Commit::Send,
        Some("pay") => Commit::Pay,
        Some("post") => Commit::Post,
        Some("delete") => Commit::Delete,
        Some("create_account") => Commit::CreateAccount,
        Some("attest") => Commit::Attest,
        _ => Commit::None,
    }
}

/// The first `max_chars` characters of the text.
pub fn clip_text(text: &str, max_chars: usize) -> String {
    match text.char_indices().nth(max_chars) {
        Some((end, _)) => text[..end].to_string(),
        None => text.to_string(),
    }
}

/// The JSON schema the reply must fit. A provider's strict mode needs every property of an
/// object present, so an action is one of several shapes, each with only the fields its kind
/// uses: a click is not twelve fields with nine of them null. The order of the properties is the
/// order the model writes them in: the observation first, so it reads the screen before it
/// decides, and the actions last.
/// With `dom`, a pointed action names a node by number (`target`) instead of a point, scroll
/// goes to a height or a node, and `read` exists. With `points` too (hybrid mode), a pointed
/// action may name a point of the screen instead, for what the map has no node for.
/// With a vault that has details to type by reference, `type` also has a `vault`; with answers
/// to recall, there is a `recall` action.
pub fn reply_schema(survey: bool, checks: bool, dom: bool, points: bool, vault: &crate::vault::Vault) -> Value {
    reply_schema_for(survey, checks, dom, points, vault, false)
}

/// [`reply_schema`] for a run that may have tabs (`Task::tabs`): `switch_tab`, `new_tab`, `close_tab` and
/// `park_tab` exist too. The same for the whole run, so that the prompt the provider caches does not change in
/// the middle of it.
pub fn reply_schema_for(survey: bool, checks: bool, dom: bool, points: bool, vault: &crate::vault::Vault, tabs: bool) -> Value {
    reply_schema_with(survey, checks, dom, points, vault, tabs, false)
}

/// [`reply_schema_for`] for a task that goes in milestones (`Task::milestones`), which has a `milestone` too. Fixed for
/// the whole run like the rest.
pub fn reply_schema_with(survey: bool, checks: bool, dom: bool, points: bool, vault: &crate::vault::Vault, tabs: bool, milestones: bool) -> Value {
    reply_schema_full(survey, checks, dom, points, vault, tabs, milestones, false)
}

/// [`reply_schema_with`] for a task that has skills (`Task::skills`), which has a `skill` action too. Fixed for the whole run like
/// the rest.
#[allow(clippy::too_many_arguments)]
pub fn reply_schema_full(survey: bool, checks: bool, dom: bool, points: bool, vault: &crate::vault::Vault, tabs: bool, milestones: bool, skills: bool) -> Value {
    // DOM mode plans from the map: no survey, no screens, no settled parts, no field list.
    let survey = survey && !dom;
    let string = json!({"type": "string"});
    let null_string = or_null(json!({"type": "string"}));
    let number = json!({"type": "number"});
    let null_number = or_null(json!({"type": "number"}));
    let integer = json!({"type": "integer"});
    let null_integer = or_null(json!({"type": "integer"}));
    let point = |kinds: &[&str], extra: Vec<(&str, Value)>| -> Value {
        let mut fields = vec![("kind", kind_enum(kinds))];
        if survey {
            fields.push(("screen", null_integer.clone()));
        }
        if dom && points {
            fields.push(("target", null_integer.clone()));
            fields.push(("x", null_number.clone()));
            fields.push(("y", null_number.clone()));
        } else if dom {
            fields.push(("target", integer.clone()));
        } else {
            fields.push(("x", number.clone()));
            fields.push(("y", number.clone()));
        }
        fields.push(("label", null_string.clone()));
        fields.extend(extra);
        if checks {
            fields.push(("check", null_string.clone()));
        }
        object(fields)
    };
    let plain = |kind: &str, extra: Vec<(&str, Value)>| -> Value {
        let mut fields = vec![("kind", kind_enum(&[kind]))];
        fields.extend(extra);
        if checks {
            fields.push(("check", null_string.clone()));
        }
        object(fields)
    };
    let held = or_null(json!({"type": "string", "enum": ["Shift", "Control", "Alt", "Meta", "Shift+Meta", "Shift+Control", "Shift+Alt"]}));
    let mut drag = vec![("kind", kind_enum(&["drag"]))];
    if survey {
        drag.push(("screen", null_integer.clone()));
    }
    drag.push(("path", json!({"type": "array", "items": object(vec![("x", number.clone()), ("y", number.clone())])})));
    drag.push(("label", null_string.clone()));
    drag.push(("modifiers", held.clone()));
    if checks {
        drag.push(("check", null_string.clone()));
    }
    let mut shapes = vec![
        point(&["click", "double_click", "triple_click", "right_click", "hover"], {
            let mut extra = vec![
                ("commit", or_null(json!({"type": "string", "enum": ["next", "send", "pay", "post", "delete", "create_account", "attest"]}))),
                ("modifiers", held),
            ];
            // A control named by its label alone says which part of the page it is in.
            if dom && points {
                extra.push(("in", null_string.clone()));
            }
            extra
        }),
        object(drag),
        point(&["upload"], vec![("resource", null_string.clone())]),
        plain("type", {
            let mut fields = vec![("text", string.clone()), ("secret", or_null(json!({"type": "boolean"})))];
            if vault.has_references() {
                fields.push(("vault", null_string.clone()));
            }
            fields
        }),
        plain("key", vec![("keys", string.clone())]),
        if dom && points {
            // A point too, for a part of the page the map has no node for (a list drawn beside a map).
            plain("scroll", vec![("to", null_number.clone()), ("target", null_integer.clone()), ("x", null_number.clone()), ("y", null_number.clone()), ("dx", null_number.clone()), ("dy", null_number.clone())])
        } else if dom {
            plain("scroll", vec![("to", null_number.clone()), ("target", null_integer.clone()), ("dx", null_number.clone()), ("dy", null_number.clone())])
        } else {
            plain("scroll", vec![("x", null_number.clone()), ("y", null_number.clone()), ("dx", number.clone()), ("dy", number.clone())])
        },
        object(vec![("kind", kind_enum(&["wait"])), ("ms", json!({"type": "integer"}))]),
        plain("navigate", vec![("url", string.clone())]),
        plain("choose", vec![("option", string.clone())]),
        plain("back", vec![]),
        object(vec![("kind", kind_enum(&["resume"]))]),
        // Whatever the mode: a search's result and a document's text are words, not a map.
        plain("search", vec![("query", string.clone())]),
        plain("read_document", vec![("url", string.clone())]),
    ];
    if survey {
        shapes.push(object(vec![("kind", kind_enum(&["survey"]))]));
    }
    if vault.has_answers() {
        shapes.push(plain("recall", vec![("key", string.clone())]));
    }
    // Only when the run can read the person's mail, which is so from its start (`vault::MAIL_CODE_KEY`).
    if vault.field(crate::vault::MAIL_CODE_KEY).is_some() {
        shapes.push(plain("mail_code", vec![("want", json!({"type": "string", "enum": ["code", "link"]}))]));
    }
    // Only a run that was given skills (`Task::skills`), which is so from its start.
    if skills {
        shapes.push(plain("skill", vec![("name", string.clone())]));
    }
    if dom {
        shapes.push(plain("read", vec![("target", integer.clone())]));
        shapes.push(plain("read_pages", vec![("urls", json!({"type": "array", "items": {"type": "string"}}))]));
    }
    if tabs {
        // The number is the one the list of tabs gives; a close without one closes the tab the run is in.
        shapes.push(plain("switch_tab", vec![("tab", integer.clone())]));
        shapes.push(plain("new_tab", vec![("url", string.clone()), ("background", or_null(json!({"type": "boolean"})))]));
        shapes.push(plain("close_tab", vec![("tab", null_integer.clone())]));
        shapes.push(plain("park_tab", vec![("tab", integer.clone())]));
    }
    let stop = or_null(object(vec![
        ("reason", json!({"type": "string", "enum": ["captcha", "verification_code", "verification_link", "identity", "payment", "credentials", "account_rejected", "unavailable", "decision", "missing_detail", "page_problem", "other"]})),
        ("problem", string.clone()),
        ("action", string.clone()),
    ]));
    let mut fields = vec![
        ("observation", string.clone()),
        ("memo", null_string.clone()),
        ("status", json!({"type": "string", "enum": ["working", "done", "need_person", "stuck"]})),
        ("message", string.clone()),
        ("proof", null_string.clone()),
        ("answer", null_string.clone()),
        ("source", or_null(json!({"type": "array", "items": object(vec![("node", null_integer.clone()), ("text", string.clone())])}))),
        ("learned", or_null(json!({"type": "array", "items": {"type": "string"}}))),
        ("stop", stop),
        (
            "question",
            or_null(object(vec![
                ("text", string.clone()),
                ("about", null_string.clone()),
                ("options", or_null(json!({"type": "array", "items": {"type": "string"}}))),
                ("private", or_null(json!({"type": "boolean"}))),
            ])),
        ),
        ("assumed", or_null(json!({"type": "array", "items": {"type": "string"}}))),
    ];
    if milestones {
        fields.push(("milestone", or_null(object(vec![("status", json!({"type": "string", "enum": ["done", "failed"]})), ("result", string.clone())]))));
    }
    if survey {
        // The screens the model will not come back to: asked last of the notes, before the plan.
        fields.push(("settled", or_null(json!({"type": "array", "items": {"type": "integer"}}))));
        // Every question of the form as the model reads it, with its state: the run's to-do list.
        let field = object(vec![
            ("label", string.clone()),
            ("screen", json!({"type": "integer"})),
            ("y", number.clone()),
            ("state", json!({"type": "string", "enum": ["filled", "empty", "optional", "needs_person"]})),
        ]);
        fields.push(("fields", or_null(json!({"type": "array", "items": field}))));
    }
    fields.push(("actions", json!({"type": "array", "items": {"anyOf": shapes}})));
    object(fields)
}

/// A field that may be null, written as `anyOf` with null: the one form every provider's strict mode takes. A list of
/// types (`"type": ["string", "null"]`) is not: Anthropic checks an `enum` against the whole list as one type and
/// refuses the schema ("Enum value 'all' does not match declared type '['string', 'null']'"), so no field is written
/// that way (`every_reply_schema_is_one_every_provider_takes`).
fn or_null(schema: Value) -> Value {
    json!({"anyOf": [{"type": "null"}, schema]})
}

/// A strict object schema over fields, in order.
fn object(fields: Vec<(&str, Value)>) -> Value {
    let mut properties = Map::new();
    let mut required = Vec::new();
    for (name, schema) in fields {
        required.push(Value::String(name.to_string()));
        properties.insert(name.to_string(), schema);
    }
    json!({"type": "object", "additionalProperties": false, "required": required, "properties": properties})
}

fn kind_enum(kinds: &[&str]) -> Value {
    json!({"type": "string", "enum": kinds})
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::Vault;

    fn raw(json: &str) -> RawAction {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn a_check_keeps_none_of_the_debris_of_a_broken_reply() {
        assert_eq!(clean_check("[75] value=\"\"},{"), "[75] value=\"\"");
        assert_eq!(clean_check("  [12] value=\"abc\"}]}  "), "[12] value=\"abc\"");
        assert_eq!(clean_check("The page shows the Next button"), "The page shows the Next button");
        assert_eq!(clean_check("[3] checked"), "[3] checked");
        // A quote left open by the cut: what is left is not a claim about the page.
        assert_eq!(clean_check("[9] value=\"x},{\"kind\":\"click\""), "");
    }

    #[test]
    fn a_tab_action_names_a_tab_and_ends_the_plan() {
        let vp = Viewport { width: 800, height: 600, page_height: 3000.0, ..Default::default() };
        let written = vec![
            raw(r#"{"kind":"click","x":10,"y":10}"#),
            raw(r#"{"kind":"switch_tab","tab":2}"#),
            raw(r#"{"kind":"click","x":20,"y":20}"#),
            raw(r#"{"kind":"close_tab","tab":null}"#),
        ];
        let (valid, dropped) = check_actions(1, written, &vp, 30, &[], None, &NoResolver);
        // What was planned after the tab action was made for the page it leaves.
        assert_eq!(valid.len(), 2);
        assert_eq!(valid[1].kind, Kind::SwitchTab { tab: 2 });
        assert_eq!(dropped.len(), 2);
        assert!(dropped[0].contains("tab action"), "{}", dropped[0]);
        // A close with no number closes the tab the run is in; a switch or a park without one is refused.
        let (valid, _) = check_actions(1, vec![raw(r#"{"kind":"close_tab"}"#)], &vp, 30, &[], None, &NoResolver);
        assert_eq!(valid[0].kind, Kind::CloseTab { tab: None });
        let (valid, dropped) = check_actions(1, vec![raw(r#"{"kind":"switch_tab"}"#), raw(r#"{"kind":"park_tab","tab":1}"#)], &vp, 30, &[], None, &NoResolver);
        assert_eq!(valid.len(), 1);
        assert_eq!(valid[0].kind, Kind::ParkTab { tab: 1 });
        assert!(dropped[0].contains("needs the number"), "{}", dropped[0]);
        // A new tab names a whole address, and ends the plan too; with "background" the run stays where it is.
        let (valid, dropped) = check_actions(1, vec![raw(r#"{"kind":"new_tab","url":" https://shop.example/item ","background":true}"#), raw(r#"{"kind":"click","x":5,"y":5}"#)], &vp, 30, &[], None, &NoResolver);
        assert_eq!(valid.len(), 1);
        assert_eq!(valid[0].kind, Kind::NewTab { url: "https://shop.example/item".to_string(), background: true });
        assert_eq!(dropped.len(), 1);
        let (valid, _) = check_actions(1, vec![raw(r#"{"kind":"new_tab","url":"https://shop.example/"}"#)], &vp, 30, &[], None, &NoResolver);
        assert_eq!(valid[0].kind, Kind::NewTab { url: "https://shop.example/".to_string(), background: false });
        let (valid, dropped) = check_actions(1, vec![raw(r#"{"kind":"new_tab","url":"the shop"}"#)], &vp, 30, &[], None, &NoResolver);
        assert!(valid.is_empty());
        assert!(dropped[0].contains("not a web address"), "{}", dropped[0]);
        // The tab actions are in the schema of a run that has tabs, and only there.
        let with = reply_schema_for(false, true, true, false, &Vault::default(), true).to_string();
        let without = reply_schema(false, true, true, false, &Vault::default()).to_string();
        assert!(with.contains("switch_tab") && with.contains("new_tab") && with.contains("close_tab") && with.contains("park_tab"));
        assert!(!without.contains("switch_tab") && !without.contains("new_tab") && !without.contains("park_tab"));
    }

    #[test]
    fn actions_are_checked_placed_and_named() {
        let vp = Viewport { width: 800, height: 600, page_height: 3000.0, ..Default::default() };
        let raw = vec![
            raw(r#"{"kind":"click","screen":2,"x":100,"y":50,"label":"Send","commit":"send","check":"a thank-you"}"#),
            raw(r#"{"kind":"type","text":""}"#),
            raw(r#"{"kind":"wait","ms":5}"#),
            raw(r#"{"kind":"scroll","dy":99999}"#),
            raw(r#"{"kind":"click","x":900,"y":50}"#),
            raw(r#"{"kind":"survey"}"#),
            raw(r#"{"kind":"dance"}"#),
            raw(r#"{"kind":"drag","screen":1,"path":[{"x":10,"y":10},{"x":50,"y":60}],"modifiers":"shift+cmd","label":"Brush"}"#),
            raw(r#"{"kind":"drag","path":[{"x":10,"y":10}]}"#),
            raw(r#"{"kind":"click","x":5,"y":5,"modifiers":"Hyper"}"#),
            raw(r#"{"kind":"navigate","url":"https://example.test/a"}"#),
            raw(r#"{"kind":"navigate","url":"example.test"}"#),
            raw(r#"{"kind":"back"}"#),
            raw(r#"{"kind":"choose","option":" United States of America "}"#),
            raw(r#"{"kind":"choose","option":""}"#),
        ];
        let (valid, dropped) = check_actions(3, raw, &vp, 30, &[0.0, 500.0], None, &NoResolver);
        let ids: Vec<&str> = valid.iter().map(|a| a.id.as_str()).collect();
        // A type of nothing empties the focused box: it is the keys that select and delete.
        assert_eq!(ids, vec!["s3a1", "s3a2", "s3a3", "s3a4", "s3a6", "s3a8", "s3a11", "s3a13", "s3a14"]);
        assert_eq!(valid[1].kind, Kind::Key { keys: "Control+a Backspace".to_string() });
        assert_eq!(valid[8].kind, Kind::Choose { option: "United States of America".to_string(), hint: String::new() });
        assert_eq!(valid[6].kind, Kind::Navigate { url: "https://example.test/a".to_string() });
        assert_eq!(valid[7].kind, Kind::Back);
        assert_eq!(valid[5].kind, Kind::Drag { path: vec![Point { x: 10.0, y: 10.0 }, Point { x: 50.0, y: 60.0 }], modifiers: "Shift+Meta".to_string() });
        assert_eq!(valid[5].zone, 1);
        assert_eq!(valid[5].label, "Brush");
        assert_eq!(valid[0].scroll_to, Some(500.0));
        assert_eq!(valid[0].zone, 2);
        assert_eq!(valid[0].commit, Commit::Send);
        assert_eq!(valid[0].label, "Send");
        assert_eq!(valid[2].kind, Kind::Wait { ms: 100 });
        // A distance with no point is the page's own scrolling part, which the browser finds: not the middle of the screen.
        assert_eq!(valid[3].kind, Kind::Scroll { x: None, y: None, dx: 0.0, dy: 1800.0, to: None, node: None });
        assert_eq!(valid[4].kind, Kind::Survey);
        assert_eq!(dropped.len(), 6);
    }

    #[test]
    fn a_scroll_with_a_distance_moves_the_part_that_holds_its_node_or_the_point_it_names() {
        use crate::page::{PageMap, PageNode};
        let vp = Viewport { width: 800, height: 600, page_width: 800.0, page_height: 600.0, ..Default::default() };
        let page = PageMap {
            nodes: vec![
                PageNode { id: 1, role: "pane".into(), x: 0.0, y: 80.0, w: 400.0, h: 500.0, ..Default::default() },
                PageNode { id: 2, role: crate::page::SEEN.into(), name: "Lisbon".into(), x: 600.0, y: 300.0, w: 60.0, h: 14.0, ..Default::default() },
            ],
        };
        let written = vec![
            raw(r#"{"kind":"scroll","target":1,"dy":600}"#),
            raw(r#"{"kind":"scroll","target":2,"dy":600}"#),
            raw(r#"{"kind":"scroll","x":200,"y":400,"dy":600}"#),
            raw(r#"{"kind":"scroll","dy":600}"#),
        ];
        let (valid, dropped) = check_actions(1, written, &vp, 30, &[], Some(&page), &NoResolver);
        assert!(dropped.is_empty(), "{dropped:?}");
        // The pane scrolls; its centre is where the wheel turns if the browser cannot find it again.
        let pane = Target { id: 1, role: "pane".into(), ..Default::default() };
        assert_eq!(valid[0].kind, Kind::Scroll { x: Some(200.0), y: Some(330.0), dx: 0.0, dy: 600.0, to: None, node: Some(pane) });
        // A line read off the screen has no node behind it: the wheel turns where its words are.
        assert_eq!(valid[1].kind, Kind::Scroll { x: Some(630.0), y: Some(307.0), dx: 0.0, dy: 600.0, to: None, node: None });
        assert_eq!(valid[2].kind, Kind::Scroll { x: Some(200.0), y: Some(400.0), dx: 0.0, dy: 600.0, to: None, node: None });
        // No node and no point: the page's own scrolling part, never the middle of the screen.
        assert_eq!(valid[3].kind, Kind::Scroll { x: None, y: None, dx: 0.0, dy: 600.0, to: None, node: None });
        assert!(valid.iter().all(|action| action.target.is_none()));
    }

    #[test]
    fn a_target_gives_the_action_its_point_and_binds_its_check_to_the_node() {
        use crate::page::{PageMap, PageNode};
        let vp = Viewport { width: 800, height: 600, scroll_y: 1000.0, page_width: 800.0, page_height: 3000.0, ..Default::default() };
        let page = PageMap {
            nodes: vec![
                PageNode { id: 1, role: "radio".into(), name: "Work".into(), x: 100.0, y: 1200.0, w: 20.0, h: 20.0, ..Default::default() },
                PageNode { id: 2, role: "text".into(), name: "Some words".into(), x: 0.0, y: 0.0, w: 100.0, h: 10.0, ..Default::default() },
                PageNode { id: 3, role: "button".into(), name: "Continue".into(), x: 100.0, y: 2500.0, w: 100.0, h: 40.0, ..Default::default() },
            ],
        };
        let written = vec![
            raw(r#"{"kind":"click","target":1,"check":"[1] checked"}"#),
            raw(r#"{"kind":"click","target":2}"#),
            raw(r#"{"kind":"click","target":9}"#),
            raw(r#"{"kind":"scroll","target":3}"#),
            raw(r#"{"kind":"scroll","to":2400}"#),
            raw(r#"{"kind":"read","target":3}"#),
            raw(r#"{"kind":"read"}"#),
            raw(r#"{"kind":"click","x":5,"y":5,"check":"the list is open"}"#),
            raw(r#"{"kind":"read","target":2}"#),
        ];
        let (valid, dropped) = check_actions(1, written, &vp, 30, &[], Some(&page), &NoResolver);
        let ids: Vec<&str> = valid.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, vec!["s1a1", "s1a4", "s1a5", "s1a6", "s1a8", "s1a9"]);
        // Text is read, never pressed: the click on it is refused, the read of it is not.
        assert_eq!(valid[5].kind, Kind::Read);
        assert_eq!(valid[5].target.as_ref().map(|t| (t.id, t.role.as_str())), Some((2, "text")));
        // The point is the node's centre in screenshot pixels, off screen or not.
        assert_eq!(valid[0].kind, Kind::Click { x: 110.0, y: 210.0, modifiers: String::new() });
        assert_eq!(valid[0].target, Some(Target { id: 1, role: "radio".into(), name: "Work".into(), ..Default::default() }));
        assert_eq!(valid[0].check, "[radio \"Work\"] checked");
        assert!(valid[0].scroll_to.is_none());
        let continue_button = Target { id: 3, role: "button".into(), name: "Continue".into(), ..Default::default() };
        assert_eq!(valid[1].kind, Kind::Scroll { x: None, y: None, dx: 0.0, dy: 0.0, to: Some(2320.0), node: Some(continue_button) });
        assert_eq!(valid[1].target, None, "a scroll keeps its node in its kind, never as a target the gates refuse on");
        assert_eq!(valid[2].kind, Kind::Scroll { x: None, y: None, dx: 0.0, dy: 0.0, to: Some(2400.0), node: None });
        assert_eq!(valid[3].kind, Kind::Read);
        assert_eq!(valid[3].target.as_ref().map(|t| t.id), Some(3));
        assert_eq!(valid[4].check, "the list is open");
        assert_eq!(dropped.len(), 3);
        assert!(dropped[0].contains("plain text"), "{}", dropped[0]);
        assert!(dropped[1].contains("no node [9]"), "{}", dropped[1]);
        assert!(dropped[2].contains("needs a target"), "{}", dropped[2]);
        // Without a map, a target is refused rather than guessed.
        let (valid, dropped) = check_actions(1, vec![raw(r#"{"kind":"click","target":1}"#)], &vp, 30, &[], None, &NoResolver);
        assert!(valid.is_empty() && dropped[0].contains("no page map"), "{dropped:?}");
    }

    /// A resolver that names a fixed control (or none), and notes what it was asked: the label, the numbered control and the
    /// controls put to it.
    struct Picks {
        pick: Option<u32>,
        asked: std::sync::Mutex<Vec<(String, u32, Vec<u32>)>>,
    }

    impl Picks {
        fn of(pick: Option<u32>) -> Picks {
            Picks { pick, asked: std::sync::Mutex::new(Vec::new()) }
        }
    }

    impl LabelResolver for Picks {
        fn which(&self, label: &str, numbered: &PageNode, candidates: &[&PageNode], _page: &PageMap) -> Option<u32> {
            self.asked.lock().unwrap().push((label.to_string(), numbered.id, candidates.iter().map(|node| node.id).collect()));
            self.pick
        }
    }

    #[test]
    fn an_action_whose_label_may_name_another_control_is_put_to_the_resolver_and_is_never_refused() {
        use crate::page::{PageMap, PageNode};
        let vp = Viewport { width: 800, height: 600, page_width: 800.0, page_height: 900.0, ..Default::default() };
        let node = |id: u32, role: &str, name: &str, y: f64| PageNode { id, role: role.into(), name: name.into(), x: 100.0, y, w: 200.0, h: 40.0, ..Default::default() };
        let page = PageMap { nodes: vec![node(48, "textbox", "Role Description", 100.0), node(49, "button", "Add Another", 200.0), node(52, "button", "Add", 300.0), node(53, "textbox", "Search", 400.0)] };
        // The number of the button next to the box it means: the label is the box's very words. The resolver is asked, says the box, and the
        // click goes to the box, with its check. A label that is the words of the numbered control itself is asked of nobody.
        let written = vec![
            raw(r#"{"kind":"click","target":52,"label":"Add"}"#),
            raw(r#"{"kind":"click","target":49,"label":"Role Description","check":"[49] focused"}"#),
            raw(r#"{"kind":"type","text":"Developed systems"}"#),
            raw(r#"{"kind":"click","target":52,"label":"Add"}"#),
        ];
        let resolver = Picks::of(Some(48));
        let (valid, dropped) = check_actions(1, written, &vp, 30, &[], Some(&page), &resolver);
        assert!(dropped.is_empty(), "{dropped:?}");
        assert_eq!(valid.len(), 4);
        assert_eq!(valid[1].target.as_ref().map(|t| t.id), Some(48), "the resolver's word wins over the number");
        assert!(valid[1].check.contains("Role Description") && !valid[1].check.contains("Add Another"), "{}", valid[1].check);
        assert_eq!(*resolver.asked.lock().unwrap(), vec![("Role Description".to_string(), 49, vec![48])]);
        // A label that only agrees with a control as a page's own label does, with a number that has nothing in common with it, is put to the
        // resolver as well; when it names none, the number stands and nothing is refused.
        let written = vec![
            raw(r#"{"kind":"click","target":52,"label":"Add"}"#),
            raw(r#"{"kind":"click","target":49,"label":"Role Description of the job"}"#),
            raw(r#"{"kind":"type","text":"Developed systems"}"#),
        ];
        let resolver = Picks::of(None);
        let (valid, dropped) = check_actions(1, written, &vp, 30, &[], Some(&page), &resolver);
        assert_eq!(valid.len(), 3, "{dropped:?}");
        assert_eq!(valid[1].target.as_ref().map(|t| t.id), Some(49));
        assert_eq!(*resolver.asked.lock().unwrap(), vec![("Role Description of the job".to_string(), 49, vec![48])]);
        // A label that words its control loosely, one that is the control's words, and one that no control of the map has put nothing to it.
        let written = vec![
            raw(r#"{"kind":"click","target":53,"label":"the search box"}"#),
            raw(r#"{"kind":"click","target":49,"label":"Add Another"}"#),
            raw(r#"{"kind":"click","target":49,"label":"Something else entirely"}"#),
            raw(r#"{"kind":"click","target":49}"#),
        ];
        let resolver = Picks::of(Some(48));
        let (valid, dropped) = check_actions(1, written, &vp, 30, &[], Some(&page), &resolver);
        assert_eq!(valid.len(), 4, "{dropped:?}");
        assert!(resolver.asked.lock().unwrap().is_empty(), "{:?}", resolver.asked.lock().unwrap());
        // The click at the logo ("onto") that was meant for the chip "• ONTO Website" two lines below it took the run to the careers page:
        // the chip has the label's very words, and it is put to the resolver, which names it.
        let page = PageMap { nodes: vec![node(89, "seen", "onto", 10.0), node(90, "seen", "ion, Rudolph Technologies, or Nanometrics?*", 60.0), node(91, "seen", "• ONTO Website", 120.0)] };
        let resolver = Picks::of(Some(91));
        let (valid, dropped) = check_actions(1, vec![raw(r#"{"kind":"click","target":89,"label":"• ONTO Website"}"#)], &vp, 30, &[], Some(&page), &resolver);
        assert!(dropped.is_empty() && valid[0].target.as_ref().map(|t| t.id) == Some(91), "{dropped:?}");
        let (valid, dropped) = check_actions(1, vec![raw(r#"{"kind":"click","target":91,"label":"ONTO Website"}"#)], &vp, 30, &[], Some(&page), &resolver);
        assert_eq!(valid.len(), 1, "{dropped:?}");
        assert_eq!(resolver.asked.lock().unwrap().len(), 1, "the control the number names has the label's words: nobody is asked");
        // Several controls with the label's very words: they are all put to the resolver, and when it names none the number stands.
        let page = PageMap { nodes: vec![node(1, "button", "Back", 10.0), node(2, "radio", "Yes", 60.0), node(3, "radio", "Yes", 120.0)] };
        let resolver = Picks::of(None);
        let (valid, dropped) = check_actions(1, vec![raw(r#"{"kind":"click","target":1,"label":"Yes"}"#)], &vp, 30, &[], Some(&page), &resolver);
        assert_eq!(valid.len(), 1, "{dropped:?}");
        assert_eq!(*resolver.asked.lock().unwrap(), vec![("Yes".to_string(), 1, vec![2, 3])]);
    }

    #[test]
    fn typing_into_a_control_the_map_cannot_read_gets_a_check_of_its_own_unless_it_has_one_or_is_a_secret() {
        use crate::page::{PageMap, PageNode};
        let vp = Viewport { width: 800, height: 600, page_width: 800.0, page_height: 900.0, ..Default::default() };
        let node = |id: u32, role: &str, name: &str, depth: u32, opaque: bool| PageNode { id, role: role.into(), name: name.into(), depth, opaque, x: 100.0, y: 10.0 * id as f64, w: 20.0, h: 10.0, ..Default::default() };
        let page = PageMap {
            nodes: vec![
                node(1, "group", "From", 0, false),
                node(2, "clickable", "", 1, true),
                node(3, "clickable", "", 1, true),
                node(4, "textbox", "Role Description", 0, false),
            ],
        };
        let written = vec![
            raw(r#"{"kind":"click","target":2,"label":null}"#),
            raw(r#"{"kind":"type","text":" 01 "}"#),
            raw(r#"{"kind":"click","target":3}"#),
            raw(r#"{"kind":"key","keys":"Control+a"}"#),
            raw(r#"{"kind":"type","text":"2022"}"#),
            raw(r#"{"kind":"type","text":"1999","check":"[3] value=\"1999\""}"#),
            raw(r#"{"kind":"click","target":4}"#),
            raw(r#"{"kind":"type","text":"Built things"}"#),
        ];
        let (mut valid, dropped) = check_actions(1, written, &vp, 30, &[], Some(&page), &NoResolver);
        assert!(dropped.is_empty(), "{dropped:?}");
        check_typing_into_unreadable(&mut valid, &page);
        // The typing after each unreadable control is to show there, said by place within the group;
        // one the model checked keeps its own, and typing into a box the map reads is left to the map.
        assert_eq!(valid[1].check, "[clickable \"\" in \"From\" #1] value=\"01\"");
        assert_eq!(valid[4].check, "[clickable \"\" in \"From\" #2] value=\"2022\"");
        assert_eq!(valid[5].check, "[clickable \"\" in \"From\" #2] value=\"1999\"");
        // Typing into a box the map reads is checked by the map: the box holds what was typed.
        assert_eq!(valid[7].check, "[textbox \"Role Description\"] value~=\"Built things\"");
        // A secret is never put on the screen for a check to read.
        let mut secret = vec![Action::new("a", Kind::Click { x: 1.0, y: 1.0, modifiers: String::new() }), Action::new("b", Kind::Type { text: "hunter2".into(), secret: true, vault: None })];
        secret[0].target = valid[0].target.clone();
        check_typing_into_unreadable(&mut secret, &page);
        assert_eq!(secret[1].check, "");
    }

    #[test]
    fn pages_to_read_out_of_sight_are_whole_addresses_and_few() {
        let vp = Viewport { width: 800, height: 600, page_width: 800.0, page_height: 600.0, ..Default::default() };
        let page = crate::page::PageMap::default();
        let written = vec![
            raw(r#"{"kind":"read_pages","urls":[" https://a.example/one ","https://b.example/two","https://a.example/one"]}"#),
            raw(r#"{"kind":"read_pages","urls":["b.example/two"]}"#),
            raw(r#"{"kind":"read_pages","urls":[]}"#),
            raw(r#"{"kind":"read_pages","urls":["https://1.example/","https://2.example/","https://3.example/","https://4.example/","https://5.example/","https://6.example/"]}"#),
        ];
        let (valid, dropped) = check_actions(1, written, &vp, 30, &[], Some(&page), &NoResolver);
        assert_eq!(valid.len(), 1);
        // Each address once, trimmed, in the order given.
        assert_eq!(valid[0].kind, Kind::ReadPages { urls: vec!["https://a.example/one".into(), "https://b.example/two".into()] });
        assert_eq!(dropped.len(), 3, "{dropped:?}");
        assert!(dropped[0].contains("not a web address"), "{}", dropped[0]);
        assert!(dropped[1].contains("no page to read"), "{}", dropped[1]);
        assert!(dropped[2].contains("more than 5 pages"), "{}", dropped[2]);
        // Only the map's modes are offered it.
        assert!(reply_schema(false, true, true, false, &Vault::default()).to_string().contains("read_pages"));
        assert!(!reply_schema(true, true, false, false, &Vault::default()).to_string().contains("read_pages"));
    }

    #[test]
    fn a_search_and_a_document_are_actions_in_every_mode() {
        let vp = Viewport { width: 800, height: 600, page_width: 800.0, page_height: 600.0, ..Default::default() };
        let page = crate::page::PageMap::default();
        let written = vec![
            raw(r#"{"kind":"search","query":"  four supply   deals 2023 "}"#),
            raw(r#"{"kind":"search","query":"   "}"#),
            raw(r#"{"kind":"read_document","url":"https://a.example/report.pdf"}"#),
            raw(r#"{"kind":"read_document","url":"a.example/report.pdf"}"#),
        ];
        let (valid, dropped) = check_actions(1, written, &vp, 30, &[], Some(&page), &NoResolver);
        assert_eq!(valid.iter().map(|a| a.kind.clone()).collect::<Vec<_>>(), vec![Kind::Search { query: "four supply deals 2023".into() }, Kind::ReadDocument { url: "https://a.example/report.pdf".into() }]);
        assert_eq!(dropped.len(), 2, "{dropped:?}");
        assert!(dropped[0].contains("nothing to search for") && dropped[1].contains("not a web address"), "{dropped:?}");
        for schema in [reply_schema(true, true, false, false, &Vault::default()), reply_schema(false, true, true, false, &Vault::default())] {
            let text = schema.to_string();
            assert!(text.contains("\"search\"") && text.contains("read_document"), "offered in every mode");
        }
    }

    #[test]
    fn the_reply_is_read_past_leading_text_and_the_schema_keeps_its_order() {
        let reply = parse_reply("Sure. {\"status\":\"working\",\"message\":\"\",\"actions\":[{\"kind\":\"wait\",\"ms\":100}]}").unwrap();
        assert_eq!(reply.status, Status::Working);
        assert_eq!(reply.actions[0].kind, "wait");
        assert!(parse_reply("").is_err());
        let reply = parse_reply("{\"status\":\"done\",\"message\":\"\",\"proof\":\"the row shows 9 to 5\",\"answer\":\"Weekdays: 9 to 5\",\"source\":[{\"node\":85,\"text\":\"9:00 to 17:00\"}],\"learned\":[\"The table is at /visit/hours.html\"],\"actions\":[]}").unwrap();
        assert_eq!(reply.proof.as_deref(), Some("the row shows 9 to 5"));
        assert_eq!(reply.answer.as_deref(), Some("Weekdays: 9 to 5"));
        assert_eq!(reply.source.as_deref(), Some(&[RawSource { node: Some(85), text: "9:00 to 17:00".into() }][..]));
        assert_eq!(reply.learned.as_deref(), Some(&["The table is at /visit/hours.html".to_string()][..]));
        let schema = reply_schema(true, true, false, false, &Vault::default()).to_string();
        assert!(schema.find("\"observation\"").unwrap() < schema.find("\"actions\"").unwrap());
        assert!(schema.contains("\"proof\""));
        assert!(schema.contains("\"answer\""));
        assert!(schema.contains("\"source\"") && schema.contains("\"node\""));
        assert!(schema.contains("\"learned\""));
        assert!(schema.contains("\"choose\""));
        assert!(schema.contains("\"survey\""));
        assert!(schema.contains("\"needs_person\""));
        let plain = reply_schema(false, false, false, false, &Vault::default()).to_string();
        assert!(!plain.contains("\"check\"") && !plain.contains("\"fields\""));
        let dom = reply_schema(true, true, true, false, &Vault::default()).to_string();
        assert!(dom.contains("\"target\"") && dom.contains("\"read\"") && dom.contains("\"to\"") && !dom.contains("\"survey\"") && !dom.contains("\"screen\""), "{dom}");
        // A click's shape in DOM mode has no point; in hybrid mode it may have one instead of a target.
        assert!(!dom.contains("\"x\":{\"anyOf\":[{\"type\":\"null\"},{\"type\":\"number\"}]}"), "{dom}");
        let hybrid = reply_schema(true, true, true, true, &Vault::default()).to_string();
        assert!(hybrid.contains("\"target\":{\"anyOf\":[{\"type\":\"null\"},{\"type\":\"integer\"}]}") && hybrid.contains("\"x\":{\"anyOf\":[{\"type\":\"null\"},{\"type\":\"number\"}]}"), "{hybrid}");
    }

    /// What in a schema some provider's strict mode refuses, by where it is: OpenAI's wants every object closed and every
    /// property required; Anthropic's refuses an `enum` on a list of types, and keywords outside the few used here.
    fn unportable(schema: &Value, at: &str, problems: &mut Vec<String>) {
        let Some(node) = schema.as_object() else {
            problems.push(format!("{at}: not a schema"));
            return;
        };
        for key in node.keys() {
            if !["type", "enum", "anyOf", "properties", "required", "additionalProperties", "items"].contains(&key.as_str()) {
                problems.push(format!("{at}: the keyword \"{key}\""));
            }
        }
        if node.get("type").is_some_and(|kind| !kind.is_string()) {
            problems.push(format!("{at}: a list of types (null goes through anyOf)"));
        }
        if let Some(values) = node.get("enum") {
            let strings = values.as_array().is_some_and(|values| values.iter().all(Value::is_string));
            if node.get("type").and_then(Value::as_str) != Some("string") || !strings {
                problems.push(format!("{at}: an enum that is not of strings on the type string"));
            }
        }
        if node.get("type").and_then(Value::as_str) == Some("object") {
            let required: Vec<&str> = node.get("required").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
            let properties = node.get("properties").and_then(Value::as_object);
            if node.get("additionalProperties") != Some(&Value::Bool(false)) {
                problems.push(format!("{at}: an object not closed"));
            }
            if properties.is_none_or(|properties| properties.len() != required.len() || properties.keys().any(|name| !required.contains(&name.as_str()))) {
                problems.push(format!("{at}: a property not required"));
            }
        }
        for (name, inner) in node.get("properties").and_then(Value::as_object).into_iter().flatten() {
            unportable(inner, &format!("{at}.{name}"), problems);
        }
        if let Some(items) = node.get("items") {
            unportable(items, &format!("{at}[]"), problems);
        }
        for (index, member) in node.get("anyOf").and_then(Value::as_array).into_iter().flatten().enumerate() {
            unportable(member, &format!("{at}|{index}"), problems);
        }
    }

    /// The reply schema goes to whatever model drives, through each provider's strict mode. A field written as
    /// `["string", "null"]` with an enum is taken by one provider and refused by another at a run's first step.
    #[test]
    fn every_reply_schema_is_one_every_provider_takes() {
        // A vault with every part that adds to the reply: a detail typed by key, an answer to recall, the mail's code, a
        // saved sign-in.
        let full = Vault {
            fields: vec![
                crate::vault::Field::new("national_id", "National ID number", "", crate::vault::Policy::Ask, true),
                crate::vault::Field::new(crate::vault::MAIL_CODE_KEY, "The code from the e-mail", "", crate::vault::Policy::Fill, true),
            ],
            answers: vec![crate::vault::Answer { id: "why".into(), title: "Why".into(), text: "Because.".into() }],
            logins: vec![crate::vault::Login { key: "login_1".into(), host: "shop.example".into(), user: "jane".into(), policy: crate::vault::Policy::Fill }],
            ..Default::default()
        };
        for flags in 0..128u32 {
            let on = |bit: u32| flags & (1 << bit) != 0;
            let vault = if on(5) { full.clone() } else { Vault::default() };
            let mut problems = Vec::new();
            unportable(&reply_schema_with(on(0), on(1), on(2), on(3), &vault, on(4), on(6)), "reply", &mut problems);
            assert!(problems.is_empty(), "flags {flags:07b}: {problems:#?}");
        }
        // A task with no milestones is asked nothing of them.
        assert!(!reply_schema_for(true, true, true, true, &full, true).to_string().contains("\"milestone\""));
        assert!(reply_schema_with(true, true, true, true, &full, true, true).to_string().contains("\"milestone\""));
        let mut problems = Vec::new();
        unportable(&crate::history::summary::schema(), "summary", &mut problems);
        assert!(problems.is_empty(), "{problems:#?}");
    }

    #[test]
    fn what_a_secret_typed_is_never_put_in_a_check_and_typing_the_map_can_answer_for_is_checked() {
        use crate::page::{PageMap, PageNode};
        let vp = Viewport { width: 800, height: 600, page_width: 800.0, page_height: 900.0, ..Default::default() };
        let node = |id: u32, role: &str, name: &str, kind: &str| PageNode { id, role: role.into(), name: name.into(), kind: kind.into(), x: 100.0, y: 10.0 * id as f64, w: 20.0, h: 10.0, ..Default::default() };
        let page = PageMap {
            nodes: vec![
                node(1, "textbox", "Email Address", ""),
                node(2, "textbox", "Password", "password"),
                node(3, "textbox", "Verify", "password"),
                node(4, "button", "Create Account", ""),
                node(5, "clickable", "", ""),
            ],
        };
        let written = vec![
            raw(r#"{"kind":"click","target":1}"#),
            raw(r#"{"kind":"type","text":"a@b.test"}"#),
            raw(r#"{"kind":"click","target":2}"#),
            raw(r#"{"kind":"type","text":"Hunter2!","secret":true,"check":"[2] value=\"Hunter2!\""}"#),
            raw(r#"{"kind":"click","target":3}"#),
            // Not marked secret, but into a password box.
            raw(r#"{"kind":"type","text":"Hunter2!","check":"[3] value=\"Hunter2!\""}"#),
            raw(r#"{"kind":"click","target":5}"#),
            raw(r#"{"kind":"type","text":"01"}"#),
            raw(r#"{"kind":"type","text":"already","check":"the model's own words"}"#),
            raw(r#"{"kind":"click","target":4}"#),
            raw(r#"{"kind":"type","text":"into a button"}"#),
        ];
        let (valid, dropped) = check_actions(1, written, &vp, 30, &[], Some(&page), &NoResolver);
        assert!(dropped.is_empty(), "{dropped:?}");
        let checks: Vec<&str> = valid.iter().map(|a| a.check.as_str()).collect();
        assert_eq!(checks[1], "[textbox \"Email Address\"] value~=\"a@b.test\"");
        assert_eq!((checks[3], checks[5]), ("", ""), "{checks:?}");
        assert_eq!(checks[7], "[clickable \"\"] value~=\"01\"");
        assert_eq!(checks[8], "the model's own words");
        assert_eq!(checks[10], "", "a button holds no typed value");
        assert!(checks.iter().all(|check| !check.contains("Hunter2")), "a secret typed is kept out of the checks");
    }

    #[test]
    fn a_skill_action_is_in_the_schema_only_for_a_run_that_was_given_skills() {
        let vault = Vault::default();
        let without = reply_schema_with(true, true, true, true, &vault, true, true).to_string();
        let with = reply_schema_full(true, true, true, true, &vault, true, true, true).to_string();
        assert!(!without.contains("\"skill\"") && with.contains("\"skill\""), "{with}");
        // A run with no skills is asked for the same reply as before.
        assert_eq!(without, reply_schema_full(true, true, true, true, &vault, true, true, false).to_string());
    }
}
