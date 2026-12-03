//! A small Chromium controlled through Playwright. It reports the page as a map and carries out
//! the actions the harness sends. It is the eyes and hands, not the decision maker.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{Value, json};
use sid_harness::action::Action;
use sid_harness::observe::{ActionResult, Observation};
use sid_harness::page::PageMap;
use sid_harness::ports::{Browser, Error, ErrorKind};

pub struct Chromium {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
}

impl Chromium {
    pub fn launch(script: &Path) -> Result<Self, Error> {
        let mut child = Command::new("node")
            .arg(script)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|error| {
                Error::new(ErrorKind::Browser, format!("node did not start: {error}"))
            })?;
        let stdin = child.stdin.take().expect("piped stdin");
        let stdout = BufReader::new(child.stdout.take().expect("piped stdout"));
        Ok(Self {
            child,
            stdin,
            stdout,
            next_id: 0,
        })
    }

    pub fn open(&mut self, url: &str) -> Result<(), Error> {
        self.call(json!({"cmd": "open", "url": url})).map(|_| ())
    }

    fn call(&mut self, mut request: Value) -> Result<Value, Error> {
        self.next_id += 1;
        request["id"] = json!(self.next_id);
        let line = serde_json::to_string(&request)
            .map_err(|error| Error::new(ErrorKind::Browser, error.to_string()))?;
        writeln!(self.stdin, "{line}")
            .and_then(|()| self.stdin.flush())
            .map_err(|error| {
                Error::new(
                    ErrorKind::Browser,
                    format!("the browser went away: {error}"),
                )
            })?;
        let mut reply = String::new();
        self.stdout.read_line(&mut reply).map_err(|error| {
            Error::new(
                ErrorKind::Browser,
                format!("the browser went away: {error}"),
            )
        })?;
        if reply.is_empty() {
            return Err(Error::new(
                ErrorKind::Browser,
                "the browser closed its side",
            ));
        }
        let value: Value = serde_json::from_str(&reply).map_err(|error| {
            Error::new(
                ErrorKind::Browser,
                format!("the browser sent something other than JSON: {error}"),
            )
        })?;
        if value["ok"] != json!(true) {
            return Err(Error::new(
                ErrorKind::Browser,
                value["error"]
                    .as_str()
                    .unwrap_or("the browser failed")
                    .to_string(),
            ));
        }
        Ok(value)
    }
}

impl Browser for Chromium {
    fn observe(&mut self, _survey: bool) -> Result<Observation, Error> {
        let reply = self.call(json!({"cmd": "observe"}))?;
        let mut look: Observation =
            serde_json::from_value(reply["observation"].clone()).map_err(|error| {
                Error::new(
                    ErrorKind::Browser,
                    format!("the page look could not be read: {error}"),
                )
            })?;
        if let Some(page) = look.page.as_mut() {
            number(page);
        }
        Ok(look)
    }

    fn act(&mut self, actions: &[Action]) -> Result<Vec<ActionResult>, Error> {
        let reply = self.call(json!({"cmd": "act", "actions": actions}))?;
        serde_json::from_value(reply["results"].clone()).map_err(|error| {
            Error::new(
                ErrorKind::Browser,
                format!("the action results could not be read: {error}"),
            )
        })
    }
}

impl Drop for Chromium {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The browser lists the controls in reading order. The harness addresses each one by that number.
fn number(page: &mut PageMap) {
    for (index, node) in page.nodes.iter_mut().enumerate() {
        node.id = (index + 1) as u32;
    }
}
