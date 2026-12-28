# Sid Harness

A Rust browser-agent library extracted from [Sid Browser 2.75.1](https://github.com/sid0709/sid-browser/commit/4b87bf30adbc35a787ec59053980fa61663b00ec). The harness plans, verifies, and remembers. The host supplies the browser and model and performs connected-tool calls. The [license](LICENSE) and [third-party notices](THIRD_PARTY.md) are included.

## Quick start

Four integration tests use installed Chrome to read a price, follow a link, submit a form, and read two pages out of sight. They require Node.js and Chrome and use a scripted model. The run's browser in them is the harness's own (`browse::Tab`, with its page script); Chrome, through Playwright, is only the platform's page (`tests/chromium.rs`), as CEF is in Sid's app.

```sh
npm ci --prefix tests/browser
cargo test --test browser_tasks
```

## Installation

```toml
[dependencies]
sid-harness = "0.3.0"
```

With sibling checkouts, use `sid-harness = { path = "../sid-harness" }` during development.

## Browser and model ports

Start with `Config::default()` and provide implementations of `ports::Browser` and `ports::Model`.

```rust,ignore
use sid_harness::{
    profile::Profile,
    run::{Agent, Config, drive},
    task::{Mode, Task},
};

let mut task = Task::new("Enter the name and submit the form.");
task.mode = Mode::Hybrid;
let agent = Agent::new(Config::default(), Box::new(model));
let id = agent.start(task, Profile::default());
let step = drive(&agent, &id, &mut browser)?;
println!("{:?}", step.answer);
agent.end(&id);
```

- `Browser::observe` returns an `Observation` with a viewport, screenshot, optional page map, and focus. Screenshot coordinates and viewport dimensions use the same pixel space. The page map numbers what is on the page; a thing keeps its number for as long as the page holds it, and one that is new gets a number no other had.
- `Browser::act` runs the supplied actions in order and returns an `ActionResult` with each action's ID. `Mode::Image` uses screenshots, `Mode::Dom` uses the page map, and `Mode::Hybrid` uses both.
- `Model::complete` receives the prompt and reply schema. Return structured JSON in `ModelResponse.content`. A working answer carries actions, for example `{"status":"working","message":"Entering the name.","then":[{"act":"type","text":"Jane"}]}`. A final answer uses `status: "done"`; page-derived answers include supporting lines in `source`. The parts whose order matters have names that the alphabet puts in that order (`analysis` first, `then` last, an action's `act` before its other fields), since some providers hold a model to the alphabet's order and not to the schema's (`llm/model/wire.rs`); an answer under the harness's own names for them (`observation`, `actions`, `kind`) is read as well.
- On a key, the driving model answers at once, and thinks before each step only when the app turns it on (`conduct::KeyClients::thinking_driver`). The models that step in when it is in trouble think always (`conduct::options::THINKING`).
- `Agent::with_decider` adds a model for typed checks. `OpenRouter` is a model adapter supplied by this crate. Its `for_openai()` method selects the native OpenAI API format.

For a live UI, call `agent.step(&id, observation)` after each look and include the previous batch's results in the next observation. `Step::milestones` carries the current plan. `NeedPerson` can be resumed with `agent.resume(&id)` once the person is ready. Call `agent.end(&id)` after retaining any report you need.

## When the driving model fails

- A driving model that fails (a request nothing answers, a reply that never parses) leaves the step to the model given to `Agent::with_stand_in` (with none, to that of `Agent::with_escalation`), once, instead of ending the run, and from its second failure in a row it rests for some steps while that model drives; when that fails too the error names both. With none given, the run ends as it did.
- A call that waited `recover::SLOW_ATTEMPT` for nothing is not sent again as it was (`recover::with_retries_unless_slow`, used by `OpenRouter`); a quick failure still is. `Error::timed_out` says whether no answer came in time.
- The history keeps the first JSON object of each reply, the one the run acts on, and not the stray text a model may send after it; the trace keeps all of it.

## What a step is told

- **Rules:** the system prompt holds what every step needs, in general words: no service, no kind of task, no example of one (`src/llm/prompts`, one set of parts for both ways of seeing the page). A test holds its length.
- **Guides:** what only some pages need comes once, with the first look that calls for it: how a form is filled in, how to sign in, how a script is written, what a table from many pages is made of (`prompt::Guide`). The page's structure, its address and the run's last actions say when, so no model is asked and no look waits. A guide stays in the history past a fold.
- **The page:** sent whole once, then by what has changed on it (`page::Written`): `~` a line that reads otherwise now, `+` a new one, and what is gone, always against the one map that stands whole in the history. It is sent whole again when half of it differs, when the step that holds the map is folded away, and when a plan named what is not there.
- **The order of a look:** first what the history keeps of it (what became of the actions, the notes, what was read out of sight), then the page, then what holds for this look alone (the filled-in fields, the model's own notes). So each request repeats the one before it but for its end, and a provider reads what it was sent before from its cache. What changes in the instructions while the run goes on is told with the look it comes with, and the instructions stay as they were first sent (`engine/run/standing.rs`).
- **The model's notes:** what it writes after a "+" is added to them, and anything else takes their place (`model::noted`), so that it does not write all of them at every step.
- **The history:** `Config::history_tokens` is its own, whatever the rules, the person's files and the tools take beside it, and `Config::history_read_back` where the provider reads it back. A fold makes all that follows it new, so it is put off until its summary is written, and an old map stays where it was sent until then.

## The fastest way to an end

- The system prompt tells every run, as knowledge that holds for any site, that a page that is driven is the slowest way to anything (each step is a look and a decision, and each page opened costs its load), and the order of the ways: a direct call (a connected tool, or the person's own signed-in session) before pages read out of sight (`read_pages`: up to 40 at once, whole) before the web search before driving the page, with the independent work of a task taken in one go (all the addresses in one `read_pages`, the pages that need clicks each in a tab opened together). It is told too that a write that waits for the person's yes can wait long and that a page that can only be added to keeps every draft, so a result is written once, finished, and checked against what the request says it is to hold; that what says how the work ended (a summary, a status, a mark of done) is written last; and that a page written wrong is mended where it stands (with the tool that changes what the run wrote, when there is one) and not left with a correction beside it. Nothing of this is written for a site.
- What one plan can do needs no second look. Searches planned together open the first in the tab and read the others beside it; tab actions and reads out of sight follow one another; and tool calls planned with actions are made right after them, with no model call in between, when every action went well (`engine/tools/after_plan.rs`: else the model is told that they were not made, and why). A planned wait is over once the page has changed and stands still again (`browse/rest.rs`).
- A search or a filter that shows nothing is tested before "none" is an answer: the run loosens one condition at a time until the query finds something, and reads that condition on the items. The checker of a "done" asks for the same. (A date filter that did not count its last month showed none of four papers, and a run reported "0", 2026-12-23.)
- Pages read out of sight are told whole (the 30 KB a look used to give them, shared between the pages, cut each of three spec pages to a third of it, and a run opened the pages one by one instead). When the model's provider says the request does not fit (`ErrorKind::ContextWindow`), they are told less: 120 KB in all, then 30 KB, with a line that says the rest did not fit.
- A page with no map in DOM mode (a page that builds itself after it loads: a run was ended at the first look of a store page that drew itself a moment later) is waited for as a page that is loading is, then told to the model with its picture and the other ways (the address read out of sight, another page, a search). The run ends for it only when the looks at such pages go on (three told, then the end).
- The writes a request asks for are allowed once, at the start, for the whole task, and the run goes on reading while the person answers (a run was held 15 minutes at its first write, with nothing left to read, for a person who was at another task). The sheet says whether the request writes with the connected tools (`writes_with_tools`), and `Task::writes_with` names the tools that reach where it writes. The host asks `Agent::offer_tool_grant(id, port)` (`ToolPort::writes` says which tools change something) and shows the question it returns: a question for leave (`Question::grants`, so `needs_decision()`), which an app that has the "Allow for this task" card for the irreversible kinds shows with no change. A yes lets the calls through (`Agent::resolve_approved_read` makes them with no question); a no refuses them for the task and tells the run so, and a run that goes on asking is ended as one that asks for a withdrawn tool is. A write that comes before the answer waits on the same question, which is the person's one card for it, and the answer settles the rest of the task. A request is read in 15 to 35 seconds by a model that thinks, so a run that goes by tools does not wait for it: `Agent::apply_checks` tells the run what the request asks for when it is read, and the host asks then.
- `intake::apply_checks` gives a run that goes by tools what its end is checked against (when it is done, what the request asks for, what to watch out for) and the line that names the tools that reach the site the request is about, and none of the steps the request lays out: `apply` is for a run on pages.

## Human verification

- The built-in skills `captcha`, `hcaptcha` and `cloudflare-turnstile` have a switch each; the host decides whether they start on (Sid starts every built-in skill on). When the skill for a check is on and the task runs in Auto mode, the harness lets the model solve an interactive check itself instead of handing it to the person: the model sees the box or challenge on its look, ticks the box, chooses the pictures or types the characters, and presses the verify button. The skill text says how. The check may be a provider's widget or a page's own picture and characters field.
- The driving model reads a picture challenge with the `captcha` action: give the picture's node (or null for the whole screen) and, for a picture challenge rather than characters, a short question. The harness crops that picture and asks the separate CAPTCHA model (`Models::captcha`, or `Agent::with_captcha_model`); its answer comes with the next look, and the driving model still types the characters or clicks the pictures itself. The CAPTCHA model therefore runs only when the run asks it to read, not on every step the check is visible. Sid chooses it in Settings under the `captcha` role, defaulting to `google/gemini-4-neon`.
- After two tries that did not pass, the model leaves the check, does all else the task asks, and then stops at it for the person.
- A check the site says it is still running is waited on without a model call. If it turns into an interactive challenge (or stops saying it is running), the page goes back to the model with a note so it can solve it.
- In Ask and step-by-step modes, or when the model cannot solve the check, a stop with reason `captcha` hands it to the person as before, and the run resumes when the check clears. The check's form input is kept throughout.

## Resource activity and connected tools

- Supply approved saved answers in `Profile::vault` and selected skills in `Task::skills`. The agent explicitly opens these by ID. Each successful open appears in `Step::resource_events`, including repeated opens. `Agent::report` returns the cumulative activity.
- Supply tool metadata in `Task::tools` and implement `ports::ToolPort` in the host. A choice is checked against the catalog before the step exposes an approval question. `drive` returns when an approval is needed. Pass the person's decision and the question ID to `Agent::resolve_tool`.
- `Agent::resolve_tool` emits a start event and then an outcome event through its callback. A declined call never reaches the port. The host owns credentials and controls which result text can go back to the model.
- A tool is a shortcut to the end, never the only way to it, and the harness treats every tool so, whatever the site or the host. `Tool::reaches` names the sites (registrable domains) whose pages a tool stands in for: a run does not begin on such a site, its first step to one of its pages is held back once with the tools' names, and when the tool fails the pages are the way. A tool that fails is told what to do next (change the call once if its answer says what to change or to try again, else reach the same end through those pages, or another way for a tool that reaches no site, and look at the destination first so that nothing is written twice). One that fails the same way twice, or three times with no answer between, is withdrawn for the run: a call of it is refused at once, the person is not asked and the port is not called, tools of one site that fail with the same words are withdrawn together, a withdrawn tool's note allows one web search to learn why or how the page does the step, and a run that goes on asking for it is ended. Nothing of this is written for a site: put the reason in the `Err` text of `ToolPort::call` (an HTTP status, an error name and message) and it reaches the model, and a repeat of it is what the harness counts as one cause.
- What a connected tool returned counts as what a page shows, for every check that reads the page: the end-of-run check, and the audit of what the model says it saw at a look (a run that works through its tools has a page with nothing on it, and its reports are checked against the tools' results too). A tool's answer is given whole, to the model and to the checks: the harness sets no size on it, since how much of an answer is wanted is for the tool and the model to say (a cut at 8000 characters hid the row a run was looking for, and the line that said the list went on). Only when the model's provider says that the request does not fit (the clients of this crate read the provider's words as `ErrorKind::ContextWindow`, `Error::says_prompt_too_long`, and a host's clients should too) does the run fold its history, and then cut the longest answer of a tool, to 40000 characters and then to 4000, with a line that says how long it was; what the history keeps of that look is the cut. Put what says an answer is partial (a total, a note) before its rows in what `ToolPort::call` returns, since the end is what a cut takes.
- A model can report how a readable vault note or a recalled answer informed a step. A memory event has an optional `purpose` and `related` skill or tool reference. Show a relationship once the other resource has its own activity in the run. Hosts that answer chat outside the harness can validate the same report with `MemoryUse::events`.
- Events contain display metadata and sequence numbers. The contents of memories, credentials, tool arguments, and tool output are kept out of events. A skill changes the agent's available guidance. The host's tool catalog and the person's approvals grant the authority to call tools.

## Verification

```sh
cargo test --lib
cargo test --test browser_tasks --test skill_pages --test form_controls --test chromium_port --test benchmark
node --test src/see/*.test.mjs
python3 -B examples/benchmark/test_bu_bench.py
```

The browser tests drive installed Chrome with models that are told what to say: they need no key and reach no site.

`examples/benchmark` measures how well Sid does. It carries out the tasks of a public benchmark on the open web, as Sid does a request typed in its chat, and has the benchmark's own judge score them. `bu_bench.py` there says how; its model calls are paid.
