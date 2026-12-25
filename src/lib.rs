//! A general-purpose agent harness for a browser that does any task given in chat.
//!
//! The model plans and recovers; the harness observes, verifies, remembers, and decides
//! when the run is done, stuck, or needs the person. One step of the run:
//!
//! ```text
//! observe -> stall check -> intervene -> memory -> model -> gate -> act -> verify -> todo/map
//! ```

/// Agent payloads are counted in Unicode scalar values. Wire and journal limits reserve space for UTF-8.
pub const TEXT_CHARS: usize = 262_144;
pub const TEXT_BYTES: usize = TEXT_CHARS * 4;

pub use base64;
pub use image;

pub mod act;
pub mod browse;
pub mod conduct;
pub mod connect;
pub mod engine;
pub mod history;
pub mod kept;
pub mod learned;
pub mod llm;
pub mod mission;
pub mod person;
pub mod ports;
pub mod record;
pub mod see;
pub mod skillset;
pub mod start;
pub mod words;
pub mod work;
#[cfg(test)]
pub(crate) mod testing;

// The modules keep the paths they had before they were grouped (`harness::run`, `harness::task`, ...), so
// the code that uses them, here and in the runner, the kit and the app, names each one the same way.
pub use act::{action, ask, check, ledger, pointcheck, repl, review, todo, verify};
pub use engine::{evidence, gate, milestones, progress, recover, run, session, state, task, tools};
pub use history::{chat, compact, fold, memory, resume, summary, thread};
pub use learned::{learn, plans, recipes};
pub use llm::{decisions, model, openrouter, prompt, spoken};
pub use person::{answers, diary, grants, handed, keys, memories, profile, sealed, secrets, skill, vault};
pub use record::{ending, meter, report, resource, trace};
pub use see::{anchor, change, focus, forms, map, mark, observe, page};
pub use start::{clarify, intake, lookup, queries, replan, route, sites};

/// The agent works a page by what the page is (its roles, names, states and structure, what the browser
/// measured of it, what the model says it means) and by what it learned of a kind of control, kept as
/// data. It never carries a site's name, a vendor's, or a caption in its logic or its prompts: a rule
/// that names one fixes one page and fails on the next. This test fails the build when one is added.
#[cfg(test)]
mod no_hardcoding {
    /// Names that have been tempting: the services whose forms the agent was recorded failing on.
    const NAMES: &[&str] = &["workday", "greenhouse", "lever.co", "ashbyhq", "icims", "taleo", "smartrecruiters", "stord", "figma"];

    /// The part of a source file before its tests.
    fn logic(text: &str) -> &str {
        text.find("#[cfg(test)]").map_or(text, |at| &text[..at])
    }

    /// A folder and every folder under it.
    fn tree(folder: std::path::PathBuf) -> Vec<std::path::PathBuf> {
        let mut all = vec![folder.clone()];
        if let Ok(entries) = std::fs::read_dir(&folder) {
            for path in entries.flatten().map(|entry| entry.path()).filter(|path| path.is_dir()) {
                all.extend(tree(path));
            }
        }
        all
    }

    #[test]
    fn no_site_or_vendor_is_named_in_the_logic_or_the_prompts_of_the_agent() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut files: Vec<std::path::PathBuf> = Vec::new();
        for folder in tree(root.join("src")).into_iter().chain([root.join("../app/Sources/App/Agent")]) {
            if let Ok(entries) = std::fs::read_dir(&folder) {
                files.extend(entries.flatten().map(|entry| entry.path()).filter(|path| {
                    let name = path.file_name().and_then(|name| name.to_str()).unwrap_or("");
                    if name == "tests.rs" || folder.ends_with("tests") {
                        return false;
                    }
                    // The driver and the page map are where the browser's work is; the app's other files are a window.
                    let driver = folder.ends_with("Agent") && (name == "AgentDriver.swift" || name == "PageMap.swift");
                    driver || (!folder.ends_with("Agent") && (name.ends_with(".rs") || name.ends_with(".md")))
                }));
            }
        }
        assert!(files.len() > 10, "the sources were not found");
        let mut found: Vec<String> = Vec::new();
        for path in files {
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            let lower = logic(&text).to_lowercase();
            for name in NAMES {
                if lower.contains(name) {
                    found.push(format!("{} names {name}", path.display()));
                }
            }
        }
        assert!(found.is_empty(), "a site or vendor is named in the logic or the prompts:\n{}", found.join("\n"));
    }
}

/// The agent keeps no memory of a benchmark: no task of one (its address, its id, or seven words in a row of what it
/// asks) is in the harness, the runner or the browser's driver, their tests and fixtures included. A rule or an example
/// written from a benchmark's own tasks is the agent learning the test, not the work: it holds on those tasks and fails
/// on the next site, and a check made on the same tasks cannot tell. The task lists are read from the bench's data when
/// they are there (a checkout without them has nothing to compare with; BrowseComp keeps its list encrypted and is not
/// read here). The services the person's own skills and the web search work through by design are no task.
#[cfg(test)]
mod no_benchmark_memory {
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::{Path, PathBuf};

    /// Words in a row that make a quotation of a task.
    const SHINGLE: usize = 7;
    /// Hosts that benchmark tasks start on and that the person's own skills, and the search, work through by design.
    const OWN_SERVICES: &[&str] = &["google.com", "youtube.com"];

    /// One task of a list: its id, the address it starts on, and what it asks.
    struct Task {
        id: String,
        url: String,
        prompt: String,
    }

    fn field(row: &serde_json::Value, key: &str) -> String {
        row.get(key).and_then(|value| value.as_str()).unwrap_or("").to_string()
    }

    /// The task lists the bench holds, each on its own: Online-Mind2Web (one JSON list), WebVoyager and
    /// AssistantBench (a JSON object a line).
    fn lists(bench: &Path) -> Vec<Vec<Task>> {
        let mut lists = Vec::new();
        if let Ok(text) = std::fs::read_to_string(bench.join("data/Online_Mind2Web.json"))
            && let Ok(serde_json::Value::Array(rows)) = serde_json::from_str::<serde_json::Value>(&text)
        {
            lists.push(rows.iter().map(|row| Task { id: field(row, "task_id"), url: field(row, "website"), prompt: field(row, "confirmed_task") }).collect());
        }
        for (file, url, prompt) in [
            ("repos/WebVoyager/data/WebVoyager_data.jsonl", "web", "ques"),
            ("data/assistant_bench_v1.0_dev.jsonl", "", "task"),
            ("data/assistant_bench_v1.0_test.jsonl", "", "task"),
        ] {
            let Ok(text) = std::fs::read_to_string(bench.join(file)) else { continue };
            let rows = text.lines().filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok());
            lists.push(rows.map(|row| Task { id: field(&row, "id"), url: if url.is_empty() { String::new() } else { field(&row, url) }, prompt: field(&row, prompt) }).collect());
        }
        lists.retain(|list: &Vec<Task>| !list.is_empty());
        lists
    }

    fn words(text: &str) -> Vec<String> {
        text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty()).map(str::to_string).collect()
    }

    fn host_of(url: &str) -> String {
        let rest = url.trim().split("://").nth(1).unwrap_or("");
        let host = rest.split(['/', '?', '#']).next().unwrap_or("").split('@').next_back().unwrap_or("").split(':').next().unwrap_or("").to_lowercase();
        host.strip_prefix("www.").unwrap_or(&host).to_string()
    }

    /// Whether `low` names `host` as an address: not as the tail of a longer word or name (`wanted.components`).
    fn names_host(low: &str, host: &str) -> bool {
        low.match_indices(host).any(|(at, _)| {
            let before = low[..at].chars().next_back();
            let after = low[at + host.len()..].chars().next();
            !before.is_some_and(|c| c.is_alphanumeric() || c == '-') && !after.is_some_and(|c| c.is_alphanumeric() || c == '-')
        })
    }

    /// The files of a folder and of every folder under it whose names end in one of `ends`.
    fn files(folder: &Path, ends: &[&str], out: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(folder) else { return };
        for path in entries.flatten().map(|entry| entry.path()) {
            if path.is_dir() {
                files(&path, ends, out);
            } else if path.file_name().and_then(|name| name.to_str()).is_some_and(|name| ends.iter().any(|end| name.ends_with(end))) {
                out.push(path);
            }
        }
    }

    #[test]
    fn no_task_of_a_benchmark_is_in_the_agent() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let lists = lists(&root.join("../bench"));
        if lists.is_empty() {
            return;
        }
        let mut hosts: BTreeSet<String> = BTreeSet::new();
        let mut ids: BTreeSet<String> = BTreeSet::new();
        let mut quotes: BTreeSet<String> = BTreeSet::new();
        for list in &lists {
            // A run of words that many prompts of one list share is the list's boilerplate, not a task.
            let limit = (list.len() / 50).max(2);
            let runs: Vec<BTreeSet<String>> = list.iter().map(|task| words(&task.prompt).windows(SHINGLE).map(|run| run.join(" ")).collect()).collect();
            let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
            for run in runs.iter().flatten() {
                *counts.entry(run.as_str()).or_default() += 1;
            }
            quotes.extend(runs.iter().flatten().filter(|run| counts[run.as_str()] <= limit).cloned());
            for task in list {
                let host = host_of(&task.url);
                // The built-in skills' sites are the person's own services too (`skillset`).
                let skills = crate::skillset::SKILLS.iter().flat_map(|skill| skill.sites.iter()).map(|site| site.trim_start_matches("https://").trim_start_matches("*.").trim_start_matches("www.")).map(str::to_string);
                let own = OWN_SERVICES.iter().map(|service| service.to_string()).chain(skills).any(|service| host == service || host.ends_with(&format!(".{service}")));
                if host.len() >= 6 && host.contains('.') && !own {
                    hosts.insert(host);
                }
                if task.id.len() >= 8 && !task.id.chars().all(|c| c.is_ascii_digit()) {
                    ids.insert(task.id.clone());
                }
            }
        }
        let mut sources = Vec::new();
        files(&root.join("src"), &[".rs", ".md", ".txt", ".json"], &mut sources);
        files(&root.join("../runner/src"), &[".rs"], &mut sources);
        sources.extend(["../app/Sources/App/Agent/AgentDriver.swift", "../app/Sources/App/Agent/PageMap.swift"].map(|name| root.join(name)));
        assert!(sources.len() > 10, "the sources were not found");
        let mut found: Vec<String> = Vec::new();
        for path in &sources {
            let text = std::fs::read_to_string(path).unwrap_or_default();
            for (at, line) in text.lines().enumerate() {
                let low = line.to_lowercase();
                let what = if let Some(host) = hosts.iter().find(|host| names_host(&low, host)) {
                    format!("the address {host}")
                } else if let Some(id) = ids.iter().find(|id| line.contains(id.as_str())) {
                    format!("the task id {id}")
                } else if words(line).windows(SHINGLE).any(|run| quotes.contains(&run.join(" "))) {
                    "the words of a task".to_string()
                } else {
                    continue;
                };
                found.push(format!("{}:{} holds {what}", path.display(), at + 1));
            }
        }
        assert!(found.is_empty(), "the agent holds benchmark tasks:\n{}", found.join("\n"));
    }
}

/// The page scripts see a page as a person does, every document on it at once. A script that asks the top `document` where an
/// element is asks about the top document only, and a form that lives in a frame is then a page with no fields, no options and
/// nothing at the point: a run on a careers site whose whole application was one frame read no required field in eighteen looks,
/// found no option of its lists and took a header for a list. The scripts go down from the top document into its open shadow roots
/// and its frames of the same origin (a frame of another site has the script to itself, `browse/frames.rs`). This test fails the
/// build when a script asks the top `document` for an element instead, unless the line says it means to (`sid:top`, and why).
#[cfg(test)]
mod scripts_see_every_document {
    /// The ways to ask one document for an element.
    const ASKS: &[&str] = &["document.querySelector", "document.getElementById", "document.elementFromPoint", "document.elementsFromPoint", "document.body.querySelector"];
    /// The scripts that run on any page. Those of `skillset` read one site's own pages, whose documents they know.
    const SCRIPTS: &[(&str, &str)] = &[
        ("page.js", include_str!("see/page.js")),
        ("page_choose.js", include_str!("see/page_choose.js")),
        ("page_eval.js", include_str!("see/page_eval.js")),
        ("page_events.js", include_str!("see/page_events.js")),
        ("page_fill.js", include_str!("see/page_fill.js")),
        ("page_find.js", include_str!("see/page_find.js")),
        ("page_forms.js", include_str!("see/page_forms.js")),
        ("page_frames.js", include_str!("see/page_frames.js")),
        ("page_input.js", include_str!("see/page_input.js")),
        ("page_press.js", include_str!("see/page_press.js")),
        ("page_private.js", include_str!("see/page_private.js")),
        ("page_rest.js", include_str!("see/page_rest.js")),
    ];

    #[test]
    fn no_page_script_asks_the_top_document_for_an_element() {
        let mut found: Vec<String> = Vec::new();
        for (name, text) in SCRIPTS {
            // A script this list leaves out is one the test does not read.
            assert!(crate::page::SCRIPT.contains(text), "{name} is not part of the page script");
            for (at, line) in text.lines().enumerate() {
                if ASKS.iter().any(|ask| line.contains(ask)) && !line.contains("sid:top") {
                    found.push(format!("{name}:{}: {}", at + 1, line.trim()));
                }
            }
        }
        let read: usize = SCRIPTS.iter().map(|(_, text)| text.len()).sum();
        assert!(crate::page::SCRIPT.len() - read < 200, "a script of the page is not in the list of this test");
        assert!(found.is_empty(), "a page script asks the top document for an element (go down from it, or say `sid:top` and why):\n{}", found.join("\n"));
    }
}
