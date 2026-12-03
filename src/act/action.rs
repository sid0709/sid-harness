//! What the model may ask the browser to do, and how actions group into batches that run
//! without the model looking in between.
//!
//! An action serializes flat, as `{"id": ..., "kind": "click", "x": ..., "y": ...}`, the shape
//! Sid's extension protocol uses. Fields the browser never needs (what the model called the
//! control, what the click commits, what the screen should show after) stay on the harness.

use serde::{Deserialize, Serialize};

use crate::task::Irreversible;

/// One thing for the browser to do, at one point of the page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Action {
    /// Given by the harness as the plan is taken, as `s<step>a<n>`; the model does not name it.
    #[serde(default)]
    pub id: String,
    #[serde(flatten)]
    pub kind: Kind,
    /// The scroll position (screenshot pixels) the page must be at before the action, because
    /// its point was measured on that screen of a survey. `None` means the current position.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scroll_to: Option<f64>,
    /// The page's height when the point was measured, so the browser can tell the page changed
    /// shape since and refuse rather than act at a point that moved. 0 when unknown.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub page_height: f64,
    /// The survey screen (from 1) the action belongs to, so the browser can take a photo when
    /// the last action of a zone is done. 0 when the plan was made from one screen.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub zone: u32,
    /// What the model called the control at the point, in the page's words. Read from the
    /// model's reply; never sent to the browser. The point is checked against it before the
    /// action goes out.
    #[serde(default, skip_serializing)]
    pub label: String,
    /// What the model said this click does beyond the click. Never sent to the browser.
    #[serde(default, skip_serializing)]
    pub commit: Commit,
    /// What the screen should show once this action has run, in the model's words. A batch
    /// ends here and the screen is checked against it. Empty means no check.
    #[serde(default, skip_serializing)]
    pub check: String,
    /// The node of the page map the action acts on, in DOM mode: the browser measures it again
    /// just before acting and finds it anew by role and name when its number has gone stale.
    /// The point is then only a hint of where it was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<Target>,
    /// Set by the harness on every action of a batch but the first: when the page changed its
    /// structure under the action before (a section added, a field shown or hidden, a list
    /// opened), the browser stops there and reports the rest as held, since the controls they
    /// name may be redrawn or gone. The harness finds them again on a fresh look and sends them on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hold_on_change: bool,
    /// Set by the harness when it sends a click that commits (goes on to the next step, sends, makes an account):
    /// the browser gives the page time to start answering before it waits for it, so that the look that follows
    /// shows the page the click led to and not the one it left.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub commits: bool,
    /// A click named by what the model called its control and no number, for a control the map
    /// of the look does not hold yet (the option of a list the click before it opens). It is
    /// bound to a node on the look it runs on (`anchor.rs`); never sent to the browser.
    #[serde(default, skip_serializing)]
    pub deferred: bool,
    /// For a choose: the kind of the control the nearest action before it took hold of
    /// (`PageNode::sig`), for what the run learns of that kind (`recipes.rs`). Never sent.
    #[serde(default, skip_serializing)]
    pub recipe_sig: String,
    /// For a click named by words: the part of the page the model said the control is in ("Work
    /// Experience 2"), as the map names it. A control that is in that part is the one meant, and
    /// one that is not there yet is waited for. Never sent.
    #[serde(default, skip_serializing)]
    pub within: String,
}

/// A node of the page map named by an action: its number on the map the model was shown, and
/// what that map said it was, for finding it again on a page that was redrawn since.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub id: u32,
    pub role: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub frame: u32,
    /// The labelled part of the page the node sits in, when the page has twins of it (a checkbox
    /// in each of three jobs): what finds it again by more than its role and name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub section: String,
    /// Its place among its twins in that section, from 1; 0 when it has none there.
    #[serde(default, skip_serializing_if = "is_zero_u32")]
    pub nth: u32,
}

impl Target {
    /// What names the node across two maps, which number it differently: its role, name, section
    /// and place. Two targets with the same identity are the same control of the page.
    pub fn identity(&self) -> String {
        format!("{} {:?} {} #{}", self.role, self.name, self.section, self.nth)
    }

    /// The node as the model is told it, for a note: `checkbox "I currently work here" in "Work Experience 2"`.
    pub fn describe(&self) -> String {
        let mut text = if self.name.is_empty() { self.role.clone() } else { format!("{} {:?}", self.role, self.name) };
        if !self.section.is_empty() {
            text.push_str(&format!(" in {:?}", self.section));
        }
        if self.nth > 0 {
            text.push_str(&format!(" #{}", self.nth));
        }
        text
    }
}

impl Action {
    /// An action with no survey placement and nothing said about it.
    pub fn new(id: impl Into<String>, kind: Kind) -> Self {
        Action {
            id: id.into(),
            kind,
            scroll_to: None,
            page_height: 0.0,
            zone: 0,
            label: String::new(),
            commit: Commit::None,
            check: String::new(),
            target: None,
            hold_on_change: false,
            commits: false,
            deferred: false,
            recipe_sig: String::new(),
            within: String::new(),
        }
    }

    /// The point the action acts at, when it has one.
    pub fn point(&self) -> Option<Point> {
        self.kind.point()
    }
}

/// A point of the page, in screenshot pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// The kinds of action, with what each needs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Kind {
    /// A click at the point, with the `modifiers` held meanwhile (`Shift`, `Meta+Shift`; empty
    /// for none), as every pointing kind below.
    Click {
        x: f64,
        y: f64,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        modifiers: String,
    },
    DoubleClick {
        x: f64,
        y: f64,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        modifiers: String,
    },
    TripleClick {
        x: f64,
        y: f64,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        modifiers: String,
    },
    RightClick {
        x: f64,
        y: f64,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        modifiers: String,
    },
    Hover {
        x: f64,
        y: f64,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        modifiers: String,
    },
    /// The mouse button goes down at the first point of `path`, moves through the rest, and
    /// comes up at the last: moving a slider or a card, sweeping over text, drawing a stroke.
    Drag {
        path: Vec<Point>,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        modifiers: String,
    },
    /// Typed into the focused control.
    Type {
        text: String,
        /// A password or a code: the value never appears in a log.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        secret: bool,
        /// The key of one of the person's vault entries, typed instead of `text`: the harness
        /// never holds the value. The runner puts it in at the last moment, on the way to the
        /// browser, and the browser gets the text as it would any other.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        vault: Option<String>,
    },
    /// One key or chord (`Enter`, `Control+a`, `ArrowDown`), or several separated by spaces.
    Key { keys: String },
    /// Scroll by `dx`, `dy` screenshot pixels (positive goes right and down): with `node`, the part of the page that
    /// holds that node (a list beside a map, a panel, or the page); else with the wheel at the point when one is given;
    /// else the page's own scrolling part, which the browser finds (the page, or the pane an app scrolls in, never
    /// what lies under the middle of the screen). Or, with `to`, straight to that height of the page (CSS pixels from
    /// its top), as DOM mode asks; with `node` too, the node is brought into view in whatever part holds it, and the
    /// height is for a node the browser cannot find again. The browser says what scrolled, and by how much.
    Scroll {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        x: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        y: Option<f64>,
        #[serde(default)]
        dx: f64,
        #[serde(default)]
        dy: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<f64>,
        /// The node of the map the scroll is about. Kept here, not in `Action::target`, which the gates find again and
        /// refuse on (`llm/model.rs`): a scroll is never refused for the node's twins.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        node: Option<Target>,
    },
    /// Click the control at the point and answer the file picker with a file of the task's.
    Upload {
        x: f64,
        y: f64,
        /// The resource to upload, by its id in the task. Empty lets the harness choose.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        resource: String,
        /// Set by the harness once the resource is chosen; what the browser hands the page.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        file_name: String,
    },
    Wait { ms: u64 },
    /// Go to an address: another site, or another page of this one, when no link leads there.
    Navigate { url: String },
    /// Choose an option of the focused control by its text, whatever kind of list it is: a native
    /// dropdown (set, since its menu is the system's own), a list the page draws, a button that opens
    /// one, a field to type in that filters or searches one. The browser does what a person would,
    /// the cheapest and least harmful first, and reads back what the control shows. `hint` is what
    /// the run has learned of this kind of control (`recipes.rs`): `enter` says a search is run by
    /// pressing Enter in it.
    Choose {
        option: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        hint: String,
    },
    /// Go back to the page before this one.
    Back,
    /// The whole text of the target node, for a map that cut it short: the browser answers
    /// with it in the action's result.
    Read,
    /// Open these pages out of sight, all at once, map each, and close them: their maps come
    /// with the next look, below the page in view, which stays as it is.
    ReadPages { urls: Vec<String> },
    /// Ask the web search (the runner's, not a search engine's page) for a query: what the pages
    /// say of it and the pages themselves come in the action's result. The page in view stays as
    /// it is.
    Search { query: String },
    /// Fetch a document (a PDF, a page that will not render) out of sight and read it as text: the
    /// text comes with the next look, below the page in view, as a page read out of sight does.
    ReadDocument { url: String },
    /// Not sent to the browser: the model asks for the next look to be a survey of the whole page.
    Survey,
    /// Not sent to the browser: the model asks for the rest of its kept plan to run as planned.
    Resume,
    /// Not sent to the browser: the model asks to read one of the person's saved answers, by its
    /// id; the text comes with its next look.
    Recall { key: String },
    /// Not sent to the browser: the model asks to read one of the skills the person turned on, by its name (`skill.rs`); the text
    /// comes with its next look.
    Skill { name: String },
    /// Go to another tab of the run, by its number in the list of tabs (`Observation::tabs`). The tab
    /// left stays open as it is. The actions after this one were planned for the page left, so a plan
    /// ends at it. Carried out by the runner's desk, not by a page.
    SwitchTab { tab: u32 },
    /// Open a tab of the run's own at an address, as a page of the run opens one: the run goes into it, and
    /// the tab it was in waits; with `background` the tab loads while the run stays where it is. A plan
    /// ends at it. Carried out by the runner's desk, not by a page.
    NewTab {
        url: String,
        #[serde(default, skip_serializing_if = "is_false")]
        background: bool,
    },
    /// Close a tab of the run (the tab the run is in when none is named). The run goes back to the tab it
    /// came from, which is looked at afresh. Whether to close one is the task's word: the person may ask for
    /// it ("close this tab"). A plan ends at it.
    CloseTab {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tab: Option<u32>,
    },
    /// Let go of a tab: it stays open for the person, nobody drives it, and the run does not mean to
    /// come back to it (the page that opened the tab the run is in, when the new tab replaces it). A
    /// plan ends at it.
    ParkTab { tab: u32 },
    /// Take the code, or the link, that the site the run is on just sent to the person's e-mail, from their connected mail:
    /// the runner reads the mail, never the model. A code is kept as the vault detail `mail_code`, which the model types by
    /// its key; a link of the same site is opened in the tab. Carried out by the runner; a plan ends at it, since it reads
    /// what the click before it had sent.
    MailCode { want: Want },
}

/// What a `mail_code` action takes from the e-mail a site sent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Want {
    #[default]
    Code,
    Link,
}

impl Kind {
    /// The point the action acts at, when it has one. A scroll's point is where the wheel
    /// turns, not a target, so it is not one.
    pub fn point(&self) -> Option<Point> {
        match self {
            Kind::Click { x, y, .. }
            | Kind::DoubleClick { x, y, .. }
            | Kind::TripleClick { x, y, .. }
            | Kind::RightClick { x, y, .. }
            | Kind::Hover { x, y, .. }
            | Kind::Upload { x, y, .. } => Some(Point { x: *x, y: *y }),
            // A drag's point is where it takes hold.
            Kind::Drag { path, .. } => path.first().copied(),
            _ => None,
        }
    }

    /// Moves the point of an action that acts at one: a click, a hover, an upload. Not a drag or a
    /// scroll, whose points are not where it acts.
    pub fn set_point(&mut self, to: Point) {
        match self {
            Kind::Click { x, y, .. } | Kind::DoubleClick { x, y, .. } | Kind::TripleClick { x, y, .. } | Kind::RightClick { x, y, .. } | Kind::Hover { x, y, .. } | Kind::Upload { x, y, .. } => {
                *x = to.x;
                *y = to.y;
            }
            _ => {}
        }
    }

    /// Whether the browser carries this action out. The rest are requests to the harness.
    pub fn is_for_browser(&self) -> bool {
        !matches!(self, Kind::Survey | Kind::Resume | Kind::Recall { .. } | Kind::Skill { .. })
    }

    /// Whether the action is about the run's tabs rather than a page: the runner's desk carries it
    /// out, and a plan ends at it, since what comes after was planned for the page the run is leaving.
    pub fn is_tab(&self) -> bool {
        matches!(self, Kind::SwitchTab { .. } | Kind::NewTab { .. } | Kind::CloseTab { .. } | Kind::ParkTab { .. })
    }

    /// Whether the action takes a code or a link from the person's mail (`MailCode`): the runner carries it out after the
    /// actions before it in the batch, and a plan ends at it.
    pub fn is_mail(&self) -> bool {
        matches!(self, Kind::MailCode { .. })
    }

    /// Whether the browser itself shows that the action did what it was for, so that a plan which goes on after it
    /// needs no check from the model: a scroll is measured (the browser says where the page ended up, and fails if it
    /// would not move), a wait is a wait, an upload reads back what the file control holds, a choose what the control
    /// shows. A click, typing and a key say nothing of the page: the page map or the model is asked about them. A read
    /// is for the model to read, so a plan does not go on past it.
    pub fn proves_itself(&self) -> bool {
        matches!(self, Kind::Scroll { .. } | Kind::Wait { .. } | Kind::Upload { .. } | Kind::Choose { .. })
    }

    /// Whether the proof of this kind is something the browser reads back and can fail to (`ActionResult::proved`),
    /// where the rest are proved by what they are.
    pub fn needs_proof(&self) -> bool {
        matches!(self, Kind::Upload { .. } | Kind::Choose { .. })
    }
}

/// Whether a batch needs no check of the model's to be followed by the rest of the plan: each of its actions is
/// proved by the browser (`Kind::proves_itself`), or is the click that opens the list the choose after it picks in
/// (a list that did not open fails the choose).
pub fn batch_proves_itself(actions: &[Action]) -> bool {
    !actions.is_empty()
        && actions.iter().enumerate().all(|(at, action)| {
            action.kind.proves_itself()
                || (matches!(action.kind, Kind::Click { .. }) && action.commit == Commit::None && actions.get(at + 1).is_some_and(|next| matches!(next.kind, Kind::Choose { .. })))
        })
}

/// What a click does beyond the click, in the model's judgment of the screen. The kinds that
/// commit something beyond the page are the gate's to let out, as the person allows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Commit {
    /// An ordinary click.
    #[default]
    None,
    /// Goes on to another page or step of the same task.
    Next,
    /// Sends or submits to someone: an application, a message, an order.
    Send,
    Pay,
    /// Publishes where others see it.
    Post,
    Delete,
    CreateAccount,
    /// Ticks or presses what agrees, certifies, consents or signs in the person's name.
    Attest,
}

impl Commit {
    /// The kind of action that cannot be taken back the click is, when it is one.
    pub fn irreversible(self) -> Option<Irreversible> {
        match self {
            Commit::Send => Some(Irreversible::Send),
            Commit::Pay => Some(Irreversible::Pay),
            Commit::Post => Some(Irreversible::Post),
            Commit::Delete => Some(Irreversible::Delete),
            Commit::CreateAccount => Some(Irreversible::CreateAccount),
            Commit::Attest => Some(Irreversible::Attest),
            Commit::None | Commit::Next => None,
        }
    }
}

/// Gives the actions without a point (typing, keys, scrolls, waits) the zone of the action before
/// them, and the ones before the first point the first zone, so a zone's photo is taken once its
/// typing is done too. Changes nothing when no action has a zone.
pub fn inherit_zones(actions: &mut [Action]) {
    let Some(first) = actions.iter().map(|a| a.zone).find(|zone| *zone > 0) else { return };
    let mut current = first;
    for action in actions {
        if action.zone > 0 {
            current = action.zone;
        } else {
            action.zone = current;
        }
    }
}

/// A run of actions the browser carries out without the model looking in between, and what the
/// screen should show when it is done.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Batch {
    pub actions: Vec<Action>,
    /// The model's own words for the expected screen; empty means the model asked to look first.
    pub expect: String,
    /// The plan goes on after this batch at the next look, with no check in between, whatever its
    /// `expect` says: it was cut before a click that names its control by words, for a control the
    /// actions before it are to bring.
    pub go_on: bool,
}

/// Cuts a plan into batches. A batch ends at an action the model put a check on, after `limit`
/// actions when it did not (0 for no limit), and always before and after a scroll so the
/// coordinates of what follows stay valid. With `at_uploads`, a batch also ends after an upload,
/// so the screen is verified before the page moves.
///
/// A click that commits (sends, pays, posts, deletes, makes an account, or goes on to the next
/// step) is a batch of its own: it goes out only after the screen was checked against what
/// came before it, and what follows it is for the page it leaves behind. A recorded run typed a
/// code into eight boxes and pressed Submit in the same batch, so the click went out with a
/// code that was not all in.
pub fn split_plan(actions: Vec<Action>, limit: usize, at_uploads: bool) -> Vec<Batch> {
    let mut out = Vec::new();
    let mut current: Vec<Action> = Vec::new();
    let flush = |current: &mut Vec<Action>, out: &mut Vec<Batch>, expect: &str| {
        if current.is_empty() {
            return;
        }
        out.push(Batch {
            actions: std::mem::take(current),
            expect: expect.to_string(),
            ..Default::default()
        });
    };
    for action in actions {
        let is_scroll = matches!(action.kind, Kind::Scroll { .. });
        if is_scroll && let Some(last) = current.last() {
            let expect = last.check.clone();
            flush(&mut current, &mut out, &expect);
        }
        let check = action.check.clone();
        let is_upload = matches!(action.kind, Kind::Upload { .. });
        let is_tab = action.kind.is_tab() || action.kind.is_mail();
        let commits = action.commit != Commit::None;
        if commits && let Some(last) = current.last() {
            let expect = last.check.clone();
            flush(&mut current, &mut out, &expect);
        }
        current.push(action);
        // A tab action is the last of its batch: what comes after is for another page.
        if (is_upload && at_uploads) || commits || is_tab {
            flush(&mut current, &mut out, &check);
            continue;
        }
        if !check.is_empty() || (limit > 0 && current.len() == limit) {
            flush(&mut current, &mut out, &check);
            continue;
        }
        if is_scroll {
            flush(&mut current, &mut out, &check);
        }
    }
    flush(&mut current, &mut out, "");
    out
}

/// How many fields a plan must fill on one screen before they run as one batch with one check,
/// instead of a check after each.
pub const MIN_FILLS_FOR_ONE_CHECK: usize = 2;

/// How the checks of several fields filled in one batch begin once they are combined into one
/// expected screen. A check that fails with this prefix cannot say which field was wrong.
pub const COMBINED_CHECK_PREFIX: &str = "The screen shows all of the following after the last actions: ";

/// Cuts a plan into batches for a run whose screen is checked. When the actions before the first
/// scroll or upload fill at least [`MIN_FILLS_FOR_ONE_CHECK`] fields, they run as one batch with
/// one check, every check the model put on them combined; the rest of the plan is cut as
/// [`split_plan`] cuts it. Scrolling belongs on the next look after a check, not in a batch that
/// fills several fields, and neither does the click that commits: the fields are checked first.
pub fn split_plan_for_checks(mut actions: Vec<Action>, limit: usize, at_uploads: bool) -> Vec<Batch> {
    drop_opening_checks(&mut actions);
    let cut = actions.iter().position(|a| matches!(a.kind, Kind::Scroll { .. } | Kind::Upload { .. }) || a.kind.is_tab() || a.kind.is_mail() || a.commit != Commit::None).unwrap_or(actions.len());
    // A list chosen in is a field filled like a box typed in: it is read back by what it shows.
    let fills = actions[..cut].iter().filter(|a| matches!(a.kind, Kind::Type { .. } | Kind::Choose { .. })).count();
    if fills >= MIN_FILLS_FOR_ONE_CHECK {
        let expect = combined_check(&actions[..cut]);
        if !expect.is_empty() {
            let mut rest = actions;
            let first: Vec<Action> = rest.drain(..cut).collect();
            let mut out = vec![Batch { actions: first, expect, ..Default::default() }];
            if !rest.is_empty() {
                out.extend(split_plan(rest, limit, at_uploads));
            }
            return out;
        }
    }
    split_plan(actions, limit, at_uploads)
}

/// Takes the check off a click that only readies the control the next action works in: a click that
/// opens a list the next action chooses in, and a click whose check only says a box has the keyboard
/// when the next action types or presses keys there. The choice, or the typing, is the check ("no row
/// of the list is ..." when the list did not open; typing that no box takes fails, and what the box
/// then holds is checked), and a batch cut at the click costs a whole look for something that is not
/// true any more once the next action has run, so a combined check of the batch could never be met.
/// Found in recorded runs: every dropdown of an application cost two looks and two checks, one of them
/// for a list that was closed again; and a required box of a careers form was clicked six times, each
/// time with the check "the field is focused", which a focus ring moves too few pixels of the screen to
/// show: the screen "did not change", the typing after the click was dropped every time, and the run
/// ended stuck with the number it was to type in hand (`20261029-125153`).
pub fn drop_opening_checks(actions: &mut [Action]) {
    for at in 0..actions.len().saturating_sub(1) {
        if !matches!(actions[at].kind, Kind::Click { .. }) || actions[at].commit != Commit::None {
            continue;
        }
        let opens = matches!(actions[at + 1].kind, Kind::Choose { .. });
        let readies = matches!(actions[at + 1].kind, Kind::Type { .. } | Kind::Key { .. }) && is_focus_check(&actions[at].check);
        if opens || readies {
            actions[at].check.clear();
        }
    }
}

/// Whether a check says only where the keyboard is: the harness's own `focused` test. Such a check is true only until
/// the next click, or the typing that moves the keyboard on. A check in the model's own words about the keyboard is not
/// recognised here by its words: the checker is told, with every expectation, not to count a claim about the focus
/// when several things are expected together (`verify.rs`), and the prompt asks for `[n] focused` for this.
fn is_focus_check(check: &str) -> bool {
    crate::check::Check::parse(check).is_some_and(|check| check.test == crate::check::Test::Focused)
}

/// What the checker reads after a batch that fills several fields: the checks the model set on
/// them that are still true when the batch is done, in one sentence. That a click focused a box is
/// true only until the next click, or the typing that moves the keyboard on: with the eight boxes
/// of a code, a sentence that named each box as focused could never be true, and the checker said
/// so of a code that was all in.
fn combined_check(actions: &[Action]) -> String {
    let parts: Vec<&str> = actions.iter().map(|a| a.check.trim()).filter(|c| !c.is_empty() && !is_focus_check(c)).collect();
    match parts.len() {
        0 => String::new(),
        1 => parts[0].to_string(),
        _ => format!("{COMBINED_CHECK_PREFIX}{}", parts.join("; ")),
    }
}

/// The least a label may have, once its words are read, to agree with another: a label of a
/// letter or two would begin too many others.
pub const MIN_LABEL_AGREE_CHARS: usize = 3;
/// A beginning long enough to agree in the middle of a word: both the model's label and the
/// page's are cut short at a fixed length, which falls where it falls.
pub const LONG_LABEL_AGREE_CHARS: usize = 24;

/// A label as words only: lower case, with every run of anything but a letter or a digit made
/// one space, so case, spacing and punctuation (a required mark, a colon) do not count.
pub fn label_words(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    let mut space = false;
    for c in label.to_lowercase().chars() {
        if c.is_alphanumeric() {
            if space && !out.is_empty() {
                out.push(' ');
            }
            space = false;
            out.push(c);
        } else {
            space = true;
        }
    }
    out
}

/// Whether two labels name the same control: the same words, or one begins with the other's
/// words, since the model writes a long question in a few words and a page's own label is cut
/// short. Neither may be empty or too short.
pub fn labels_agree(a: &str, b: &str) -> bool {
    let (a, b) = (label_words(a), label_words(b));
    if a.len() < MIN_LABEL_AGREE_CHARS || b.len() < MIN_LABEL_AGREE_CHARS {
        return false;
    }
    a == b || begins_with_words(&a, &b) || begins_with_words(&b, &a)
}

/// Whether two labels have anything in common: a word, or one inside the other as whole words.
/// The loosest agreement there is, for telling a label that names another control altogether
/// ("Role Description" for a button called "Add Another") from one that only words the same
/// control differently ("the search box" for "Search"). A script that does not separate its
/// words (Chinese, Japanese) is compared by the text itself. Nothing to compare agrees.
pub fn labels_overlap(a: &str, b: &str) -> bool {
    let (a, b) = (label_words(a), label_words(b));
    if a.is_empty() || b.is_empty() {
        return true;
    }
    let spaced = |text: &str| text.chars().any(|c| c.is_ascii_alphabetic());
    if !spaced(&a) || !spaced(&b) {
        return a.contains(&b) || b.contains(&a);
    }
    if format!(" {a} ").contains(&format!(" {b} ")) || format!(" {b} ").contains(&format!(" {a} ")) {
        return true;
    }
    // A one-letter word ("a", "2") is in too many labels to say anything, unless it is all there is.
    let words = |text: &str| -> Vec<String> {
        let all: Vec<String> = text.split(' ').map(str::to_string).collect();
        let long: Vec<String> = all.iter().filter(|word| word.chars().count() > 1).cloned().collect();
        if long.is_empty() { all } else { long }
    };
    let (wa, wb) = (words(&a), words(&b));
    wa.iter().any(|word| wb.contains(word))
}

/// Whether the text starts with the whole words of the prefix, or with a long enough prefix
/// wherever it was cut.
fn begins_with_words(text: &str, prefix: &str) -> bool {
    text.starts_with(prefix) && (text.len() == prefix.len() || text.as_bytes()[prefix.len()] == b' ' || prefix.len() >= LONG_LABEL_AGREE_CHARS)
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}

fn is_zero_u32(v: &u32) -> bool {
    *v == 0
}

fn is_false(v: &bool) -> bool {
    !*v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn click(id: &str, check: &str) -> Action {
        let mut a = Action::new(id, Kind::Click { x: 1.0, y: 2.0, modifiers: String::new() });
        a.check = check.to_string();
        a
    }

    #[test]
    fn a_plan_splits_at_checks_scrolls_and_the_limit() {
        let scroll = Action::new("s", Kind::Scroll { x: None, y: None, dx: 0.0, dy: 500.0, to: None, node: None });
        let plan = vec![click("a", ""), click("b", "the box is ticked"), click("c", ""), scroll, click("d", ""), click("e", ""), click("f", "")];
        let batches = split_plan(plan, 2, false);
        let ids: Vec<Vec<&str>> = batches.iter().map(|b| b.actions.iter().map(|a| a.id.as_str()).collect()).collect();
        assert_eq!(ids, vec![vec!["a", "b"], vec!["c"], vec!["s"], vec!["d", "e"], vec!["f"]]);
        assert_eq!(batches[0].expect, "the box is ticked");
        assert_eq!(batches[1].expect, "");
    }

    #[test]
    fn several_fields_filled_on_one_screen_are_checked_once() {
        let typed = |id: &str, check: &str| {
            let mut a = Action::new(id, Kind::Type { text: "x".into(), secret: false, vault: None });
            a.check = check.to_string();
            a
        };
        let scroll = Action::new("s", Kind::Scroll { x: None, y: None, dx: 0.0, dy: 500.0, to: None, node: None });
        let plan = vec![click("c1", ""), typed("t1", "Name shows x"), click("c2", ""), typed("t2", "Email shows x"), scroll, click("c3", "the box is ticked")];
        let batches = split_plan_for_checks(plan, 2, true);
        let ids: Vec<Vec<&str>> = batches.iter().map(|b| b.actions.iter().map(|a| a.id.as_str()).collect()).collect();
        assert_eq!(ids, vec![vec!["c1", "t1", "c2", "t2"], vec!["s"], vec!["c3"]]);
        assert_eq!(batches[0].expect, format!("{COMBINED_CHECK_PREFIX}Name shows x; Email shows x"));
        // One field only: cut as usual, at the limit.
        assert_eq!(split_plan_for_checks(vec![click("c1", ""), typed("t1", ""), click("c2", "")], 2, true).len(), 2);
    }

    fn committing(id: &str, commit: Commit, check: &str) -> Action {
        let mut a = click(id, check);
        a.commit = commit;
        a
    }

    fn chose(id: &str, check: &str) -> Action {
        let mut a = Action::new(id, Kind::Choose { option: "No".into(), hint: String::new() });
        a.check = check.to_string();
        a
    }

    #[test]
    fn the_dropdowns_of_a_screen_run_as_one_batch_with_one_check_and_the_list_that_opens_is_not_checked() {
        // Two dropdowns, each a click that opens its list and the choice in it, then the click that goes on.
        let plan = vec![
            click("o1", "the options open"),
            chose("c1", "[33] shows No"),
            click("o2", "the options open"),
            chose("c2", "[38] shows Yes"),
            committing("go", Commit::Next, "the next step opens"),
        ];
        let batches = split_plan_for_checks(plan, 6, true);
        assert_eq!(ids_of(&batches), vec![vec!["o1", "c1", "o2", "c2"], vec!["go"]]);
        assert_eq!(batches[0].expect, format!("{COMBINED_CHECK_PREFIX}[33] shows No; [38] shows Yes"));
        // One dropdown only: still one batch, checked by what it shows and not by the list that opened.
        let one = split_plan_for_checks(vec![click("o1", "the options open"), chose("c1", "[33] shows No"), committing("go", Commit::Next, "the next step opens")], 6, true);
        assert_eq!(ids_of(&one), vec![vec!["o1", "c1"], vec!["go"]]);
        assert_eq!(one[0].expect, "[33] shows No");
    }

    fn typing(id: &str, check: &str) -> Action {
        let mut a = Action::new(id, Kind::Type { text: "x".into(), secret: true, vault: None });
        a.check = check.to_string();
        a
    }

    fn ids_of(batches: &[Batch]) -> Vec<Vec<&str>> {
        batches.iter().map(|b| b.actions.iter().map(|a| a.id.as_str()).collect()).collect()
    }

    #[test]
    fn a_click_that_commits_goes_out_in_a_batch_of_its_own_after_the_check_of_what_came_before() {
        // The recorded plan: six fields, each with its check, and the click that sends, all in one batch.
        let mut plan: Vec<Action> = (1..=6).flat_map(|n| [click(&format!("c{n}"), &format!("[box {n}] focused")), typing(&format!("t{n}"), &format!("[box {n}] value=\"x\""))]).collect();
        plan.push(committing("send", Commit::Send, "exists \"Thank you\""));
        let batches = split_plan_for_checks(plan, 6, true);
        let ids = ids_of(&batches);
        assert_eq!(ids.len(), 2, "{ids:?}");
        assert_eq!(ids[0].len(), 12);
        assert_eq!(ids[1], vec!["send"]);
        assert!(batches[0].expect.starts_with(COMBINED_CHECK_PREFIX) && !batches[0].expect.contains("Thank you"), "{}", batches[0].expect);
        assert_eq!(batches[1].expect, "exists \"Thank you\"");
    }

    #[test]
    fn every_kind_of_commit_ends_the_batch_before_it_and_after_it() {
        for commit in [Commit::Send, Commit::Pay, Commit::Post, Commit::Delete, Commit::CreateAccount, Commit::Attest, Commit::Next] {
            // Actions with no check before it: the batch that holds them has no check, so the plan stops there
            // and the model looks, rather than the click going out with them.
            let plan = vec![click("a", ""), click("b", ""), committing("go", commit, "the next page"), click("after", "")];
            let batches = split_plan(plan.clone(), 0, false);
            assert_eq!(ids_of(&batches), vec![vec!["a", "b"], vec!["go"], vec!["after"]], "{commit:?}");
            assert_eq!(batches[0].expect, "", "{commit:?}");
            assert_eq!(batches[1].expect, "the next page");
            let checked = split_plan_for_checks(plan, 0, true);
            assert_eq!(ids_of(&checked), vec![vec!["a", "b"], vec!["go"], vec!["after"]], "{commit:?}");
        }
        // An ordinary click is no commit: the plan is cut as it was.
        let plain = vec![click("a", ""), committing("go", Commit::None, ""), click("b", "ticked")];
        assert_eq!(ids_of(&split_plan(plain, 0, false)), vec![vec!["a", "go", "b"]]);
    }

    #[test]
    fn a_commit_first_in_the_plan_is_not_preceded_by_an_empty_batch_and_one_with_checked_fields_before_it_keeps_their_check() {
        let alone = vec![committing("go", Commit::Send, "sent"), click("x", "")];
        assert_eq!(ids_of(&split_plan_for_checks(alone, 6, true)), vec![vec!["go"], vec!["x"]]);
        // Two fields checked one by one, then the commit: each check ends its batch, and the commit has its own.
        let plan = vec![click("c1", ""), typing("t1", "name shows x"), typing("t2", "email shows x"), committing("go", Commit::Send, "sent")];
        let batches = split_plan(plan, 6, false);
        assert_eq!(ids_of(&batches), vec![vec!["c1", "t1"], vec!["t2"], vec!["go"]]);
        assert_eq!((batches[0].expect.as_str(), batches[1].expect.as_str(), batches[2].expect.as_str()), ("name shows x", "email shows x", "sent"));
    }

    #[test]
    fn a_combined_check_leaves_out_that_a_box_was_focused_since_the_next_click_ends_it() {
        let mut plan = Vec::new();
        for n in 1..=3 {
            plan.push(click(&format!("c{n}"), &format!("[textbox \"\" #{n}] focused")));
            plan.push(typing(&format!("t{n}"), &format!("[textbox \"\" #{n}] value=\"x\"")));
        }
        let batches = split_plan_for_checks(plan, 6, true);
        assert_eq!(batches.len(), 1);
        assert_eq!(batches[0].expect, format!("{COMBINED_CHECK_PREFIX}[textbox \"\" #1] value=\"x\"; [textbox \"\" #2] value=\"x\"; [textbox \"\" #3] value=\"x\""));
        // In the model's own words the harness does not read what a check is about: they are all kept, and the checker is told
        // not to count a claim about the keyboard when several things are expected together (`verify::look`).
        let words = vec![click("c1", "the Name box is focused"), typing("t1", "Name shows x"), click("c2", "Focus is in the Email box"), typing("t2", "Email shows x")];
        assert_eq!(split_plan_for_checks(words, 6, true)[0].expect, format!("{COMBINED_CHECK_PREFIX}the Name box is focused; Name shows x; Focus is in the Email box; Email shows x"));
        // Only focus checks: the typing after each click is its check, so nothing cuts the plan, and it goes out whole.
        let only = vec![click("c1", "[textbox \"A\"] focused"), typing("t1", ""), click("c2", "[textbox \"B\"] focused"), typing("t2", "")];
        assert_eq!(ids_of(&split_plan_for_checks(only, 6, true)), vec![vec!["c1", "t1", "c2", "t2"]]);
    }

    #[test]
    fn a_click_that_only_gives_a_box_the_keyboard_goes_out_with_the_typing_after_it() {
        // The recorded plan: one required box clicked with a check that it is focused, then the number typed.
        let plan = vec![click("c1", "[textbox \"Cellular Number\"] focused"), typing("t1", "[textbox \"Cellular Number\"] value~=\"555-0100\"")];
        let batches = split_plan_for_checks(plan, 6, true);
        assert_eq!(ids_of(&batches), vec![vec!["c1", "t1"]]);
        assert_eq!(batches[0].expect, "[textbox \"Cellular Number\"] value~=\"555-0100\"");
        // Keys go to the box the same way: what it holds is selected, then typed over.
        let keys = vec![click("c1", "[textbox \"A\"] focused"), Action::new("k1", Kind::Key { keys: "Control+a".into() }), typing("t1", "[textbox \"A\"] value=\"x\"")];
        assert_eq!(ids_of(&split_plan_for_checks(keys, 6, true)), vec![vec!["c1", "k1", "t1"]]);
        // A click whose check says something else is to happen keeps it: the plan is cut there, and the screen looked at.
        let opens = vec![click("c1", "the search panel opens"), typing("t1", "")];
        assert_eq!(ids_of(&split_plan_for_checks(opens, 6, true)), vec![vec!["c1"], vec!["t1"]]);
    }

    #[test]
    fn labels_agree_on_their_words() {
        assert!(labels_agree("First name *", "first name"));
        assert!(labels_agree("Email", "Email address"));
        assert!(!labels_agree("Email", "Emailing"));
        assert!(!labels_agree("A", "A"));
    }

    #[test]
    fn labels_overlap_when_they_share_a_word_or_one_holds_the_other() {
        assert!(labels_overlap("the search box", "Search"));
        assert!(labels_overlap("Job Title", "Job Title *"));
        assert!(labels_overlap("Continue", "Save and Continue"));
        assert!(!labels_overlap("Role Description", "Add Another"));
        // A word is a word: "Add" is not in "Address".
        assert!(!labels_overlap("Add", "Address"));
        // Nothing to compare agrees; a script with no spaces is compared by its text.
        assert!(labels_overlap("", "Anything"));
        assert!(!labels_overlap("姓名", "电话"));
        assert!(labels_overlap("姓名", "姓名（必填）"));
    }

    #[test]
    fn a_batch_the_browser_proves_needs_no_check_and_one_of_clicks_and_typing_does() {
        let click = |id: &str| Action::new(id, Kind::Click { x: 1.0, y: 2.0, modifiers: String::new() });
        let choose = |id: &str| Action::new(id, Kind::Choose { option: "Mobile".into(), hint: String::new() });
        let typed = |id: &str| Action::new(id, Kind::Type { text: "hi".into(), secret: false, vault: None });
        let scroll = Action::new("s", Kind::Scroll { x: None, y: None, dx: 0.0, dy: 0.0, to: Some(400.0), node: None });
        assert!(batch_proves_itself(&[scroll.clone()]), "a scroll is measured");
        assert!(batch_proves_itself(&[click("a"), choose("b")]), "the click that opens the list is proved by the pick in it");
        assert!(batch_proves_itself(&[click("a"), choose("b"), scroll.clone()]));
        assert!(!batch_proves_itself(&[click("a")]), "a click on its own says nothing of the page");
        assert!(!batch_proves_itself(&[typed("a"), choose("b")]), "typing is checked by the map, not proved by itself");
        let mut commit = click("c");
        commit.commit = Commit::Next;
        assert!(!batch_proves_itself(&[commit, choose("b")]), "a click that commits is never taken as the opening of a list");
        assert!(!batch_proves_itself(&[Action::new("r", Kind::Read)]), "a read is for the model to read");
        assert!(!batch_proves_itself(&[]));
        assert!(choose("b").kind.needs_proof() && !scroll.kind.needs_proof());
    }

    #[test]
    fn a_click_that_commits_is_told_to_the_browser_and_other_harness_fields_are_not() {
        let mut a = Action::new("1", Kind::Click { x: 3.0, y: 4.0, modifiers: String::new() });
        a.commits = true;
        a.commit = Commit::Next;
        assert_eq!(serde_json::to_string(&a).unwrap(), r#"{"id":"1","kind":"click","x":3.0,"y":4.0,"commits":true}"#);
    }

    #[test]
    fn an_action_serializes_flat_without_harness_fields() {
        let mut a = Action::new("1", Kind::Type { text: "hi".into(), secret: false, vault: None });
        a.label = "First name".into();
        a.check = "shows hi".into();
        let json = serde_json::to_string(&a).unwrap();
        assert_eq!(json, r#"{"id":"1","kind":"type","text":"hi"}"#);
        let back: Action = serde_json::from_str(r#"{"id":"2","kind":"click","x":3,"y":4,"label":"Send","commit":"send"}"#).unwrap();
        assert_eq!(back.point(), Some(Point { x: 3.0, y: 4.0 }));
        assert_eq!(back.commit, Commit::Send);
        assert_eq!(back.label, "Send");
    }
}
