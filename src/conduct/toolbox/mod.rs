//! The run's tools (docs/agent-core.md H2.5.1 in the app): the platform's own (the computer's clock, the site of the
//! page in view, the person's browser data) and those of the apps and servers the person connected. Which of them read
//! without asking and which write, how a call's arguments are checked, what is refused before anyone is asked, and
//! what the model reads of an answer are the harness's; the platform answers through `ToolHost`. Moved from Sid's
//! desktop agent (`sidebar/agent/tools.rs`).

mod browser_data;
mod reminders;
pub mod servers;
mod site;
#[cfg(test)]
mod tests;

pub use browser_data::DataAsk;
pub use reminders::ReminderAsk;
pub use site::SiteAsk;

/// The page side of the site tool (docs/agent-core.md H3.2 in the app): one function of the request `site::spec` made,
/// `(SITE_CALL)(spec)`, that the platform runs in the page in view, with the person's session, as the page's own scripts
/// ask its site (`ToolHost::site`). Its tests are `site_call.test.mjs` beside it (`node --test`).
pub const SITE_CALL: &str = include_str!("site_call.js");

use std::collections::HashMap;

use serde_json::Value;

use super::RunTools;
use crate::{
    ports::ToolPort,
    resource::ResourceKind,
    tools::{
        Tool,
        clock::{self, CurrentTime},
    },
};

/// What the run's tools ask of the platform.
pub trait ToolHost: Send {
    /// The address of the page in view, as the platform shows it to the person.
    fn page_address(&self) -> Option<String>;
    /// Asks the page in view: what its scripts asked of its site, or a request of the run's own made from it with the
    /// person's session. Gives back the page's answer.
    fn site(&self, ask: SiteAsk) -> Result<Value, String>;
    /// The person's own browser data.
    fn browser_data(&self, ask: DataAsk) -> Result<Value, String>;
    /// A call of a connected app or of a server the person added: what it answered, in words.
    fn app(&self, call: AppCall) -> Result<String, String>;
}

/// An app or a server the person connected, as the platform keeps it.
#[derive(Clone, Debug, PartialEq)]
pub enum Connected {
    /// A Google account, with the scopes the person gave it ("Gmail", "Calendar").
    Google { id: String, title: String, scopes: Vec<String> },
    /// A server the person added (MCP) and turned on, with its tools; its address, when it is
    /// reached over HTTP, says whether it is a catalog app's (`connect::catalog`).
    Server { id: String, title: String, tools: Vec<ServerTool>, address: Option<String> },
}

/// A tool of a server, as the server describes it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServerTool {
    pub name: String,
    pub description: String,
    pub input_schema: Option<Value>,
    /// What the server says of the tool (MCP's `readOnlyHint`, `destructiveHint`). Hints only: they
    /// count for a catalog app's server, never for one added by its address.
    pub read_only: Option<bool>,
    pub destructive: Option<bool>,
}

/// A call of a connected app or of a server, for the platform to make.
#[derive(Clone, Debug, PartialEq)]
pub enum AppCall {
    /// What a Google account's service holds: `gmail` or `calendar`.
    Google { id: String, service: &'static str },
    /// A tool of a server, with the model's arguments.
    Server { id: String, tool: String, arguments: Value },
}

/// The tools of one run.
pub struct Toolbox {
    host: Box<dyn ToolHost>,
    /// Whether the platform keeps a profile: one that keeps nothing has no browser data and no apps to call.
    keeps: bool,
    targets: HashMap<String, Target>,
    /// When the task these tools are for began, which the clock tool says along with the time.
    began: CurrentTime,
}

enum Target {
    Google(String, &'static str),
    /// A tool of a server: a catalog app's tool that only reads goes unasked; one of its tools that
    /// changes something is asked about once a task (`writes`); any other is asked about each call.
    Mcp { server: String, tool: String, read_only: bool, writes: bool },
    /// The computer's clock (`getCurrentTime`).
    Clock,
    /// The site of the page in view, through its own requests: what its scripts asked of it, a read, a request of the run's own.
    SiteRequests,
    SiteRead,
    SiteCall,
    /// The person's history, their bookmarks, and a bookmark to add (`browser_data.rs`).
    History,
    Bookmarks,
    AddBookmark,
    /// The person's reminders, and one to add (`reminders.rs`).
    Reminders,
    AddReminder,
}

/// Whether a run has the tools of a connected app, or of a server the person added. The computer's
/// clock, which every run has, is not one of them: a request that only needs the clock is no
/// request about the person's apps, and has no plan of stages that apps carry out.
pub fn has_connected(tools: &[Tool]) -> bool {
    tools.iter().any(|tool| {
        // A key of the person's Key Vault is no app: a request that only needs one is no request about their apps.
        tool.kind != ResourceKind::Key
            && tool.id != clock::TOOL_ID
            && ![
                site::REQUESTS,
                site::READ,
                site::CALL,
                browser_data::HISTORY,
                browser_data::BOOKMARKS,
                browser_data::ADD_BOOKMARK,
                reminders::REMINDERS,
                reminders::ADD_REMINDER,
            ]
            .contains(&tool.id.as_str())
    })
}

impl Toolbox {
    /// The tools of the apps and servers the person connected, `None` when the platform keeps no profile.
    pub fn new(connected: Option<Vec<Connected>>, host: Box<dyn ToolHost>) -> (Self, Vec<Tool>) {
        let keeps = connected.is_some();
        let (targets, catalog) = offer(connected.unwrap_or_default());
        (Self { host, keeps, targets, began: clock::get_current_time() }, catalog)
    }

    /// The computer's clock as a tool, which every run is given: the date and the time of day, and
    /// how long the task has run. It reads nothing of the person's and changes nothing, so a call
    /// is never put to them to allow.
    pub fn with_clock(&mut self) -> Tool {
        self.targets
            .insert(clock::TOOL_ID.to_owned(), Target::Clock);
        Tool {
            id: clock::TOOL_ID.to_owned(),
            // In English, as the titles of the other tools are: the model reads it. The panel says it
            // in the person's language where it shows what the run did (`events.rs`).
            title: "Current time".to_owned(),
            description: clock::TOOL_DESCRIPTION.to_owned(),
            kind: ResourceKind::App,
            reaches: Vec::new(),
        }
    }

    /// The tools of the site of the page in view, which every run with a browser is given (`site.rs`).
    pub fn with_site(&mut self) -> Vec<Tool> {
        for (id, target) in [
            (site::REQUESTS, Target::SiteRequests),
            (site::READ, Target::SiteRead),
            (site::CALL, Target::SiteCall),
        ] {
            self.targets.insert(id.to_owned(), target);
        }
        site::catalog()
    }

    /// The person's own browser data and reminders, which every run of a platform that keeps them is given
    /// (`browser_data.rs`, `reminders.rs`). None on one that keeps nothing.
    pub fn with_browser(&mut self) -> Vec<Tool> {
        if !self.keeps {
            return Vec::new();
        }
        for (id, target) in [
            (browser_data::HISTORY, Target::History),
            (browser_data::BOOKMARKS, Target::Bookmarks),
            (browser_data::ADD_BOOKMARK, Target::AddBookmark),
            (reminders::REMINDERS, Target::Reminders),
            (reminders::ADD_REMINDER, Target::AddReminder),
        ] {
            self.targets.insert(id.to_owned(), target);
        }
        let mut tools = browser_data::catalog();
        tools.extend(reminders::catalog());
        tools
    }
}

/// What the apps and servers the person connected offer a run, as the panel lists them too.
pub fn catalog(connected: Vec<Connected>) -> Vec<Tool> {
    offer(connected).1
}

/// The tools of the apps and servers the person connected, and what each calls.
fn offer(connected: Vec<Connected>) -> (HashMap<String, Target>, Vec<Tool>) {
    let mut targets = HashMap::new();
    let mut catalog = Vec::new();
    for app in connected {
        match app {
            Connected::Google { id: account, title: name, scopes } => {
                for (scope, service, label, description) in [
                    (
                        "Gmail",
                        "gmail",
                        "Gmail",
                        "Read the recent inbox messages, the newest first, as many as 500: who each is from, when, the subject and the start of what it says. Takes no arguments.",
                    ),
                    (
                        "Calendar",
                        "calendar",
                        "Google Calendar",
                        "Read the upcoming calendar events, the soonest first, as many as 2,500: when each starts and what it is called. Takes no arguments.",
                    ),
                ] {
                    if scopes.iter().any(|value| value == scope) {
                        let id = format!("{service}-{account}");
                        let title = format!("{label} · {name}");
                        targets.insert(id.clone(), Target::Google(account.clone(), service));
                        catalog.push(Tool {
                            id,
                            title,
                            description: description.into(),
                            kind: ResourceKind::App,
                            reaches: Vec::new(),
                        });
                    }
                }
            }
            Connected::Server { id: server, title: name, tools: offered, address } => {
                let app = address.as_deref().and_then(crate::connect::catalog::for_address);
                for (index, tool) in offered.into_iter().enumerate() {
                    let id = format!("mcp-{server}-{index}");
                    let title = format!("{name} · {}", tool.name);
                    let mut description = format!("Call {} with an object of arguments.", tool.name);
                    if !tool.description.is_empty() {
                        description.push_str(&format!(" {}", tool.description));
                    }
                    if let Some(schema) = &tool.input_schema {
                        description.push_str(&format!(" Input schema: {schema}"));
                    }
                    let read_only = app.is_some() && tool.read_only == Some(true) && tool.destructive != Some(true);
                    let writes = app.is_some_and(|app| !app.ask_each) && !read_only;
                    targets.insert(id.clone(), Target::Mcp { server: server.clone(), tool: tool.name.clone(), read_only, writes });
                    catalog.push(Tool { id, title, description, kind: ResourceKind::Mcp, reaches: Vec::new() });
                }
            }
        }
    }
    (targets, catalog)
}

/// What the conductor asks of the tools: which of a run's are a connected app's.
impl RunTools for Toolbox {
    fn connected(&self, tools: &[Tool]) -> bool {
        has_connected(tools)
    }
}

impl ToolPort for Toolbox {
    fn approved_read(&self, tool: &Tool) -> bool {
        // The clock and the site's reads read nothing the person has not opened; a request that may change something, or a call of a
        // connected app or server, asks first.
        // The person's history and bookmarks are read without asking too: they asked for the
        // agent to reach them.
        matches!(
            self.targets.get(&tool.id),
            Some(
                Target::Clock
                    | Target::SiteRequests
                    | Target::SiteRead
                    | Target::History
                    | Target::Bookmarks
                    | Target::Reminders
                    | Target::Mcp { read_only: true, .. }
            )
        )
    }

    fn writes(&self, tool: &Tool) -> bool {
        // A request of the run's own may change the site: it is the one the request is asked about once, at the start, when it writes.
        // A bookmark changes the person's bookmarks, and a reminder their reminders: each is asked about too.
        matches!(
            self.targets.get(&tool.id),
            Some(Target::SiteCall | Target::AddBookmark | Target::AddReminder | Target::Mcp { writes: true, .. })
        )
    }

    fn refusal(&self, tool: &Tool, arguments: &Value) -> Option<String> {
        // A request of the run's own to another site than the page in view's is refused by the page: the run is told so before the
        // person is asked to allow it, not after.
        matches!(self.targets.get(&tool.id), Some(Target::SiteRead | Target::SiteCall))
            .then(|| site::refusal(self.host.as_ref(), arguments))
            .flatten()
    }

    fn call(&self, tool: &Tool, arguments: Value) -> Result<String, String> {
        if let Some(Target::Clock) = self.targets.get(&tool.id) {
            // It takes no arguments, and whatever the model sends with the call is left unread.
            return Ok(clock::tool_answer(Some(&self.began)));
        }
        if let Some(target @ (Target::SiteRequests | Target::SiteRead | Target::SiteCall)) = self.targets.get(&tool.id) {
            return match target {
                Target::SiteRequests => {
                    let id = arguments["id"].as_str().map(str::to_owned);
                    let listed = self.host.site(SiteAsk::Traffic(id))?;
                    serde_json::to_string_pretty(&listed).map_err(|error| error.to_string())
                }
                target => {
                    let spec = site::spec(&arguments, matches!(target, Target::SiteRead))?;
                    site::present_call(&self.host.site(SiteAsk::Call(spec))?)
                }
            };
        }
        if let Some(Target::History | Target::Bookmarks | Target::AddBookmark) = self.targets.get(&tool.id) {
            let answer = self.host.browser_data(browser_data::request(&tool.id, &arguments)?)?;
            return serde_json::to_string_pretty(&answer).map_err(|error| error.to_string());
        }
        if let Some(Target::Reminders | Target::AddReminder) = self.targets.get(&tool.id) {
            let answer = self.host.browser_data(reminders::request(&tool.id, &arguments)?)?;
            return serde_json::to_string_pretty(&answer).map_err(|error| error.to_string());
        }
        if !self.keeps {
            return Err("There is no connected profile.".into());
        }
        let call = match self.targets.get(&tool.id) {
            Some(Target::Google(id, service)) => {
                if !arguments.as_object().is_some_and(|data| data.is_empty()) {
                    return Err("This Google tool takes no arguments.".into());
                }
                AppCall::Google { id: id.clone(), service }
            }
            Some(Target::Mcp { server, tool, .. }) => AppCall::Server { id: server.clone(), tool: tool.clone(), arguments },
            Some(
                Target::Clock
                | Target::SiteRequests
                | Target::SiteRead
                | Target::SiteCall
                | Target::History
                | Target::Bookmarks
                | Target::AddBookmark
                | Target::Reminders
                | Target::AddReminder,
            )
            | None => {
                return Err("The tool is unavailable in this run.".into());
            }
        };
        self.host.app(call)
    }
}
