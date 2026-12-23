//! A Chromium driven through Playwright (`browser/browser.mjs`), as the harness's page port (`sid_harness::browse::Page`):
//! the test platform. It asks Chromium what Sid's desktop asks CEF (the same DevTools calls, the harness's own page
//! script in an isolated world), and nothing more. What a look and an action make of it is the harness's
//! (`browse::Tab`), as on every platform.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use sid_harness::action::Kind;
use sid_harness::base64::{Engine as _, engine::general_purpose::STANDARD};
use sid_harness::browse::{Asked, ChildFrame, FileAsk, FileHandle, Frame, Input, MouseButton, MouseEvent, Navigation, Page, PageError, PageId, SessionFetch, Shot, SitePage};
use sid_harness::page::{SCRIPT, answers_later};

/// The helper's pipes: one request a line, one answer a line.
struct Pipes {
    /// Taken when the browser is dropped: the helper ends when its input does.
    stdin: Option<ChildStdin>,
    stdout: BufReader<ChildStdout>,
    next_id: u64,
}

pub struct Chromium {
    child: Mutex<Child>,
    pipes: Mutex<Pipes>,
    /// The isolated world the page script runs in, on each page: made afresh at each look.
    worlds: Mutex<HashMap<PageId, i64>>,
    /// The main frame each page showed last, which its world is made in.
    frames: Mutex<HashMap<PageId, String>>,
    /// Whether the page takes real input; without it, the harness works it by the page script's events, as on a phone.
    real_input: bool,
    /// How long each answer takes at the least: a browser inside an app answers when the app's own loop comes round to it.
    pace: Duration,
    /// The calls the browser was asked, each by the end of its line, for a test that counts them or looks into them.
    calls: Arc<Mutex<Vec<String>>>,
}

impl Chromium {
    #[allow(dead_code)]
    pub fn launch(script: &Path) -> Result<Self, String> {
        Self::launch_with(script, &[])
    }

    /// The browser with the helper's own arguments (`--web`, `--size=1376x910`, `--window`).
    pub fn launch_with(script: &Path, arguments: &[String]) -> Result<Self, String> {
        let mut child = Command::new("node")
            .arg(script)
            .args(arguments)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|error| format!("node did not start: {error}"))?;
        let stdin = child.stdin.take().expect("piped stdin");
        let stdout = BufReader::new(child.stdout.take().expect("piped stdout"));
        Ok(Self {
            child: Mutex::new(child),
            pipes: Mutex::new(Pipes { stdin: Some(stdin), stdout, next_id: 0 }),
            worlds: Mutex::default(),
            frames: Mutex::default(),
            real_input: true,
            pace: Duration::ZERO,
            calls: Arc::default(),
        })
    }

    /// Pages of another run in the same browser, which was launched with `--shared`: as the tabs of one window.
    #[allow(dead_code)]
    pub fn beside(&self, script: &Path) -> Result<Self, String> {
        let shared = self.call(json!({"cmd": "shared"}))?;
        let shared = shared["shared"].as_str().ok_or("the browser is not shared")?;
        Self::launch_with(script, &[format!("--in={shared}")])
    }

    /// The calls this browser is asked, as they come.
    #[allow(dead_code)]
    pub fn calls(&self) -> Arc<Mutex<Vec<String>>> {
        self.calls.clone()
    }

    /// The page as one that is not in front: the system's keyboard is elsewhere, and the browser tells the page nothing of what
    /// happens to its focus.
    #[allow(dead_code)]
    pub fn behind(&self) -> Result<(), String> {
        self.call(json!({"cmd": "behind"})).map(|_| ()).map_err(String::from)
    }

    /// The page as a phone's web view is: no real input.
    #[allow(dead_code)]
    pub fn without_real_input(mut self) -> Self {
        self.real_input = false;
        self
    }

    /// The browser as one whose answers take `pace` each.
    #[allow(dead_code)]
    pub fn answering_in(mut self, pace: Duration) -> Self {
        self.pace = pace;
        self
    }

    /// Serves the files of `dir` over HTTP (the harness reads web pages only), and says where.
    #[allow(dead_code)]
    pub fn serve(&self, dir: &Path) -> Result<String, String> {
        let reply = self.call(json!({"cmd": "serve", "dir": dir}))?;
        reply["base"].as_str().map(str::to_owned).ok_or_else(|| "the test pages are not served".into())
    }

    /// What pages sent to the server of the test pages, in order.
    #[allow(dead_code)]
    pub fn sent(&self) -> Vec<Value> {
        let reply = self.call(json!({"cmd": "sent"})).unwrap_or_default();
        reply["sent"].as_array().into_iter().flatten().filter_map(|sent| serde_json::from_str(sent.as_str()?).ok()).collect()
    }

    /// Answers `method` requests to addresses that start with `url` from the fixture: a skill's page and its requests reach
    /// no site of the network in a test.
    #[allow(dead_code)]
    pub fn fixture(&self, method: &str, url: &str, status: u16, body: &str, content_type: &str) -> Result<(), String> {
        self.call(json!({"cmd": "fixture", "method": method, "url": url, "status": status, "body": body, "contentType": content_type})).map(|_| ()).map_err(String::from)
    }

    /// The same for `GET`, answered after `delay`.
    #[allow(dead_code)]
    pub fn fixture_after(&self, delay: Duration, url: &str, body: &str, content_type: &str) -> Result<(), String> {
        self.call(json!({"cmd": "fixture", "url": url, "body": body, "contentType": content_type, "delay": delay.as_millis() as u64})).map(|_| ()).map_err(String::from)
    }

    /// The requests the fixtures answered, in order: `{method, url, headers, body}`.
    #[allow(dead_code)]
    pub fn served(&self) -> Vec<Value> {
        self.call(json!({"cmd": "served"})).map(|reply| reply["served"].as_array().cloned().unwrap_or_default()).unwrap_or_default()
    }

    fn call(&self, mut request: Value) -> Result<Value, PageError> {
        let mut pipes = self.pipes.lock().map_err(|_| PageError::new("the browser's pipes broke"))?;
        pipes.next_id += 1;
        request["id"] = json!(pipes.next_id);
        let line = serde_json::to_string(&request).map_err(|error| PageError::new(error.to_string()))?;
        if let Ok(mut calls) = self.calls.lock() {
            calls.push(line.chars().skip(line.chars().count().saturating_sub(6000)).collect());
        }
        std::thread::sleep(self.pace);
        let stdin = pipes.stdin.as_mut().ok_or_else(|| PageError::new("the browser is closing"))?;
        writeln!(stdin, "{line}")
            .and_then(|()| stdin.flush())
            .map_err(|error| PageError::new(format!("the browser went away: {error}")))?;
        let mut reply = String::new();
        pipes.stdout.read_line(&mut reply).map_err(|error| PageError::new(format!("the browser went away: {error}")))?;
        if reply.is_empty() {
            return Err(PageError::new("the browser closed its side"));
        }
        let value: Value = serde_json::from_str(&reply).map_err(|error| PageError::new(format!("the browser sent something other than JSON: {error}")))?;
        if value["ok"] != json!(true) {
            return Err(PageError::new(value["error"].as_str().unwrap_or("the browser failed")));
        }
        Ok(value)
    }

    /// A DevTools call on one of the pages.
    fn cdp(&self, page: PageId, method: &str, params: Value) -> Result<Value, PageError> {
        let reply = self.call(json!({"cmd": "cdp", "page": which(page), "method": method, "params": params}))?;
        Ok(reply["result"].clone())
    }

    fn world(&self, page: PageId) -> Result<i64, PageError> {
        self.worlds
            .lock()
            .ok()
            .and_then(|worlds| worlds.get(&page).copied())
            .ok_or_else(|| PageError::new("Open a website before using page controls."))
    }

    /// The page script's `operation` in the page's world, as CEF runs it (`automation.rs` in the app).
    fn evaluate(&self, page: PageId, operation: &str, args: &Value, by_value: bool) -> Result<Value, PageError> {
        let expression = expression(operation, args);
        let mut params = json!({"contextId": self.world(page)?, "expression": expression, "returnByValue": by_value, "silent": true});
        if answers_later(operation) {
            params["awaitPromise"] = json!(true);
        }
        self.cdp(page, "Runtime.evaluate", params)
    }
}

/// The page script called for `operation`.
fn expression(operation: &str, args: &Value) -> String {
    format!("({SCRIPT})({operation:?}, {args})")
}

fn which(page: PageId) -> Value {
    match page {
        PageId::Run => json!("run"),
        PageId::Research(index) => json!(index),
    }
}

impl Page for Chromium {
    fn frame(&self, page: PageId) -> Result<Frame, PageError> {
        let reply = self.call(json!({"cmd": "frame", "page": which(page)}))?;
        let main = &reply["tree"]["frameTree"]["frame"];
        if let Ok(mut frames) = self.frames.lock() {
            match main["id"].as_str() {
                Some(id) => frames.insert(page, id.to_owned()),
                None => frames.remove(&page),
            };
        }
        Ok(Frame {
            url: main["url"].as_str().unwrap_or_default().to_owned(),
            document: main["loaderId"].as_str().unwrap_or_default().to_owned(),
            load_failure: reply["loadFailure"].as_str().map(str::to_owned),
            start_page: reply["startPage"] == json!(true),
        })
    }

    fn ready(&self, page: PageId) -> Result<(), PageError> {
        let id = self.frames.lock().ok().and_then(|frames| frames.get(&page).cloned()).ok_or_else(|| PageError::new("Chromium reported no main frame."))?;
        let context = self.cdp(page, "Page.createIsolatedWorld", json!({"frameId": id, "worldName": "Sid Agent Panel"}))?;
        let world = context["executionContextId"].as_i64().ok_or_else(|| PageError::new("Chromium could not inspect the current page."))?;
        if let Ok(mut worlds) = self.worlds.lock() {
            worlds.insert(page, world);
        }
        self.call(json!({"cmd": "look", "page": which(page)})).map(|_| ())
    }

    /// A phone's web view knows nothing of it.
    fn asked(&self, page: PageId) -> Option<Vec<Asked>> {
        if !self.real_input {
            return None;
        }
        let reply = self.call(json!({"cmd": "asked", "page": which(page)})).ok()?;
        let ago = |value: &Value| value.as_f64().map(|ms| Duration::from_secs_f64(ms.max(0.) / 1000.));
        let one = |one: &Value| Asked { began: ago(&one["began"]).unwrap_or_default(), ended: ago(&one["ended"]), leaves: one["leaves"] == true, stays: one["stays"] == true };
        Some(reply["asked"].as_array()?.iter().map(one).collect())
    }

    fn frames(&self, page: PageId) -> Result<Vec<ChildFrame>, PageError> {
        let reply = self.call(json!({"cmd": "frames", "page": which(page)}))?;
        let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        Ok(reply["frames"].as_array().into_iter().flatten().map(|frame| ChildFrame { id: text(&frame["id"]), url: text(&frame["url"]) }).collect())
    }

    fn frame_script(&self, page: PageId, frame: &str, operation: &str, args: Value) -> Result<Value, PageError> {
        let request = json!({"cmd": "frameScript", "page": which(page), "frame": frame, "expression": expression(operation, &args), "awaitPromise": answers_later(operation)});
        Ok(self.call(request)?["value"].clone())
    }

    fn script(&self, page: PageId, operation: &str, args: Value) -> Result<Value, PageError> {
        let reply = self.evaluate(page, operation, &args, true)?;
        match (page, reply.pointer("/result/value")) {
            (_, Some(value)) => Ok(value.clone()),
            (PageId::Research(_), None) => Ok(Value::Null),
            (PageId::Run, None) => Err(PageError::new("The page observation was unavailable.")),
        }
    }

    fn picture(&self, page: PageId) -> Result<Vec<u8>, PageError> {
        let shot = self.cdp(page, "Page.captureScreenshot", json!({"format": "jpeg", "quality": 80, "fromSurface": true, "captureBeyondViewport": false}))?;
        let data = shot["data"].as_str().ok_or_else(|| PageError::new("Chromium returned an empty screenshot."))?;
        STANDARD.decode(data).map_err(|error| PageError::new(error.to_string()))
    }

    fn shot(&self, shot: Shot) -> Result<Vec<u8>, PageError> {
        let drawn = match shot {
            Shot::Part { x, y, w, h } => {
                // Playwright holds the page's size from a session of its own, which a picture of more than shows would let go of:
                // this session holds the same one, and it is put back after the picture.
                let size = self.cdp(PageId::Run, "Page.getLayoutMetrics", json!({}))?["cssLayoutViewport"].clone();
                let held = json!({"width": size["clientWidth"], "height": size["clientHeight"], "deviceScaleFactor": 0, "mobile": false});
                self.cdp(PageId::Run, "Emulation.setDeviceMetricsOverride", held)?;
                let clip = json!({"x": x, "y": y, "width": w, "height": h, "scale": 1});
                self.cdp(PageId::Run, "Page.captureScreenshot", json!({"format": "jpeg", "quality": 80, "clip": clip, "captureBeyondViewport": true}))?
            }
            Shot::Print => self.cdp(PageId::Run, "Page.printToPDF", json!({"printBackground": true}))?,
        };
        let data = drawn["data"].as_str().ok_or_else(|| PageError::new("Chromium returned nothing to keep."))?;
        STANDARD.decode(data).map_err(|error| PageError::new(error.to_string()))
    }

    fn real_input(&self) -> bool {
        self.real_input
    }

    fn input(&self, input: Input) -> Result<(), PageError> {
        match input {
            Input::Mouse { event, x, y, button, held, clicks, modifiers } => {
                let kind = match event {
                    MouseEvent::Moved => "mouseMoved",
                    MouseEvent::Pressed => "mousePressed",
                    MouseEvent::Released => "mouseReleased",
                };
                let button = match button {
                    MouseButton::None => "none",
                    MouseButton::Left => "left",
                    MouseButton::Middle => "middle",
                    MouseButton::Right => "right",
                };
                let params = json!({"type": kind, "x": x, "y": y, "button": button, "buttons": held, "clickCount": clicks, "modifiers": modifiers});
                self.cdp(PageId::Run, "Input.dispatchMouseEvent", params).map(|_| ())
            }
            Input::Wheel { x, y, dx, dy } => {
                self.cdp(PageId::Run, "Input.dispatchMouseEvent", json!({"type": "mouseWheel", "x": x, "y": y, "deltaX": dx, "deltaY": dy})).map(|_| ())
            }
            Input::Key { chord } => self.call(json!({"cmd": "key", "chord": chord})).map(|_| ()),
            Input::Text(text) => self.cdp(PageId::Run, "Input.insertText", json!({"text": text})).map(|_| ()),
        }
    }

    fn navigate(&self, to: Navigation) -> Result<Value, PageError> {
        match to {
            Navigation::Load(url) => self.call(json!({"cmd": "navigate", "url": url})),
            Navigation::Back => self.call(json!({"cmd": "history", "delta": -1})),
            Navigation::Forward => self.call(json!({"cmd": "history", "delta": 1})),
            Navigation::Reload { ignore_cache } => self.cdp(PageId::Run, "Page.reload", json!({"ignoreCache": ignore_cache})),
            Navigation::Stop => self.cdp(PageId::Run, "Page.stopLoading", json!({})),
            Navigation::Find { .. } => Err(PageError::new("The test browser has no find bar.")),
        }
    }

    fn tab_state(&self) -> Result<Value, PageError> {
        let history = self.cdp(PageId::Run, "Page.getNavigationHistory", json!({}))?;
        let at = history["currentIndex"].as_i64().unwrap_or_default();
        let entries = history["entries"].as_array().map_or(0, Vec::len) as i64;
        Ok(json!({"canGoBack": at > 0, "canGoForward": at + 1 < entries}))
    }

    fn tabs(&self) -> Result<Value, PageError> {
        Ok(self.call(json!({"cmd": "tabs"}))?["tabs"].clone())
    }

    fn tab(&self, action: &Kind) -> Result<Value, PageError> {
        let reply = self.call(json!({"cmd": "tab", "action": action}))?;
        Ok(json!({"switched": reply["switched"]}))
    }

    fn open_research(&self, urls: Vec<String>) -> Result<Value, PageError> {
        self.call(json!({"cmd": "openResearch", "urls": urls}))
    }

    fn close_research(&self) {
        if let Ok(mut worlds) = self.worlds.lock() {
            worlds.retain(|page, _| *page == PageId::Run);
        }
        if let Ok(mut frames) = self.frames.lock() {
            frames.retain(|page, _| *page == PageId::Run);
        }
        let _ = self.call(json!({"cmd": "closeResearch"}));
    }

    fn files(&self, ask: FileAsk) -> Result<Value, PageError> {
        match ask {
            FileAsk::Hold(hold) => self.cdp(PageId::Run, "Page.setInterceptFileChooserDialog", json!({"enabled": hold})),
            FileAsk::TakeChooser => Ok(self.call(json!({"cmd": "takeChooser"}))?["chooser"].clone()),
            FileAsk::Control { node, role, name } => {
                let found = self.evaluate(PageId::Run, "file_control", &json!([node, role, name]), false)?;
                Ok(found.pointer("/result/objectId").filter(|_| found.get("exceptionDetails").is_none()).cloned().unwrap_or(Value::Null))
            }
            FileAsk::Disabled(FileHandle::Object(object)) => {
                let disabled = self.cdp(
                    PageId::Run,
                    "Runtime.callFunctionOn",
                    json!({"objectId": object, "functionDeclaration": "function() { return !!this.disabled; }", "returnByValue": true, "silent": true}),
                )?;
                Ok(json!(disabled.pointer("/result/value").and_then(Value::as_bool) == Some(true)))
            }
            FileAsk::Disabled(FileHandle::Node(_)) => Ok(json!(false)),
            FileAsk::Set { control, path } => {
                let files = json!([path.to_string_lossy()]);
                let params = match control {
                    FileHandle::Object(object) => json!({"files": files, "objectId": object}),
                    FileHandle::Node(node) => json!({"files": files, "backendNodeId": node}),
                };
                self.cdp(PageId::Run, "DOM.setFileInputFiles", params)
            }
        }
    }

    fn session_fetch(&self, request: SessionFetch) -> Result<Value, PageError> {
        let headers: Vec<[String; 2]> = request.headers.into_iter().map(|(name, value)| [name, value]).collect();
        let reply = self.call(json!({"cmd": "sessionFetch", "url": request.url, "method": request.method, "headers": headers, "body": request.body}))?;
        Ok(json!({"status": reply["status"], "text": reply["text"], "cut": reply["cut"]}))
    }

    fn site_page(&self, call: SitePage) -> Result<Value, PageError> {
        let reply = self.call(json!({"cmd": "sitePage", "origin": call.origin, "path": call.path, "function": call.function, "argument": call.argument, "timeoutMs": call.timeout_ms}))?;
        Ok(reply["value"].clone())
    }

    fn session_cookies(&self, address: &str) -> Result<Value, PageError> {
        let found = self.cdp(PageId::Run, "Network.getCookies", json!({"urls": [address]}))?;
        let names: Vec<_> = found["cookies"].as_array().into_iter().flatten().filter_map(|cookie| cookie["name"].as_str()).collect();
        Ok(json!({"cookies": names}))
    }

    fn looked(&self) {}
}

impl Drop for Chromium {
    fn drop(&mut self) {
        // The helper ends when its input does, and its Chromium with it; one that does not within a few seconds is
        // ended.
        if let Ok(mut pipes) = self.pipes.lock() {
            pipes.stdin.take();
        }
        if let Ok(mut child) = self.child.lock() {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while child.try_wait().is_ok_and(|status| status.is_none()) && std::time::Instant::now() < deadline {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
