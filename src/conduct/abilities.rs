//! What a run can do besides pages and the tools the platform hands it: the chat's files, and the programs it writes for them.
//! These tools are the harness's own, made for no kind of task; a call of any other is the platform's, as before.

use std::{
    path::Path,
    sync::{Arc, Mutex, atomic::AtomicBool},
    time::{Duration, Instant},
};

use serde_json::Value;

use super::options::RunOptions;
use crate::{
    chat::Chat,
    ports::{Model, ToolPort},
    tools::Tool,
    work::{Nothing, WorkFile, Workshop, Workspace, code, own, own_words, tool},
};

/// What the run's own tools work with: the chat's files, what the platform does with files, and the model that looks at them.
pub(super) struct Bench {
    pub(super) files: Workspace,
    shop: Arc<dyn Workshop>,
    eyes: Option<Box<dyn Model + Send + Sync>>,
    /// Set when the person stops the run, which ends the program that runs then.
    stopped: Arc<AtomicBool>,
    /// When a scheduled run has to end.
    until: Option<Instant>,
    /// The program the run had carried out last.
    program: Mutex<String>,
}

impl Bench {
    /// The bench of a run whose folder is `folder`: the chat's files are kept there when the chat has no other place for them.
    pub(super) fn new(options: &RunOptions, chat: &Chat, shop: Option<Arc<dyn Workshop>>, folder: &Path, stopped: &Arc<AtomicBool>) -> Self {
        Self {
            files: chat.files_in(&folder.join("files")),
            shop: shop.unwrap_or_else(|| Arc::new(Nothing)),
            eyes: options.eyes(),
            stopped: stopped.clone(),
            until: options.unattended.as_ref().map(|held| Instant::now() + Duration::from_secs(held.limits.minutes * 60)),
            program: Mutex::default(),
        }
    }

    /// The bench of one part of the run's task, which works beside others (`workers`): with files of its own, and someone of
    /// its own to look at them.
    pub(super) fn of_part(&self, files: Workspace, options: &RunOptions) -> Self {
        Self { files, shop: self.shop.clone(), eyes: options.eyes(), stopped: self.stopped.clone(), until: self.until, program: Mutex::default() }
    }

    /// The run's own tools, for its catalog: the one that runs programs only where the platform has something to run them with.
    pub(super) fn catalog(&self) -> Vec<Tool> {
        let mut tools = vec![tool::tool(&*self.shop, self.eyes.is_some())];
        tools.extend(self.shop.offers().python.map(|runs| code::tool(&runs)));
        tools
    }
}

/// The request with the files handed over with it, as the run and those who read the request for it are told of it; so is what
/// the person says while the run goes on. Files handed over with no words are told alone.
pub(super) fn with_files(said: &str, attached: &[WorkFile]) -> String {
    if attached.is_empty() {
        return said.to_owned();
    }
    let files: Vec<String> = attached.iter().map(|file| format!("{} ({})", file.name, file.called)).collect();
    let files = format!("[Handed over with this request: {}]", files.join(", "));
    match own_words(said, attached) {
        "" => files,
        words => format!("{words}\n\n{files}"),
    }
}

/// The run's own tools beside those of the platform.
pub(super) struct Abilities<'a> {
    platform: &'a dyn ToolPort,
    bench: &'a Bench,
}

impl<'a> Abilities<'a> {
    pub(super) fn new(platform: &'a dyn ToolPort, bench: &'a Bench) -> Self {
        Self { platform, bench }
    }
}

impl ToolPort for Abilities<'_> {
    /// The run's own tools change nothing outside the chat's folder: nobody is asked about them.
    fn approved_read(&self, asked: &Tool) -> bool {
        own(asked) || self.platform.approved_read(asked)
    }

    fn writes(&self, asked: &Tool) -> bool {
        !own(asked) && self.platform.writes(asked)
    }

    fn changes(&self, asked: &Tool, arguments: &Value) -> bool {
        match asked.id.as_str() {
            // What a program does to the files is known once it has ended.
            code::TOOL_ID => true,
            _ if own(asked) => tool::changes(arguments),
            _ => self.platform.changes(asked, arguments),
        }
    }

    fn refusal(&self, asked: &Tool, arguments: &Value) -> Option<String> {
        if own(asked) { None } else { self.platform.refusal(asked, arguments) }
    }

    fn call(&self, asked: &Tool, arguments: Value) -> Result<String, String> {
        if !own(asked) {
            return self.platform.call(asked, arguments);
        }
        let Bench { files, shop, eyes, stopped, until, program } = self.bench;
        if asked.id == code::TOOL_ID {
            return Ok(code::Code { workspace: files, shop: &**shop, stopped, until: *until, last: program }.call(&arguments));
        }
        let eyes = eyes.as_deref().map(|eyes| eyes as &dyn Model);
        Ok(tool::Files { workspace: files, shop: &**shop, eyes }.call(&arguments))
    }
}
