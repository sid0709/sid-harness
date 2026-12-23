//! Runs one task of a benchmark on the open web and prints how it went, as JSON (`run::Outcome`). `bu_bench.py` beside it
//! gives it the public benchmark's tasks and has the benchmark's own judge score the answers.
//!
//! The task comes as JSON on the standard input (`Asked`), and the OpenRouter key in `OPENROUTER_API_KEY`: the run's model
//! calls are paid with it. The browser is the Chrome of this computer, driven by Playwright (`npm install` in
//! `tests/browser` first), with a fresh profile and no login.

#[path = "../../tests/chromium.rs"]
mod chromium;
mod run;

use std::{io::Read, path::Path, path::PathBuf, sync::Arc, time::Duration};

use serde::Deserialize;
use sid_harness::conduct::{KeyClients, KeyProvider, options::Models};

use chromium::Chromium;
use run::{Given, carry_out};

/// What is asked for on the standard input.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Asked {
    task: String,
    /// The folder the run's folder goes in.
    runs: PathBuf,
    /// The model that drives the page, as OpenRouter names it.
    driving: String,
    /// How long the benchmark gives a task; none, as long as it takes.
    #[serde(default)]
    minutes: Option<f64>,
    /// The page's size.
    #[serde(default = "desktop")]
    size: String,
    /// Shows the browser.
    #[serde(default)]
    window: bool,
}

/// The page's size in Sid's window, in most of the desktop runs recorded.
fn desktop() -> String {
    "1376x910".into()
}

fn main() -> Result<(), String> {
    let mut text = String::new();
    std::io::stdin().read_to_string(&mut text).map_err(|error| error.to_string())?;
    let asked: Asked = serde_json::from_str(&text).map_err(|error| format!("the task cannot be read: {error}"))?;
    let key = std::env::var("OPENROUTER_API_KEY").ok().filter(|key| !key.trim().is_empty()).ok_or("OPENROUTER_API_KEY is not set")?;
    let mut arguments = vec!["--web".to_owned(), format!("--size={}", asked.size)];
    if asked.window {
        arguments.push("--window".into());
    }
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/browser/browser.mjs");
    let chromium = Chromium::launch_with(&script, &arguments)?;
    let given = Given {
        task: asked.task,
        models: Models { driving: asked.driving, ..Models::default() },
        runs: asked.runs,
        limit: asked.minutes.map(|minutes| Duration::from_secs_f64(minutes * 60.)),
    };
    let outcome = carry_out(given, Arc::new(KeyClients::new(KeyProvider::OpenRouter, key, None)), chromium);
    println!("{}", serde_json::to_string(&outcome).map_err(|error| error.to_string())?);
    Ok(())
}
