# Sid Harness

A Rust browser-agent library extracted from [Sid Browser 2.75.1](https://github.com/sid0709/sid-browser/commit/4b87bf30adbc35a787ec59053980fa61663b00ec). The harness plans, verifies, and remembers. The host supplies the browser and model and performs connected-tool calls. The [license](LICENSE) and [third-party notices](THIRD_PARTY.md) are included.

## Quick start

```sh
cargo run --example fake_run
```

The example uses a fake browser and model. Three integration tests use installed Chromium to read a price, follow a link, and submit a form. They require Node.js and Chrome and use a scripted model.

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

### Verify a local package

```sh
cargo package
tar -xzf target/package/sid-harness-0.3.0.crate -C examples/harness-consumer/vendor/
cargo run --manifest-path examples/harness-consumer/Cargo.toml
```

The consumer prints `Read from sid-harness: Sid Harness Demo` after observing a page, opening a link, and returning its title.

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

- `Browser::observe` returns an `Observation` with a viewport, screenshot, optional page map, and focus. Screenshot coordinates and viewport dimensions use the same pixel space. The page map numbers the visible controls from 1.
- `Browser::act` runs the supplied actions in order and returns an `ActionResult` with each action's ID. `Mode::Image` uses screenshots, `Mode::Dom` uses the page map, and `Mode::Hybrid` uses both.
- `Model::complete` receives the prompt and reply schema. Return structured JSON in `ModelResponse.content`. A working answer carries actions, for example `{"status":"working","message":"Entering the name.","actions":[{"kind":"type","text":"Jane"}]}`. A final answer uses `status: "done"`; page-derived answers include supporting lines in `source`.
- `Agent::with_decider` adds a model for typed checks. `OpenRouter` is a model adapter supplied by this crate. Its `for_openai()` method selects the native OpenAI API format.

For a live UI, call `agent.step(&id, observation)` after each look and include the previous batch's results in the next observation. `Step::milestones` carries the current plan. `NeedPerson` can be resumed with `agent.resume(&id)` once the person is ready. Call `agent.end(&id)` after retaining any report you need.

## When the driving model fails

- A driving model that fails (a request nothing answers, a reply that never parses) leaves the step to the model given to `Agent::with_escalation`, once, instead of ending the run; when that fails too the error names both. With none given, the run ends as it did.
- A call that waited `recover::SLOW_ATTEMPT` for nothing is not sent again as it was (`recover::with_retries_unless_slow`, used by `OpenRouter`); a quick failure still is. `Error::timed_out` says whether no answer came in time.
- The history keeps the first JSON object of each reply, the one the run acts on, and not the stray text a model may send after it; the trace keeps all of it.

## Resource activity and connected tools

- Supply approved saved answers in `Profile::vault` and selected skills in `Task::skills`. The agent explicitly opens these by ID. Each successful open appears in `Step::resource_events`, including repeated opens. `Agent::report` returns the cumulative activity.
- Supply tool metadata in `Task::tools` and implement `ports::ToolPort` in the host. A choice is checked against the catalog before the step exposes an approval question. `drive` returns when an approval is needed. Pass the person's decision and the question ID to `Agent::resolve_tool`.
- `Agent::resolve_tool` emits a start event and then an outcome event through its callback. A declined call never reaches the port. The host owns credentials and controls which result text can go back to the model.
- A model can report how a readable vault note or a recalled answer informed a step. A memory event has an optional `purpose` and `related` skill or tool reference. Show a relationship once the other resource has its own activity in the run. Hosts that answer chat outside the harness can validate the same report with `MemoryUse::events`.
- Events contain display metadata and sequence numbers. The contents of memories, credentials, tool arguments, and tool output are kept out of events. A skill changes the agent's available guidance. The host's tool catalog and the person's approvals grant the authority to call tools.

## Verification

```sh
cargo test --lib
cargo test --test browser_tasks
```

The imported engine has known unit test failures against this standalone checkout. The Chromium tests run with a deterministic model and use no model API credentials.
