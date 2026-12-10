//! What the model may ask the browser to do, and how actions group into batches that run
//! without the model looking in between.
//!
//! An action serializes flat, as `{"id": ..., "kind": "click", "x": ..., "y": ...}`, the shape
//! Sid's extension protocol uses. Fields the browser never needs (what the model called the
//! control, what the click commits, what the screen should show after) stay on the harness.

mod batch;
mod labels;
pub use labels::{LONG_LABEL_AGREE_CHARS, MIN_LABEL_AGREE_CHARS, label_words, labels_agree, labels_overlap};
pub use batch::{Batch, split_plan, split_plan_for_checks, drop_opening_checks, COMBINED_CHECK_PREFIX, MIN_FILLS_FOR_ONE_CHECK};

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
    /// Go forward to the page after this one.
    Forward,
    /// Load this page again. `hard` skips the cache.
    Reload {
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        hard: bool,
    },
    /// Stop the page that is loading.
    Stop,
    /// Find `text` in this page. `next` moves to the following match.
    Find {
        text: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        next: bool,
    },
    /// Run `source` with the profile's login for `origin` (`repl`): no tab, and the browser's own network and cookies. `write`: the person
    /// allowed requests that can change things there in this task, set by the harness alone (`Session::mark_session_writes`).
    Eval { origin: String, source: String, #[serde(default, skip_serializing_if = "std::ops::Not::not")] write: bool },
    /// The whole text of the target node, for a map that cut it short: the browser answers
    /// with it in the action's result.
    Read,
    /// Open these pages out of sight, all at once, map each, and close them: their maps come
    /// with the next look, below the page in view, which stays as it is.
    ReadPages { urls: Vec<String> },
    /// Insert text (Markdown, which the browser gives the editor as its own blocks) or a table into the verified editor at the
    /// current selection; with `find`, in place of those words where the page holds them.
    Paste {
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        table: Vec<Vec<String>>,
        #[serde(default, skip_serializing_if = "is_false")]
        replace: bool,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        find: String,
    },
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

    /// A browser action whose result must be observed before another action is planned.
    pub fn needs_fresh_look(&self) -> bool {
        matches!(self, Kind::ReadPages { .. } | Kind::Paste { .. } | Kind::Eval { .. } | Kind::Forward | Kind::Reload { .. })
    }

    /// An action that reads out of sight and leaves the page in view as it is: pages read in tabs of their own, a script with no tab,
    /// a web search, a document fetched as text. Several go out together, their results all coming with the next look
    /// (`model::check_actions`).
    pub fn out_of_sight(&self) -> bool {
        matches!(self, Kind::ReadPages { .. } | Kind::Eval { .. } | Kind::Search { .. } | Kind::ReadDocument { .. })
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
mod tests;
