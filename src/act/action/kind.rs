//! The kinds of action, with what each needs, and what each kind is to the harness (`Kind`). Moved from `action.rs` as it was.

use serde::{Deserialize, Serialize};

use super::{Point, Target, is_false};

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
    /// allowed requests that can change things there in this task, set by the harness alone (`Session::mark_session_writes`). An empty
    /// `origin` is a script that only calls skills' functions.
    Eval {
        origin: String,
        source: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        write: bool,
        /// The built-in skills whose functions the script is given (`skillset`): those its source calls that the person turned on. Set by
        /// the harness alone, as `write` is.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        skills: Vec<String>,
        /// Those of them whose changes the person allowed in this task, set by the harness alone.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        allowed: Vec<String>,
    },
    /// The whole text of the target node, for a map that cut it short: the browser answers
    /// with it in the action's result.
    Read,
    /// Open these pages out of sight, all at once, map each, and close them: their maps come
    /// with the next look, below the page in view, which stays as it is.
    ReadPages {
        urls: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        extract: Vec<String>,
    },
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
    /// Keep a picture of the page as a file of the chat (`work`), as evidence of what it showed: what shows now, the page from top
    /// to end with `whole`, or the target alone. The end of `name` says the kind (`.png`, `.jpg`, or `.pdf` for the page as it
    /// prints); an empty one is named after the page.
    Capture {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        name: String,
        #[serde(default, skip_serializing_if = "is_false")]
        whole: bool,
    },
    /// Take the file at this address (the target link's, when one is named) with the person's sign-in, and keep it among the files
    /// of the chat (`work`), whatever kind it is. The page in view stays as it is.
    Download { url: String },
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
    /// Not sent to the browser: the model asks the CAPTCHA model about a picture of the page (the
    /// action's target, or the whole screen when it names none). Its answer comes with the next look;
    /// the model still acts on the page itself.
    Captcha { question: String },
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
        !matches!(self, Kind::Survey | Kind::Resume | Kind::Recall { .. } | Kind::Skill { .. } | Kind::Captcha { .. })
    }

    /// Whether the action is about the run's tabs rather than a page: the runner's desk carries it
    /// out. After one that leaves the page (`leaves_page`) a plan goes on only with what needs none (`needs_no_page`).
    pub fn is_tab(&self) -> bool {
        matches!(self, Kind::SwitchTab { .. } | Kind::NewTab { .. } | Kind::CloseTab { .. } | Kind::ParkTab { .. })
    }

    /// Whether the run is on another page after it. A tab opened alongside leaves the run where it is, and what was planned after it
    /// holds: six tabs planned together took six steps (2026-12-23).
    pub fn leaves_page(&self) -> bool {
        self.is_tab() && !matches!(self, Kind::NewTab { background: true, .. })
    }

    /// A browser action whose result must be observed before another action is planned.
    pub fn needs_fresh_look(&self) -> bool {
        matches!(self, Kind::ReadPages { .. } | Kind::Paste { .. } | Kind::Eval { .. } | Kind::Forward | Kind::Reload { .. } | Kind::Captcha { .. })
    }

    /// An action that reads out of sight and leaves the page in view as it is: pages read in tabs of their own, a script with no tab,
    /// a web search, a document fetched as text. Several go out together, their results all coming with the next look
    /// (`model::check_actions`).
    pub fn out_of_sight(&self) -> bool {
        matches!(self, Kind::ReadPages { .. } | Kind::Eval { .. } | Kind::Search { .. } | Kind::ReadDocument { .. })
    }

    /// An action that needs no look at the page in view, for it works on nothing of it: the run's tabs, and what is read out of sight. It
    /// goes out with the one before it that left the page the plan was made for.
    pub fn needs_no_page(&self) -> bool {
        self.is_tab() || self.out_of_sight()
    }

    /// Progress comes from the result. A Wait still expects a visible change.
    pub(crate) fn screen_independent(&self) -> bool {
        self.out_of_sight() || matches!(self, Kind::Read | Kind::Capture { .. } | Kind::Download { .. } | Kind::MailCode { want: super::Want::Code })
    }

    /// An action after which the page may show something else, now or in a moment: the next look waits until it is at rest
    /// (`browse/rest.rs`). Reading the page, keeping it as a picture and what goes on out of its sight leave it as it is.
    pub(crate) fn touches_the_page(&self) -> bool {
        !matches!(
            self,
            Kind::Read | Kind::ReadPages { .. } | Kind::ReadDocument { .. } | Kind::Capture { .. } | Kind::Download { .. } | Kind::MailCode { .. } | Kind::Survey
        )
    }

    /// Whether the action takes a code or a link from the person's mail (`MailCode`): the runner carries it out after the
    /// actions before it in the batch, and a plan ends at it.
    pub fn is_mail(&self) -> bool {
        matches!(self, Kind::MailCode { .. })
    }

    /// Whether the browser itself shows that the action did what it was for, so that a plan which goes on after it
    /// needs no check from the model: a scroll is measured (the browser says where the page ended up, and fails if it
    /// would not move), a wait is a wait, an upload reads back what the file control holds, a choose what the control
    /// shows, and a picture or a file kept is on the disk. A click, typing and a key say nothing of the page: the page map or the
    /// model is asked about them. A read is for the model to read, so a plan does not go on past it.
    pub fn proves_itself(&self) -> bool {
        matches!(self, Kind::Scroll { .. } | Kind::Wait { .. } | Kind::Upload { .. } | Kind::Choose { .. } | Kind::Capture { .. } | Kind::Download { .. })
    }

    /// Whether the proof of this kind is something the browser reads back and can fail to (`ActionResult::proved`),
    /// where the rest are proved by what they are.
    pub fn needs_proof(&self) -> bool {
        matches!(self, Kind::Upload { .. } | Kind::Choose { .. })
    }
}
