//! The `python` tool: a program the run writes, carried out on the files of the chat by what the platform runs programs with
//! (`Workshop::run`). The program gets copies of the files in a folder of its own (`lent`), and the answer says how it ended,
//! what became of the files and what it printed. As with the `files` tool, a call that cannot be done answers with why and
//! what can be: the tool itself is well, and is not withdrawn.

mod source;

use std::{
    sync::{Arc, Mutex, PoisonError, atomic::AtomicBool},
    time::{Duration, Instant},
};

use serde_json::Value;

use super::{
    End, Origin, Program, Ran, SHOWN, Workspace,
    lent::{Left, Lent, few},
    text,
    tool::said,
    workshop::Workshop,
};
use crate::{resource::ResourceKind, tools::Tool};

pub const TOOL_ID: &str = "python";

/// How many seconds a program may take when the call does not say.
const SECONDS: f64 = 120.;
/// How much of what a program printed is given at once. Of more than this the beginning and the end are given, half of it each,
/// and the whole is kept as a file, which the `files` tool reads on.
const PART: usize = 16_000;
/// The name of that file.
const PRINTED: &str = "printed.txt";

/// The tool as the model is told of it; `runs` is what the programs run with, its version and its packages.
pub fn tool(runs: &str) -> Tool {
    let does = format!(
        "run a program you write, where code is surer or quicker than you: figures over many rows, many files at once, making, merging, converting or changing documents and tables, charts, checking what was made. Pages are worked with actions, not with this. \
         Arguments: \"code\", the whole program, or \"file\", a program among the files of this chat; or \"old\" and \"new\", to run the last one again with new in the place of old. \"seconds\": how long it may take ({SECONDS} when left out).\n\
         \x20 It starts in the folder with the files of this chat: open them by name, and save there what is to last, for each call is a new process. Print what you want to know. \
         A document to hand over (PDF, Word) is made soonest and surest by saving it as .html and having the files tool convert that, in the same answer: it is laid out as a page is, and read back. \
         It has no network, no other folder and no other program, and nothing can be installed. Only files made in this chat are changed by it: of any other your version is kept beside it. \
         A fact is quoted from the page or the file it came from, not from what you had printed.\n\
         \x20 It is {runs}."
    );
    Tool { id: TOOL_ID.into(), title: "Python".into(), description: does, kind: ResourceKind::Skill, reaches: Vec::new() }
}

/// What the calls of a run work with.
pub struct Code<'a> {
    pub workspace: &'a Workspace,
    pub shop: &'a dyn Workshop,
    /// Set when the person stops the run: the program that runs then is ended.
    pub stopped: &'a Arc<AtomicBool>,
    /// When the run has to end, when it has to: a scheduled run has nobody to stop a program that goes on past that.
    pub until: Option<Instant>,
    /// The program the run had carried out last.
    pub last: &'a Mutex<String>,
}

impl Code<'_> {
    /// Carries out one call. What could not be done comes back as an answer that says why.
    pub fn call(&self, arguments: &Value) -> String {
        self.done(arguments).unwrap_or_else(|why| format!("Not done: {why}"))
    }

    fn done(&self, arguments: &Value) -> Result<String, String> {
        let source = self.program(arguments)?;
        self.last.lock().unwrap_or_else(PoisonError::into_inner).clone_from(&source);
        let wait = wait(arguments).min(self.time_left());
        let lent = Lent::of(self.workspace)?;
        let missing = lent.missing.clone();
        let ran = self.shop.run(&Program { source: &source, folder: lent.folder(), wait, stopped: self.stopped.clone() })?;
        let left = lent.back(self.workspace);
        Ok(self.told(&ran, wait, &missing, &left))
    }

    fn time_left(&self) -> Duration {
        self.until.map_or(Duration::MAX, |until| until.saturating_duration_since(Instant::now()))
    }

    /// The program a call holds or names.
    fn program(&self, arguments: &Value) -> Result<String, String> {
        if let Some(code) = source::of(arguments) {
            // The name of a program where the program should be.
            let named = code.trim();
            return if named.ends_with(".py") && !named.contains('\n') && self.workspace.find(named).is_some() { self.kept(named) } else { Ok(code) };
        }
        if let Some(name) = said(arguments, &["file", "name", "path"]) {
            return self.kept(&name);
        }
        match said(arguments, &["old"]) {
            Some(old) => self.mended(&old, &said(arguments, &["new"]).unwrap_or_default()),
            None => Err("give the program as \"code\", or the name of one among the files of this chat as \"file\".".into()),
        }
    }

    /// A program among the files of the chat.
    fn kept(&self, name: &str) -> Result<String, String> {
        let path = self.workspace.path(name).ok_or_else(|| format!("there is no one file {name:?} among the files of this chat; give the program itself as \"code\"."))?;
        std::fs::read(path).map(|bytes| text::decode(&bytes)).map_err(|error| format!("{name} could not be read: {error}"))
    }

    /// The last program with `new` in the place of `old`: a long program with one thing wrong in it need not be written again.
    fn mended(&self, old: &str, new: &str) -> Result<String, String> {
        let last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        match if old.is_empty() { 0 } else { last.matches(old).count() } {
            _ if last.is_empty() => Err("no program has run yet: give the whole of it as \"code\".".into()),
            0 => Err(format!("{old:?} does not stand in the last program as it is written there; give it so, or the whole program as \"code\".")),
            1 => Ok(last.replacen(old, new, 1)),
            many => Err(format!("{old:?} stands in the last program {many} times: give more of the words around the one you mean.")),
        }
    }

    /// The answer. What it printed comes last: it may be long, and a request that has to be cut is cut at its end.
    fn told(&self, ran: &Ran, wait: Duration, missing: &[String], left: &Left) -> String {
        let mut parts = vec![match ran.end {
            End::Done => "Your program ran to its end.".to_owned(),
            End::Failed => {
                let own = self.workspace.own_folder().map_or_else(String::new, |folder| format!(" It finds your own files without {folder:?} before their names."));
                format!("Your program ended with an error. To mend it, send only \"old\" and \"new\".{own}")
            }
            End::TimedOut => format!(
                "Your program was ended after {} seconds, {}, and what it was making may be unfinished.",
                (wait.as_secs_f64() * 10.).round() / 10.,
                if self.time_left().is_zero() { "all that this run had left" } else { "its time: give it more \"seconds\", or less to do" }
            ),
            End::Stopped => "The person stopped the run, and your program with it.".to_owned(),
        }];
        if !missing.is_empty() {
            parts.push(format!("It did not have these files, which could not be copied for it: {}.", few(missing)));
        }
        if !left.files.is_empty() {
            let lines = left.files.iter().take(SHOWN).map(|(file, said)| if said.is_empty() { format!("- {}", file.line()) } else { format!("- {} ({said})", file.line()) });
            let more = left.files.len().saturating_sub(SHOWN);
            let more = if more == 0 { String::new() } else { format!("\n- and {more} more, which the files tool lists") };
            parts.push(format!("It made or changed:\n{}{more}", lines.collect::<Vec<_>>().join("\n")));
        }
        if !left.gone.is_empty() {
            parts.push(format!("It took away: {}.", few(&left.gone)));
        }
        parts.extend(left.notes.iter().cloned());
        parts.push(self.printed(&on_screen(&ran.said)));
        parts.join("\n")
    }

    /// What it printed: whole, or its beginning and its end when it is long.
    fn printed(&self, said: &str) -> String {
        let whole = said.chars().count();
        if whole == 0 {
            return "It printed nothing.".into();
        }
        if whole <= PART {
            return format!("It printed:\n{said}");
        }
        let half = PART / 2;
        let kept = match self.workspace.add(PRINTED, said.as_bytes(), Origin::Made, "what a program printed") {
            Ok(file) => format!("the whole is {}, which the files tool reads on, from: {half}", file.name),
            Err(why) => format!("the whole could not be kept: {why}"),
        };
        let start: String = said.chars().take(half).collect();
        let end: String = said.chars().skip(whole - half).collect();
        format!("It printed {whole} characters. These are the first {half} and the last {half}; {kept}.\n{start}\n[… {} characters left out here …]\n{end}", whole - 2 * half)
    }
}

/// How long the program may take: as long as the call says, for the person can always stop the run.
fn wait(arguments: &Value) -> Duration {
    let seconds = said(arguments, &["seconds", "timeout", "wait", "time"]).and_then(|said| said.trim().parse::<f64>().ok());
    Duration::try_from_secs_f64(seconds.filter(|seconds| *seconds > 0.).unwrap_or(SECONDS)).unwrap_or(Duration::MAX)
}

/// What was printed as a screen shows it in the end: of a line that was written over and over (how far a job is) the last
/// state, and no sign that is not seen.
fn on_screen(said: &str) -> String {
    let lines = said.trim_end().split('\n').map(|line| {
        let last = line.trim_end_matches('\r').rsplit('\r').next().unwrap_or_default();
        last.chars().filter(|sign| !sign.is_control() || *sign == '\t').collect::<String>()
    });
    lines.collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests;
