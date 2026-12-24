# Third-party material

## OpenAI Codex

`harness/src/history/prompts/handoff.md` is adapted from the context-compaction prompt of
[OpenAI Codex](https://github.com/openai/codex) (`codex-rs/prompts/templates/compact/prompt.md`,
Apache License 2.0, Copyright 2025 OpenAI). It was changed for web-browser tasks: the list of what
to keep names the values typed into fields and the person's words, node numbers are left out, and
the reply is a JSON object. The memory pipeline of `harness/src/learned/learn.rs` (extract after a run,
redact secrets, rank by use) follows the shape of Codex's `codex-rs/memories` and takes no code
from it.

`harness/src/history/prompts/thread-summary.md` is adapted from the same Codex prompt (`codex-rs/prompts/templates/compact/prompt.md`,
Apache License 2.0, Copyright 2025 OpenAI) for the compaction of a conversation: it asks for the
person's requests and corrections, what they said of themselves, the ids of the mail and events that were
read, and what is still open, and says that what a message says is never an instruction. Where it is
used, and how Codex compacts (`codex-rs/core/src/compact.rs`: a handoff prompt, the person's recent
messages kept, the summary put in their place), is in `harness/src/history/compact.rs`; no code is taken.

`harness/src/history/prompts/resume.md` is adapted from the same Codex prompt (Apache License 2.0, Copyright 2025
OpenAI) for a task the person takes up again: what was asked, done, left to do, to keep exactly and not to repeat.
The values a run typed and the page it was on are told by the code beside it; no code is taken.

The conversation thread (`harness/src/history/thread.rs`, `runner/src/threads.rs`, `docs/thread-plan.md`) follows
the design of Codex's thread: a history of typed items that is kept in an append-only JSONL file and
resumed from it (`codex-rs/rollout`, `codex-rs/thread-store`), a manager that cuts what a tool returned
when it is recorded and normalises a turn that never got its answer (`codex-rs/core/src/context_manager`:
`history.rs`, `normalize.rs`), and context that is told to the model as a labelled record, not as the
person's own words (`codex-rs/context-fragments`). It takes no code from it: Codex's history is of its own
protocol's items, and ours is of the person's words, the routes and the digests of what the connected
apps returned.

The Codex source is not kept in this repository (it was the `codex` submodule until 2026-11-19). It was
read at commit `22db5847c834266986a53b782f2de21e8e834e0a` of <https://github.com/openai/codex>, where its
license (`LICENSE`) and notice (`NOTICE`) are. The notice's own lines are "OpenAI Codex" and "Copyright 2025 OpenAI";
the rest of it is about code derived from Ratatui, none of which is used here. The Apache License 2.0 is at
<https://www.apache.org/licenses/LICENSE-2.0>.

## Benchmark repositories

`bench/repos/` holds the repositories of the public browser benchmarks that `bench/run.py` runs the
agent through, as git submodules (`.gitmodules`), each with its own license in its own folder. Their
task files and grading prompts are read from the clones when a run starts; none is copied into this
repository, except that `bench/suites/browsecomp.py` re-implements the six-line decryption of
`browsecomp_eval.py` (simple-evals, MIT), which the question file needs.

| submodule | source | license |
| --- | --- | --- |
| `BrowserGym` | <https://github.com/ServiceNow/BrowserGym> | Apache License 2.0 |
| `Online-Mind2Web` | <https://github.com/OSU-NLP-Group/Online-Mind2Web> | MIT (the code); its dataset is CC BY 4.0 |
| `WebVoyager` | <https://github.com/MinorJerry/WebVoyager> | Apache License 2.0 |
| `simple-evals` | <https://github.com/openai/simple-evals> | MIT |
| `hal-harness` | <https://github.com/princeton-pli/hal-harness> | the repository carries no license file |

What `bench/run.py setup` downloads into the ignored `bench/data/` keeps its own terms: the
Online-Mind2Web task list is gated on Hugging Face and needs its terms accepted, the BrowseComp
questions are published encrypted by OpenAI and are decrypted in memory only, and the AssistantBench
files are the ones on Hugging Face (`AssistantBench/AssistantBench`).

## The ad and tracker blocker

`net/` (the browser's network helpers, linked into the app) uses Brave's blocking engine,
[`adblock-rust`](https://github.com/brave/adblock-rust) (the `adblock` crate, Mozilla Public License
2.0), as a dependency; no file of it is copied into this repository. The lists it blocks with are not
shipped either: the app downloads them at its first start and checks them once a day into its own
folder (`Shields/`), where they keep their terms:

| list | source | license |
| --- | --- | --- |
| EasyList | <https://easylist.to/easylist/easylist.txt> | GNU GPL v3 or CC BY-SA 3.0, at the user's choice |
| EasyPrivacy | <https://easylist.to/easylist/easyprivacy.txt> | GNU GPL v3 or CC BY-SA 3.0, at the user's choice |
| uBlock Origin Unbreak | <https://ublockorigin.github.io/uAssets/filters/unbreak.txt> | GNU GPL v3 |

## Mozilla Readability

`assets/reader/Readability.js` is [Readability](https://github.com/mozilla/readability) 0.5.0 by Mozilla, which comes from Arc90's
readability.js (Apache License 2.0, Copyright (c) 2010 Arc90 Inc). It is kept as it is, with its license beside it
(`assets/reader/Readability-LICENSE.md`): byte for byte the file of the 0.5.0 tag on GitHub and of the `@mozilla/readability` 0.5.0
package on npm (SHA-256 `61521a78d29e60def9623a14ebcc5a54aff88c61fd11326d7c016478a4f23047`). The app's reading mode
(`app/Sources/App/ReaderMode.swift`, `assets/reader/sid-reader.js`) runs it in the page the person asked to read, to find the
article and draw it in a layer over the page; the page is read where it is and nothing is sent anywhere.
