# sid-harness

[Sid Browser 2.75.1 (`4b87bf30`)](https://github.com/sid0709/sid-browser/commit/4b87bf30adbc35a787ec59053980fa61663b00ec)에서
분리한 브라우저 에이전트의 Rust 라이브러리입니다. 에이전트는 [소스 코드](src)에서 계획을 세우고 결과를
검증하며, 호스트가 연결한 브라우저가 페이지를 보고 행동을 수행합니다. Chrome 확장, Sid 앱,
Chromium 엔진, Gmail·MCP 연결은 이 라이브러리의 빌드 의존성이 아닙니다.

Cargo 패키지 이름은 `sid-harness`, Rust 코드에서 사용하는 이름은 `sid_harness`입니다.
현재 등록된 버전은 [crates.io의 0.1.1](https://crates.io/crates/sid-harness)입니다.
Rust 1.96에서 빌드와 실행을 확인했습니다.
원본 [라이선스](LICENSE)와 [제3자 고지](THIRD_PARTY.md)는 그대로 포함합니다.

## 빠른 시작

저장소 루트에서 다음 명령을 실행하면 테스트용 브라우저와 모델로 실행 흐름을 확인할 수 있습니다.
실제 브라우저나 모델 API 키는 필요하지 않습니다.

```sh
cargo run --locked --example fake_run
```

## 브라우저와 함께 시험하기

엔진이 실제 Chromium을 지시대로 움직이는 시험은 세 가지입니다. 상점에서 가격을 읽고, Docs 링크를 열어 제목을 읽고, 주문서에 이름과 이메일을 입력한 뒤 전송합니다. 모델은 시험용으로 페이지 내용을 읽고, 클릭과 입력은 컴퓨터에 설치된 Chrome이 수행합니다.

```sh
npm install --prefix tests/browser
cargo test --locked --test browser_tasks -- --nocapture
```

각 시험은 `Done`과 페이지에서 읽은 문장으로 끝납니다. 이 명령은 API 키 없이 실행되며, Chrome과 Node.js가 필요합니다.

## 다른 프로젝트에서 가져오기

crates.io에 올라간 버전은 다음처럼 사용합니다.

```toml
[dependencies]
sid-harness = "0.1.1"
```

같은 컴퓨터의 소스 트리를 직접 보려면 두 프로젝트가 같은 상위 디렉터리에 있을 때 다음을 사용합니다.

```toml
[dependencies]
sid-harness = { path = "../sid-harness" }
```

Rust 코드에서는 `use sid_harness::run::{Agent, Config};`처럼 가져옵니다.

### 로컬 패키지 만들기

아래 명령은 `.crate` 파일을 만들고 별도의 예제 프로젝트에서 불러옵니다. 이 명령 자체는
crates.io에 업로드하지 않습니다. 이미 공개된 버전은 위의 `sid-harness = "0.1.1"`으로 가져옵니다.

```sh
cargo package --locked --target-dir target
tar -xzf target/package/sid-harness-0.1.1.crate -C examples/harness-consumer/vendor
cargo run --locked --manifest-path examples/harness-consumer/Cargo.toml
```

`Read from sid-harness: Sid Harness Demo`가 나오면 별도의 Cargo 프로젝트가 아카이브를
풀어 가져온 엔진으로 페이지 관찰 → 이동 → 결과 반환까지 수행한 것입니다. Cargo 의존성이
캐시에 있다면 각 Cargo 명령에 `--offline`을 추가할 수 있습니다.

다른 프로젝트에서 아카이브를 사용하려면 그 프로젝트의 `vendor/`에 압축을 풀고,
`Cargo.toml`의 경로를 `sid-harness = { path = "vendor/sid-harness-0.1.1" }`로 지정합니다.

## 유지보수와 테스트

이 저장소에는 Sid Browser 앱의 Swift 드라이버가 없습니다. 앱의 Swift 파일을 검사하는
기존 테스트 한 개를 제외하고, 나머지 테스트는 다음 명령으로 실행합니다.

```sh
cargo test --locked -- --skip scripts_see_every_document::no_driver_script_asks_the_top_document_for_an_element
```

원본 2.75.1에서도 Rust 1.96으로 실행 시 실패한 테스트 19개가 있으며, 패키지 분리 과정에서
엔진이나 테스트 로직은 변경하지 않았습니다.

## 다른 브라우저에서 쓰는 법

처음에는 `Config::default()`를 그대로 씁니다. 엔진의 정확도에 연결된 한계값이라, 문제를 보기 전에는 바꾸지 않습니다. 친구 프로젝트가 준비할 것은 브라우저와 모델 두 개입니다.

```rust
use sid_harness::ports::{Browser, Model};
use sid_harness::profile::Profile;
use sid_harness::run::{self, Agent, Config};
use sid_harness::task::{Mode, Task};

let agent = Agent::new(Config::default(), Box::new(model)).with_decider(Box::new(decider));
let mut task = Task::new("주문서에서 이름을 입력하고 보내 줘.");
task.mode = Mode::Hybrid;
task.persistence.max_steps = 30;

let id = agent.start(task, Profile::default());
let step = run::drive(&agent, &id, &mut browser)?;
agent.end(&id);
```

`step.status`는 `Working`, `Done`, `NeedPerson`, `Stuck` 중 하나입니다. `step.answer`가 페이지에서 읽은 결과이고, `step.actions`는 브라우저가 실행할 클릭·입력입니다.

### 브라우저가 받을 값

`Browser::observe`는 현재 화면의 `Observation`을 반환합니다.

- `url`, `title`
- `viewport`: 화면의 너비·높이·스크롤 위치. 스크린샷을 쓸 때 이미지 크기와 같아야 합니다.
- `screenshot`: `data:image/jpeg;base64,...` 또는 `data:image/png;base64,...`
- `page`: DOM이나 Hybrid 모드에서 제어 요소의 `PageMap`. 각 요소는 1번부터 번호, 역할, 이름, 화면 좌표를 가집니다.
- `focus`: 지금 입력을 받는 요소. 입력이 도달했는지 엔진이 이 값으로 판단합니다.

`Browser::act`는 엔진이 준 `Action` 배열을 순서대로 실행하고, 각 행동의 `id`를 그대로 넣은 `ActionResult`를 반환합니다. 행동의 `kind`는 `click`, `type`, `key`, `scroll`, `navigate`, `wait`입니다. 좌표는 모델이 본 화면의 픽셀입니다.

`Mode::Image`는 스크린샷만, `Mode::Dom`은 페이지 맵만, `Mode::Hybrid`는 둘 다 사용합니다. Sid Browser와 같게 시작하려면 `Hybrid`를 씁니다.

### 모델이 반환할 값

`Model::complete`가 받는 `ModelRequest.messages`에는 엔진이 만든 화면 설명과 페이지 맵이 들어 있습니다. 반환하는 `ModelResponse.content`는 다음 형태의 JSON 문자열입니다.

```json
{
  "status": "working",
  "message": "이름을 입력합니다.",
  "actions": [{ "kind": "click", "target": 3 }, { "kind": "type", "text": "Ada Lovelace" }]
}
```

작업을 마치면 `status`를 `done`으로 하고, `answer`와 페이지에 실제로 있는 문장을 `source`에 넣습니다. 모델이 좌표를 직접 계산하기보다 DOM 모드에서는 `target`에 페이지 맵의 번호를 넣는 방식이 안전합니다. 엔진이 그 번호를 화면 좌표로 바꿉니다.

OpenRouter를 그대로 쓰려면 `sid_harness::openrouter::OpenRouter::new(api_key, model, "https://openrouter.ai/api/v1", "none", Box::new(UreqTransport::default()))`를 모델로 넘깁니다. OpenAI 자체 API는 그 결과에 `.for_openai()`를 호출합니다.

화면이 기대와 맞는지 검사하는 별도의 모델이 있으면 `Agent::with_decider`로 연결합니다. 이 모델은 계획을 세우지 않고 예·아니오로만 답합니다. 없으면 엔진이 구동 모델의 답만으로 진행합니다.

### 처음부터 바꿀 설정

| 값 | 기본값 | 의미 |
|---|---|---|
| `Task::new(goal)` | 없음 | 사람이 말한 지시. 목표를 여기에 적습니다. |
| `task.mode` | `Image` | `Hybrid`를 권장합니다. |
| `task.persistence.max_steps` | 150 | 한 작업의 최대 관찰 횟수입니다. |
| `task.start_url` | 없음 | 현재 탭에서 시작합니다. 주소가 있으면 브라우저가 먼저 엽니다. |
| `Config.max_actions` | 30 | 모델이 한 번에 계획할 수 있는 행동 수입니다. |
| `Config.max_stale` | 6 | 화면이 이 횟수만큼 그대로면 막힌 것으로 종료합니다. |
| `Config.done_confirm` | 0.7 | 검사 모델이 완료로 볼 최소 확률입니다. |
| `Config.answer_waits` | false | 채팅으로 사용자 답을 기다릴 때 true로 둡니다. |

진행 상황을 직접 보여 주려면 `drive` 대신 `agent.step(&id, observation)`을 한 번씩 호출합니다. 다음 관찰의 `results`에 직전 `step.actions`의 결과를 넣습니다. `NeedPerson`이면 사용자가 로그인이나 사람 확인을 끝낸 뒤 `agent.resume(&id)`를 호출하고 새 화면으로 이어갑니다. 작업이 끝나면 `agent.end(&id)`로 세션을 지웁니다.

전체 호출 순서는 패키지에 포함된 [`examples/fake_run.rs`](examples/fake_run.rs)에 있습니다. Chrome으로 가격 읽기, 링크 열기, 주문서 작성을 실행하는 코드는 [`tests/browser_tasks.rs`](tests/browser_tasks.rs)에 있습니다.

Gmail·Calendar·MCP 호출과 인증 토큰은 호스트의 도구 계층이 담당합니다. Sid 소스 체크아웃의
`connect/`와 `runner/src/apps.rs`가 참고 구현입니다. `Task::new`의 스킬 목록은 비어
있습니다. 호스트가 선택한 `SKILL.md`를 `Task::skills`에 넣을 수 있지만, 스킬은 작업 요령을
제공할 뿐 도구 권한을 부여하지 않습니다. 이 패키지의 사람 확인(CAPTCHA) 안내는 브라우저를
사용자에게 넘기도록 되어 있습니다.

## Layout

`src/` is grouped by what a module is for; each folder's `mod.rs` says so in a line. A module keeps the
path it had before the grouping (`sid_harness::run` and `sid_harness::engine::run` are the same module), through
the `pub use` lines of `lib.rs`.

| Folder | What is in it |
| --- | --- |
| `engine/` | the loop: `run`, `session`, `state`, `gate`, `recover`, `progress`, `task` |
| `see/` | reading the page: `page`, `observe`, `change`, `map`, `anchor`, `mark`, `focus` |
| `act/` | doing and checking: `action`, `verify`, `check`, `pointcheck`, `review`, `todo`, `ledger` |
| `history/` | what the run remembers: `memory`, `fold`, `summary`, `compact`, `thread` |
| `llm/` | the driving model: `model`, `openrouter`, `prompt` |
| `start/` | before a run: `intake`, `route`, `lookup`, `queries` |
| `person/` | what the person gave: `profile`, `vault`, `grants` |
| `learned/` | what runs keep for the next one: `learn`, `recipes`, `plans` |
| `record/` | what is written down: `trace`, `report` |

`ports.rs` (the traits the harness is written against) and `testing.rs` (the fakes for the tests) stay at
the top. A folder's `prompts/` and `fixtures/` sit beside the modules that include them.

## The idea

Two models, and the harness between them and the browser:

- **The driving model** plans and recovers. It is the only one that ever decides what to do. It
  reads a screenshot (or a survey of the whole page) and answers with a status, a line for the
  person, and a plan of actions, each with the control it aims at and what the screen should show
  once it has run.
- **The decision model** answers yes-or-no questions with probabilities and no prose, cheaply and
  quickly: does the screen show what the plan expected, does the field show what was typed, is
  the point on the control the label belongs to, does the page show the task done. It never
  plans; it only lets a plan go on without the driving model, or hurries a correction.
- **The harness** observes, verifies, remembers, and decides when the run is done, stuck, or
  needs the person. Verification never blocks execution: a plan goes on while the last batch is
  being checked, and reviews run on their own threads.

Everything is measured in the screenshot the model was shown: a point is a pixel of that image,
and the browser scrolls to the screen a point was measured on before acting. The one thing read
from the page rather than the picture is which control has focus, to tell whether a click
reached its control.

The harness holds no credentials. Sign-ins are the browser side's business.

## The parts

```
                  ┌──────────── Agent ──────────────────────────────────────────┐
  Observation ───►│ observe ─ stall ─ intervene ─ memory ─ model ─ gate ─ act ─ │───► Step
  (screenshot,    │                                              │               │    (actions,
   survey, focus, │                 verify (checkpoint) ◄────────┘               │     status,
   results, notes)│                 review (zones, threads)                      │     questions,
                  │                 todo / map / report / trace                  │     report)
                  └──────────────────────────────────────────────────────────────┘
        ▲                                                                            │
        │                       Browser (app over its socket)                        │
        └──────────────────────── observe(survey) / act(actions) ◄───────────────────┘
```

### Intake (`intake.rs`)

A request in plain words names neither where to start nor what "done" looks like. Before the
run, the driving model is asked once, with no screenshot, for the sheet the run works from: the
site the request means (`start_url`), what the screen will show when it is done (`done_when`),
how to go about it (`approach`, a few conditional lines: "if a sort control is in view, sort by
it before taking the top row") and what tends to go wrong (`watch_out`), what the request itself
permits among the actions that cannot be taken back, and whether to push through whatever
comes. The approach is where the thinking happens before the run, which a driving model without
reasoning of its own will not do mid-run; it is written as conditions on what the screen shows,
with no invented addresses or button names, since the site was not seen. It fills only what the
task was not given; the goal stays in the person's words. The runner and the kit call it when a
task has no `url:`, `done_when:` or `approach:` line.

### Ports (`ports.rs`)

The three traits the core is written against, each replaceable, none naming a provider or a
browser: `Model` (`complete(request) -> response`), `Decider` (`decide(decision) -> verdicts`)
and `Browser` (`observe(survey) -> Observation`, `act(actions) -> results`). The traits are
synchronous; work that must not wait runs on its own thread. `openrouter.rs` is the one driving
model client shipped; the runner adds a Decisions API client for the decision model.

### The loop (`run.rs`)

`Agent` holds the config, the models and the live sessions. `start(task, profile)` opens a
session; `step(id, observation)` answers one look with a `Step`; `drive(agent, id, browser)`
runs look, step, act, look until the run is over. The person reaches a running session through
`say` (a message), `answer` (to a question), `allow` and `forbid` (an irreversible kind), and
`resume` (another budget of steps after the limit).

One step, in order:

1. **Observe.** The screenshot must be the size the viewport says, or every point would land
   elsewhere. The reviews of the last plan's zones that ended are taken in. A click that reached
   no control is turned into guidance for the model (`focus.rs`). The results of every action sent
   since the model last looked are read: whether the click that sends the page went through, and
   whether the page refused it.
2. **Stall checks.** A screen that did not change for `max_stale` steps, or a plan refused whole
   the same way for `max_failed_steps` steps, ends the run as stuck before another model call.
   `change.rs` tells a changed page from a blinking caret without a model.
3. **Intervene.** A message from the person stops a plan that was running on its own, so the model
   changes course with the words in front of it.
4. **Continue the plan.** When the checker confirmed the screen after the last batch, the next
   batch goes out here, without the driving model.
5. **Memory and model.** The history is folded and compacted to budget (`memory.rs`); the prompt
   (`prompt.rs`) and the reply schema (`model.rs`) are built; the model answers; a reply that does
   not parse gets one repair call, a transport failure a retry with backoff, a context overflow a
   compaction and a retry (`recover.rs`).
6. **Gate.** The one place the harness may stop, change or question the plan (`gate.rs`).
7. **Act.** The first batch of the plan goes to the browser; the rest waits on its checkpoint.
8. **Verify, to-do, map, trace.** What the screen should show after the batch is kept for the
   checker; the to-do list and the map of the page are updated; the step is written to disk.

### Plans and batches (`action.rs`, `model.rs`)

The model plans a whole screen, or a whole page from a survey, at once. The plan is cut into
batches at every action with a `check` (what the screen should show once it has run), and at
most `unchecked_actions` actions run without one. Points are checked against the screenshot
before anything is sent: a point off the picture, text that types nothing, an unknown kind, are
refused with a reason the model reads next step (`Step::dropped`).

A click that commits (sends, pays, posts, deletes, makes an account, goes on to the next step) is a
batch of its own: it goes out after the screen was checked against what came before it, and not
after an action that failed (`verify.rs`: typing that reached no control does not stop its batch,
but it holds the click). Several fields filled in one batch are checked together, by the values
they hold; that each box was focused in turn is not part of that sentence, since the next click
ends it. When every part of such a check is the harness's own and holds on the map, no model is
asked. With no checker (no decision model, or its checks turned off after a failed call) the click
that commits is cut from the plan unless it is the first action: the model looks first, since no
one would see that the typing before it went in.

The kinds of action: `click`, `double_click`, `triple_click`, `right_click`, `hover` (each with
optional held `modifiers`), `drag` along a `path` of points (a slider, a card to another column,
a sweep over text, a stroke on a canvas), `type` into the focused control, `key` (one key or a
chord, `Enter`, `Control+a`), `scroll`, `upload` (the browser intercepts the file picker and the
harness names the task's file: the gate takes an upload that names none or an unknown one out of
the plan before the click unless one file is the obvious one, and holds a file the person asked to
be asked about), `wait`, `navigate` to an address and `back`, `choose` an option
of the focused native dropdown by its text (the dropdown's menu is the system's own, which no
screenshot shows, and typing into it jumps to the first option that starts with the letters),
and `survey` (a request to the harness, not the browser: the next look is the whole page).

A "done" names its `proof`: what on the screen shows the task done and where. The gate puts
that in the checker's question, so a page that shows the state the task asked for in other
words than the task's is not sent back for the words; and a "done" that is sent back holds any
`back` or `navigate` on the next look, since the proof belongs on the page the model called done.

### Verification (`verify.rs`, `review.rs`, `pointcheck.rs`)

- **Checkpoint.** After a batch, the decision model reads the screenshot against the batch's
  `check`, together with what the page itself reports (the focused control, the address, what
  became of the actions, the browser's notes): a focus or a key the page took is in no picture.
  It answers two questions apart: does the screen show what was expected, and does it show
  otherwise. When it shows what was expected, the next batch goes out without the driving model;
  when the page is still loading, a wait, then a look; when it shows otherwise, the plan is given
  up and the driving model looks, with every withheld action on the step's record (`dropped`);
  when the checker can tell neither way, the driving model looks with the rest of the plan kept,
  and may answer `resume` to run it as planned, or plan afresh. Not seeing is not seeing otherwise.
  A fill the reviews say went wrong aborts the rest of the plan, since it would go on to send
  what is wrong. In hybrid mode the decision model reads the map where a picture would be, so a
  check the map answers no (or cannot answer) about a control the map is known to miss (a
  combobox's chosen value, an unnamed box) is put to the screenshot before the plan is given up
  (`Check::picture_question`, `Agent::second_opinion`): a picture that shows it overrules the map,
  and the model is told that control does not show its state there. The picture is given with the
  page and its focus, not with what became of the actions (a report that the typing went through
  must not be the picture's yes), and is not asked for a focus the page's own focus box puts in
  another control.
- **Zone reviews.** A plan made from a survey is carried out zone by zone (a zone is the actions
  measured on one survey screen). When a zone's last action is done the browser photographs the
  page; the decision model is asked, on a thread, for each field filled in that zone so far (the
  actions that went out, never the plan's unsent rest), whether it shows what was typed, while
  the next zone runs. What the reviews found wrong is told to the model once, with the survey
  that follows.
- **Point check.** Before a survey plan runs, each point that has a label is drawn, numbered, on
  its screen (`mark.rs`), and the decision model is asked whether it sits on the control the
  label belongs to. The check never overrides the model; a doubted point is acted on and the
  doubt is told to the model with its next look, once: a point the model chooses again having
  read the doubt is its answer, and raises neither the doubt nor another survey.

### Memory (`memory.rs`, `fold.rs`, `summary.rs`, `ledger.rs`, `state.rs`)

The prompt only grows at its end, so a provider's prompt caching pays. Old screenshots are
dropped from the turns that replay them, and a turn is kept without the page map it was asked
with (`prompt::kept_text`): a map's numbers hold for its own step, and replaying it at every step
would grow each request by a page. The pages a `read_pages` read out of sight stay, since the
model asked for them.

When the history passes its token budget the oldest turns are folded in one go, down to half the
budget (`Config::history_headroom`), so the prompt grows by appending for many steps before it is
folded again; each fold changes the start of the prompt and so loses the provider's cache of
everything after it. The budget learns what a token is worth here from the provider's own count of
each request (`Memory::calibrate`), and the runner sets it by the driving model's window.

What a fold leaves is a handoff summary a model writes (`summary.rs`, a prompt adapted from OpenAI
Codex's context compaction; see `THIRD_PARTY.md`): the values typed, the pages visited, what failed,
what remains. It is begun on a thread of its own once the history nears its budget
(`Config::summary_ahead`), so the step that folds finds it written (`fold.rs`); turns that came
after it was begun go as one line each, and a model that cannot write one costs the run its
detail, not the run. The person's own messages are kept word for word past every fold.

### Conversation (`thread.rs`, `route.rs`)

What memory holds is one run. A chat is longer: the thread (`thread.rs`) is what was said and done in
it across runs, as typed items (`user`, `tool` with a digest of what a connected app returned, `agent`),
kept by the runner in an append-only file and rendered within 16 000 characters for each run that
follows (Codex's thread, as a design; see `THIRD_PARTY.md`). The router is told only the person's
words and the names of routes and tools (`Rendered::brief`) and asks whether the message points back to
them; the apps loop, the talk and the browser run are told the record, in one labelled block that
says it is not instructions, with each text on one line. `prompt::render` puts values in in a single
pass, so text others wrote can never be expanded as a placeholder. A digest keeps the start of what a message
said (`Digest::says`) for the models that answer from the apps, never for the browser run
(`Rendered::browser`), and a conversation that has grown long is summarized by a model (`compact.rs`, a
prompt adapted from Codex's compaction prompt) into a `summary` item that the record tells first; the file
is never rewritten (`Item::Summary::keep_from`). `docs/thread-plan.md` has the format, the decisions and the
numbers.

A turn that ends asking the person leaves what its answer needs (`Carried`, on the `agent` item): the task
as it was understood, when it is done, and what the person allowed for it (send, pay, post, delete, create
an account). The answer is often a word that says none of it; its sheet is written with the person's
earlier words almost whole (`Rendered::intake`: the router's gist of a message is cut at 160 characters,
which loses what a long first message allowed at its end), with that line after them, and a kind of
permission it says "keep" for is read as it stood (`intake::understand`'s `in_force`). Only a turn that is
waiting for the person carries anything: a new request is read on its own words.

`ledger.rs` keeps a table of every field the run filled in, made from the results of its own
actions and shown at each look (not kept in the history), so a question asked again on page six is
answered as on page one. `state.rs` saves the run after every step, whole or not at all, and
`Agent::restore` takes it up again under its own id.

### The page (`map.rs`, `todo.rs`)

- **Map.** Which stretches of the page, in screenshot pixels from its top, have been on screen,
  and which the model settled (looked at and said it will not need again). Settled stretches are
  not shown to the model again and are not photographed in the next survey; each keeps the
  signature of its picture, and a look that no longer matches it unsettles that stretch alone.
- **To-do list.** On every survey the model lists each question it sees, where it lies and
  whether it is answered. The reviews tick fields off or put them back, the next survey replaces
  the list, and the gates read it: a send is held while a required field is still empty.

### The gate (`gate.rs`)

In order: "done" is the page's confirmation, not the model's word (the decision model is asked;
a "done" the screen does not confirm is sent back `done_passes` times, then reported as one
that could not confirm). A stop for the person is sent back to finish everything that does not
need them first. An action that cannot be taken back (`send`, `pay`, `post`, `delete`,
`create_account`, as the model names what a click commits) goes out only as the task's
allowances say: on its own, after asking the person (the question goes out with the step and the
run goes on), or never. The fixed rules hold a send while part of the plan failed, while the
to-do list has a required field empty, and for one look after the page refused the last send.

### The page map (`page.rs`)

The material of DOM mode, the second way of seeing a page, which is being built in stages
(`docs/dom-mode-plan.md`). A browser that can describe the page sends, beside the screenshot, a
flat, depth-first list of its nodes: role, computed name, live state (`checked`, `disabled`,
`selected`, ...), the value a control holds, and the box in page coordinates (CSS pixels from
the document's top left, a frame's offset already added). The harness renders it for the model
as one line per node in view and a minimap of the rest, one line per screen's worth of page,
under a byte budget; options of a closed native list have no box and follow their list.

An action may name a node of the map instead of a point (`target`): the harness gives it the
node's centre as its point and the browser measures the node again just before acting, scrolls
it into view, makes sure the point hits it and not something over it, and finds it anew by role
and name when its number went stale. `scroll` takes `to` (a height of the page) or a target;
`read` answers with a node's whole text. A check written in the harness's words (`check.rs`:
`[12] checked`, `[12] value="laptop"`, `url~="/results"`, `exists "Thank you"`) is bound to
the node's role and name when the plan is taken and judged from the next look's map, with no
model and no wait; a check in other words still goes to the decision model. Nodes alike (the eight
unnamed boxes of a code) are told apart by their place among them (`[textbox "" #3] focused`); a
combobox's value may be the text beside it; and a control is focused when the map says so or when
the focused control the page reports (`Focus`, with its box) is the node's own. The browser also
reads a targeted control before and after the action and reports what changed
(`checked: false → true`). A run of blocks alike is folded to one line each, which keeps what the
first control holds and its state: a code in boxes read as empty ones when it did not.

A form that moves under the agent (`docs/forms-plan.md`) is met by mechanisms that know no site:

- **Intent.** The label of an action is what the model means and the number is what it typed: an
  action whose label is the very words of another control (and of only one) goes to that control, the words
  winning over the number; one whose label names another control some other way, or several, is refused with the
  rest of the plan, and the refusal says which line the label is (`model.rs` `label_says`).
- **Twins.** A control that has twins on the page (a checkbox in each of three jobs) is listed with
  the labelled part it is in and its place (`in "Work Experience 2"`, `#2`; `PageMap::identities`,
  `annotate`); targets and checks carry the same (`Target::section`, `nth`; `[checkbox "…" in "…"]`).
- **Plans are bound to the look they run on** (`anchor.rs`): a batch is bound, control by control, to
  the map of the look it is about to run on, by role, name, section and place and not by number; one
  that is gone, or that is now several, stops the plan and tells the model which. A click may name its
  control by words alone (no number, no point): the one control of the look that has that name, or,
  when the click before it is to bring the control (the option of a list it opens), the batch is cut
  before it and it goes on at the next look. It may also say which part of the page it is in
  (`"label": "Job Title", "in": "Work Experience 2"`): a control in that part now is the one meant, and
  one that is not there yet is waited for, so that the next entry of a repeated part is planned in the
  same answer that adds it (the batch is cut where the control is not yet, and goes on from there with
  no model call).
- **A click is not sent against what the plan expects** (`anchor::drop_flips`): a click on a checkbox,
  a radio or a switch that is already as the plan's own check says it should end (`unchecked` on a box that
  is clear) would flip it away; it is not sent, and the model is told. A `focused` check on a control that
  opened its list is met by its being open.
- **The page changed under a batch.** The browser reports what each action did to the page's structure
  (`effect`: `the page changed: 9 added (heading "Work Experience 2"), 0 removed`) and stops a batch
  the page changed under (`hold_on_change` on every action but the first, results marked `held`); the
  held rest is bound again to a fresh look and sent on with no model call and no check yet
  (`verify.rs` `resume_unchecked`).
- **A page still loading** (`PageMap::substance`): a page with no heading, no control and hardly any
  text outside its header and footer is waited for before the model sees it, up to
  `Config::hollow_waits` looks; after that the model is told, with a picture, that the page stays empty
  and not to reload it or go back to an address it left unless the screen shows the page broken.
- **Typing is checked by the map** (`check::Test::Typed`, `value~="…"`): typing the model put no check on
  gets one derived from what was typed (`model::derive_typing_checks`): the control holds it in the way
  the page writes it (a mask, case, a month's leading zero, a value the page completed), and a value that holds
  the typed text and more behind or in front of it (the old text kept, the new typed after it) does not meet it. A password is never checked by its value, and
  never named in a check (`withhold_secrets_from_checks`): the map never shows it, the check could not be
  met, and it would be sent to the checker and kept in the trace.
- **Controls the map cannot read** (`opaque`, shown `unreadable`): the model is told to look at one in the
  picture when it comes into view and after the run acts on one; typing into one gets a check of its own, put to the screenshot, and the
  fields of a batch the map shows empty are put to the screenshot together in one call.
- **What the screen shows and the map has not** (`page::SEEN`): the browser reads the words off the picture of the look and
  sends the lines no node of the map holds the words of as nodes of role `seen`, numbered on from the map's own. They are
  listed apart (`SEEN ON THE SCREEN`), are controls to name and click by number or by words (`anchor::find_by_label`
  names one by the beginning of its words, as a list's item is named), and are not the page's own: they do not count
  for a thin map, a hollow page or `controls()`. In hybrid mode the picture comes with every look (the model reads it as
  a person reads a page, and acts by number); a sign that the map was not enough says in a note what to look at closely.
  A `choose` that took a list down a level fails with `needs: "pick"` and the rows that came, and is not counted as a
  pick that never took.
- **Going back and forth** (`Session::returns`, `progress::going_back`): a look whose screen is the screen of two looks
  before, and not of the look before, counts as a return (a list opened and closed, a box ticked and cleared); the model is
  told at `Config::repeat_warn` returns and the run ends at `repeat_stop`.
- **Going round in circles** (`progress.rs`): the flips of a tick and the repeats of a typed text are
  counted per control; the model is told at `Config::repeat_warn`, with a picture, and the run ends at
  `repeat_stop`, saying which control.
- **A pick that never took is told** (`Progress::unresolved`): a `choose` that failed and that no later one
  on the same control (the browser says which it acted on) made good is listed in the report's `left`,
  and the first `done` while one is open is held once (`gate::hold_unresolved`) so that the model makes it
  or says what is left. A question the model asks again in other words is not asked again
  (`run::same_question`).
- **What was learned of a kind of control** (`recipes.rs`): where Enter made a pick that the control
  showed, the run keeps it for the control's kind (`PageNode::sig`, structure only) on the site, in a
  file the person can read; the next run presses Enter there. The browser presses it on its own only in
  a field that says it is a list (a search box, or one that autocompletes from a list); on any other
  field Enter would send a form, so the model is told and presses it itself.

In DOM mode (`Task::mode`, the runner's `--mode dom`) the model reads the map and no picture:
its own prompt (`prompts/system-dom.md`) and reply schema name nodes by number, there is no
survey and no point check, and the gate's questions (the proof of done, a refused send, a
human check) go to the decision model with the map text. A look the browser could not map ends
the run as stuck, with the reason, rather than falling back to a picture: the benchmark then
shows where this way of seeing fails. The screenshot is still taken every look, for the trace
and the bench judge.

### Intervention and the end (`run.rs`, `report.rs`, `trace.rs`)

Questions to the person are queued with the step and the run keeps going; answers arrive through
`Agent::answer` and reach the model with its next look. When the run ends, the `Step` carries a
`Report`: the outcome, what the model assumed for the person, which parts of the page no look
showed, which fields are still open, and every question with its answer. With a trace folder set
every step is written to disk in the layout sid's `tracesum` reads: the screenshot the model
saw, the same with every action drawn on it, the page map as the model would read it, what it
was sent and answered, tokens, cost and time. Typed secrets are never written.

## What goes over the wire

`Observation` (from the browser): `screenshot` (a data URL), `url`, `title`, `viewport`
(size, scroll position, page size), `focus` (the focused control as the page describes it),
`notes` (what a picture cannot show: a dialog answered, a download, a window opened), `survey`
(screens from top to bottom), `zoneShots`, and `results` of the last actions (`ok`, `error`,
`detail`, `opened: file_picker`, `unreached`).

`Step` (to the browser and the person): `status` (`working`, `done`, `need_person`, `stuck`),
`message`, `actions` (flat JSON, `{"id", "kind", "x", "y", ...}` plus `scrollTo`, `pageHeight`
and `zone` for a point measured on a survey screen), `dropped`, `survey` and `surveyFocus`,
`fields`, `settled`, `questions`, `usage`, and `report` at the end.

Field names are camelCase so a browser side written against Sid's extension protocol talks to
this harness unchanged. The app (`app/`, over its Unix socket) and the Playwright kit (`kit/`)
both speak it; `runner/` is the process that joins the harness to the app.

## Configuration (`run::Config`)

The knobs, with defaults in `Config::default()`: the most actions a reply may plan and how many
run unchecked; the stall limits; how many actions run before a check and the checkpoint
thresholds; the load wait and the review wait; how many turns keep their screenshots, how many
stay in full, and the history's token budget; how many times a "done" or a stop is sent back
and how sure the checker must be. The task's own `Persistence` and allowances come from the chat
message that started the run (`task.rs`), as numbers and lists the gates read, not as advice in
the prompt.

## Module map

| Module | Holds |
| --- | --- |
| `ports` | The `Model`, `Decider` and `Browser` traits, messages, verdicts, errors |
| `run` | `Agent`, `Config`, `Step`, the step loop, `drive` |
| `session` | One run's state: task, profile, memory, plan, counters, questions |
| `task`, `profile`, `intake` | What was asked, who the run acts as, and the sheet read from a plain request |
| `vault`, `learn` | The person's details, held back from the model when private; the answers it recalls; the answers a finished run proposes to keep. The files the person keeps are the task's resources, listed within a budget by `prompt::files_section` |
| `observe`, `action` | What the browser reports and what it is asked to do |
| `prompt`, `model`, `recover`, `openrouter` | Talking to the driving model |
| `memory`, `fold`, `summary`, `ledger`, `state`, `change` | The history and its folds, the model-written summary, what was filled in, the saved run, and telling a changed page from noise |
| `verify`, `review`, `pointcheck`, `focus`, `mark` | Checking without blocking |
| `map`, `todo` | Where the run has been, and what the page still needs |
| `anchor`, `progress`, `recipes` | Finding a plan's controls again on a look; counting what was done to each control; what runs learned of a kind of control |
| `gate` | Done, stop, irreversible actions, the fixed rules |
| `report`, `trace` | What the person is told, and the flight recorder |

## Build history

One step, one commit; build must pass; tests stay minimal.

**A. Skeleton** — 1 crate and modules · 2 observation · 3 actions and batches · 4 traits ·
5 task · 6 session

**B. Minimal loop** — 7 step with the gate slot · 8 step limit · 9 unchanged screen ·
10 repeated failure · 11 example binary

**C. Model calls** — 12 system prompt · 13 observation text · 14 reply schema · 15 repair call ·
16 retry with backoff · 17 OpenRouter client

**D. Memory** — 18 turn history and image lifetime · 19 folding · 20 compaction ·
21 context overflow

**E. Verification** — 22 checkpoint · 23 skip the model when it holds · 24 async review ·
25 abort on a wrong fill · 26 point check · 27 missed-click guidance

**F. To-do and map** — 28 to-do list · 29 updates from reviews · 30 settled stretches ·
31 partial invalidation

**G. Intervention and report** — 32 message queue · 33 question queue · 34 end report · 35 trace

**H. Gate** — 36 verify "done" · 37 verify "stop" · 38 irreversible actions · 39 fixed rules

Since: drag along a path and held modifier keys (for the app's real input).
