//! What the harness asks of the platform's page (docs/agent-core.md §3.3 in the app). Each method is one thing the
//! platform knows how to do on its own engine; none says how a page is read or worked, which is the harness's. Sid's
//! desktop answers on Chromium (CEF and its DevTools protocol), a phone on its web view.

use std::{fmt, path::PathBuf, time::Duration};

use serde_json::Value;

use crate::action::Kind;

/// One of the run's pages: its own tab, or one of the pages it reads out of sight at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PageId {
    Run,
    Research(usize),
}

/// What went wrong asking the platform, in its own words; `no_answer` when it gave none in time (a page that
/// presents no frame gives no picture), which the harness waits out rather than asks again at once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageError {
    pub message: String,
    pub no_answer: bool,
}

impl PageError {
    pub fn new(message: impl Into<String>) -> Self {
        Self { message: message.into(), no_answer: false }
    }

    pub fn no_answer(message: impl Into<String>) -> Self {
        Self { message: message.into(), no_answer: true }
    }
}

impl fmt::Display for PageError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl From<PageError> for String {
    fn from(error: PageError) -> Self {
        error.message
    }
}

impl From<String> for PageError {
    fn from(message: String) -> Self {
        Self::new(message)
    }
}

/// The page's main frame, as the platform shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Frame {
    pub url: String,
    /// Which document the frame shows: a load brings a new one (the loader's id on Chromium).
    pub document: String,
    /// Why the last load failed, when it did.
    pub load_failure: Option<String>,
    /// The tab shows the browser's start page, not a web page.
    pub start_page: bool,
}

/// Real input on the run's page, as a person gives it, in the CSS pixels of its viewport. A platform with none says so
/// (`Page::real_input`): the harness then works the page by its script, or hands the step to the person.
#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    /// The mouse, at a point.
    Mouse { event: MouseEvent, x: f64, y: f64, button: MouseButton, held: u8, clicks: u8, modifiers: u8 },
    /// The wheel turned at a point.
    Wheel { x: f64, y: f64, dx: f64, dy: f64 },
    /// A chord pressed and let go: `Enter`, `Control+A`.
    Key { chord: String },
    /// Text typed into what has the focus.
    Text(String),
}

/// The bits of the modifiers a chord names, as `Input::Mouse` carries them: Alt 1, Control 2, Meta 4, Shift 8. Moved
/// from Sid's desktop agent (`input.rs`) as it was.
pub fn modifiers(keys: &str) -> u8 {
    keys.split('+')
        .map(|part| match part.to_ascii_lowercase().as_str() {
            "alt" | "option" => 1,
            "control" | "ctrl" => 2,
            "meta" | "cmd" | "command" => 4,
            "shift" => 8,
            _ => 0,
        })
        .fold(0, |mask, flag| mask | flag)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseEvent {
    Moved,
    Pressed,
    Released,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    None,
    Left,
    Middle,
    Right,
}

/// Where the run's tab goes, or what it looks for on its page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Navigation {
    Load(String),
    Back,
    Forward,
    Reload { ignore_cache: bool },
    Stop,
    Find { text: String, forward: bool, next: bool },
}

/// A file control as the platform holds it: the node of a file picker it held back, or an object of the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileHandle {
    Node(i64),
    Object(String),
}

/// What the run asks of the page's file pickers and controls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FileAsk {
    /// Holds the page's file pickers back (`true`), so that none opens in front of the person, or lets them open.
    Hold(bool),
    /// The file picker held back last, as the page asked for it.
    TakeChooser,
    /// The file control a node of the page map is or holds (`file_control` in the page script).
    Control { node: u32, role: String, name: String },
    /// Whether a file control is turned off.
    Disabled(FileHandle),
    /// Gives a file control this file.
    Set { control: FileHandle, path: PathBuf },
}

/// A request sent with the run's tab's own session (its cookies and storage), and no page.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionFetch {
    pub url: String,
    pub method: String,
    pub body: String,
    pub headers: Vec<(String, String)>,
}

/// A function of the harness's run in a page of a site that the platform keeps out of sight for the run (no tab the
/// person sees): the site skills' way to what a site's own pages hold for their requests (a token in their storage, a
/// cookie their scripts read) without it ever leaving the page (`skillset`). The page is the profile's: the same
/// cookies and storage as the run's tab.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SitePage {
    /// The site's origin, `https://host`: the platform opens `origin` + `path` out of sight once, and keeps that page for
    /// the next call to the same address while the run lasts (each account's own pages, `/mail/u/1/`, are a page of their
    /// own).
    pub origin: String,
    /// The address on the site to open, `/` and after: a small file of the site's is enough for its storage and its
    /// cookies, its own page when the function reads what the page shows.
    pub path: String,
    /// The text of an async JavaScript function of one argument, run in a world of its own on the page (not the page's
    /// scripts'), as the page script is.
    pub function: String,
    /// What the function is called with.
    pub argument: Value,
    /// How long the function may take, in milliseconds, opening the page aside.
    pub timeout_ms: u64,
}

/// What of the run's page a picture kept as a file holds, beyond what shows of it, which `Page::picture` gives.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shot {
    /// This part of the page, whether it shows now or not, in CSS pixels from the document's top left. The picture may be
    /// drawn smaller when the platform cannot draw one as large.
    Part { x: f64, y: f64, w: f64, h: f64 },
    /// The page as it prints, a PDF.
    Print,
}

/// A file a page gave the browser, as the platform knows it (`Page::downloads`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Download {
    /// The platform's name for it, the same at every ask.
    pub id: String,
    /// What the file is called.
    pub name: String,
    /// The address it came from.
    pub url: String,
    pub state: Fetched,
}

/// How far a download has come.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fetched {
    /// On its way, with the part of it that is there, in percent, when the platform knows.
    Coming(Option<u8>),
    /// Whole, at this place on the disk.
    Kept(std::path::PathBuf),
    /// It waits for the person to keep it or not: why, in words.
    Held(String),
    /// It ended without the file: why, in words.
    Not(String),
}

/// A frame of the page that shows another site's document, which Chromium keeps in a process of its own: the page
/// script of the main frame cannot enter it, and the platform runs the script there instead (`Page::frame_script`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChildFrame {
    /// The platform's name for the frame, which `Page::frame_script` takes.
    pub id: String,
    /// The address of the frame's document, as the platform last heard it.
    pub url: String,
}

/// Something a page asked the network for that may change what it shows: a document, a script, a style sheet or data, or a channel
/// it keeps open. Its pictures, fonts and films are none, nor what it only reports to somebody.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Asked {
    /// How long ago it was asked for.
    pub began: Duration,
    /// How long ago it had come, or failed to. None while it is still to come.
    pub ended: Option<Duration>,
    /// It is the document the page itself goes to. A document has come when it is answered: the page says how much of it is there.
    pub leaves: bool,
    /// It is a channel (a socket, a stream of events): it stays open, and what it brings comes when it likes.
    pub stays: bool,
}

/// The platform's page: one thing at a time, each answered or refused in its own words. Its answers that are no
/// type of the harness's (the tab's state, the run's tabs) are the JSON the platform's window gives.
pub trait Page: Send + Sync {
    /// The page's main frame.
    fn frame(&self, page: PageId) -> Result<Frame, PageError>;
    /// Makes the page script ready on the page's document, afresh: a look begins with it.
    fn ready(&self, page: PageId) -> Result<(), PageError>;
    /// Runs the page script's `operation` on the page (`page::SCRIPT`), and gives back what it returned.
    fn script(&self, page: PageId, operation: &str, args: Value) -> Result<Value, PageError>;
    /// A JPEG of the page's viewport, as the platform takes it.
    fn picture(&self, page: PageId) -> Result<Vec<u8>, PageError>;
    /// A picture of the run's page to keep as a file: a JPEG, or the PDF of `Shot::Print`. A platform that gives only what shows
    /// of a page says so, and the harness keeps that.
    fn shot(&self, shot: Shot) -> Result<Vec<u8>, PageError> {
        let _ = shot;
        Err(PageError::new("This browser keeps only what shows of a page."))
    }
    /// The files the run's page gave the browser, those of before the run too. A platform that keeps no list has none.
    fn downloads(&self) -> Result<Vec<Download>, PageError> {
        Ok(Vec::new())
    }
    /// Has the browser download the file at a web address from the run's page, with the person's sign-in. What becomes of it is
    /// in `downloads`.
    fn download(&self, url: &str) -> Result<(), PageError> {
        let _ = url;
        Err(PageError::new("This browser downloads a file only when it is clicked on its page."))
    }
    /// Whether the platform gives real input (`input`).
    fn real_input(&self) -> bool;
    /// Real input on the run's page.
    fn input(&self, input: Input) -> Result<(), PageError>;
    /// Where the run's tab goes.
    fn navigate(&self, to: Navigation) -> Result<Value, PageError>;
    /// The run's tab as the platform shows it: its address and title, and whether it can go back or forward.
    fn tab_state(&self) -> Result<Value, PageError>;
    /// The run's tabs.
    fn tabs(&self) -> Result<Value, PageError>;
    /// A tab action of the run's: open, switch to, close (`action::Kind`).
    fn tab(&self, action: &Kind) -> Result<Value, PageError>;
    /// Opens these pages out of sight, to be read at once (`PageId::Research`).
    fn open_research(&self, urls: Vec<String>) -> Result<Value, PageError>;
    /// Closes the pages read out of sight.
    fn close_research(&self);
    /// What the run asks of the page's file pickers and controls.
    fn files(&self, ask: FileAsk) -> Result<Value, PageError>;
    /// A request sent with the run's tab's own session.
    fn session_fetch(&self, request: SessionFetch) -> Result<Value, PageError>;
    /// The names (never the values) of the cookies the run's tab would send to `address`.
    fn session_cookies(&self, address: &str) -> Result<Value, PageError>;
    /// Runs a function of the harness's in a page of a site kept out of sight (`SitePage`), and gives back what it
    /// returned. A platform that keeps no such page says so, and the skills that need one tell the run to use the
    /// site's pages instead.
    fn site_page(&self, call: SitePage) -> Result<Value, PageError> {
        let _ = call;
        Err(PageError::new("This browser keeps no page of a site out of sight for a skill: use the site's own pages instead."))
    }
    /// What the page asked the network for in the last seconds (ten will do), and all of it that is still to come. A platform that
    /// does not know says None, and a look then waits a little longer for the page to be still.
    fn asked(&self, page: PageId) -> Option<Vec<Asked>> {
        let _ = page;
        None
    }
    /// The page's frames of other sites that the page script is ready in (`ready` makes it so in each). A platform that
    /// runs the script in every frame from the main one has none.
    fn frames(&self, page: PageId) -> Result<Vec<ChildFrame>, PageError> {
        let _ = page;
        Ok(Vec::new())
    }
    /// Runs the page script's `operation` in one of `frames`, as `script` runs it in the main frame.
    fn frame_script(&self, page: PageId, frame: &str, operation: &str, args: Value) -> Result<Value, PageError> {
        let _ = (page, frame, operation, args);
        Err(PageError::new("This browser runs the page script in the main frame only."))
    }
    /// Tells the platform a look was taken, which it shows the person.
    fn looked(&self);
}
