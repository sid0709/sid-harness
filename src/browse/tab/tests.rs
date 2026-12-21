//! The run's browser over a page made of scripts: the gate it is held to, the input a platform has or has not, a detail
//! the run was not handed, Read only, and pages read out of sight at once.

use std::{
    sync::{Arc, Condvar, Mutex},
    thread,
    time::{Duration, Instant},
};

use serde_json::{Value, json};

use super::{Judge, NO_REAL_INPUT, Preview, Tab};
use crate::{
    action::{Action, Kind, Point},
    browse::{FileAsk, Frame, Hand, Input, Navigation, Pace, Page, PageError, PageId, SessionFetch},
    mission::Teller,
    observe::{ActionResult, Viewport},
    ports::Browser,
};

const URL: &str = "https://example.org/form";

/// A page that answers as a browser would and keeps what it was asked. Each page read out of sight waits, at its
/// first ask, for the other to ask too: reads made one after the other never get past it.
struct Scripted {
    asked: Arc<Mutex<Vec<String>>>,
    real_input: bool,
    /// What it gives as a picture of the page; none when empty.
    picture: Vec<u8>,
    research: Mutex<Vec<String>>,
    started: Arc<(Mutex<usize>, Condvar)>,
    /// Whether a click lands on a native dropdown and one has the keyboard (`dropdown.rs`).
    dropdown: bool,
    field: Option<form::Field>,
}

impl Scripted {
    fn new(real_input: bool) -> (Self, Arc<Mutex<Vec<String>>>) {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let page = Self {
            asked: asked.clone(),
            real_input,
            picture: Vec::new(),
            research: Mutex::default(),
            started: Arc::default(),
            dropdown: false,
            field: None,
        };
        (page, asked)
    }

    fn note(&self, what: String) {
        self.asked.lock().unwrap().push(what);
    }

    fn url_of(&self, page: PageId) -> String {
        match page {
            PageId::Run => URL.into(),
            PageId::Research(index) => self.research.lock().unwrap()[index].clone(),
        }
    }
}

fn viewport() -> Value {
    json!({"width": 800, "height": 600, "scrollX": 0, "scrollY": 0, "pageWidth": 800, "pageHeight": 600})
}

impl Page for Scripted {
    fn frame(&self, page: PageId) -> Result<Frame, PageError> {
        if let PageId::Research(_) = page {
            let (count, both) = &*self.started;
            let mut count = count.lock().unwrap();
            *count += 1;
            both.notify_all();
            let batch = self.research.lock().unwrap().len();
            let (count, timeout) = both.wait_timeout_while(count, Duration::from_secs(3), |count| *count < batch).unwrap();
            assert!(!timeout.timed_out() || *count >= batch, "all reads must start before any finishes");
        }
        Ok(Frame { url: self.url_of(page), document: "d1".into(), ..Frame::default() })
    }
    fn ready(&self, _page: PageId) -> Result<(), PageError> {
        Ok(())
    }
    fn script(&self, page: PageId, operation: &str, args: Value) -> Result<Value, PageError> {
        let url = self.url_of(page);
        if let Some(field) = &self.field
            && let Some(value) = field.reply(operation, &args)
        {
            self.note(format!("field {operation} {args}"));
            return Ok(value);
        }
        Ok(match operation {
            "input" if args["type"] == "dropdown" => {
                self.note(format!("script input {args}"));
                json!({"dropdown": self.dropdown})
            }
            // The page script's events in place of real input: a drag is a person's to do (`page_input.js`).
            "input" => {
                self.note(format!("script input {args}"));
                if args["event"] == "moved" && args["held"].as_u64() > Some(0) {
                    json!({"error": "A drag needs a person's hand on this page."})
                } else {
                    json!(true)
                }
            }
            "snapshot" if url == "https://blocked.example/" => json!({"screenshot":"", "url":url, "title":"Check", "viewport":viewport(),
                "page":{"nodes":[{"id":1,"role":"checkbox","name":"I am human","x":0,"y":0,"w":40,"h":20,"depth":0}]}}),
            "snapshot" => json!({"screenshot": "", "url": url, "title": "A page", "viewport": viewport(), "revision": 0,
                "load": {"drawn": true, "idle": true}, "page": {"nodes": [{"id": 1, "role": "heading", "name": "A page", "depth": 0,
                "x": 10, "y": 10, "w": 100, "h": 20}]}}),
            "measure" => json!({"url": url, "viewport": viewport(), "revision": 0, "editable": true}),
            "choose" => {
                self.note(format!("script choose {args}"));
                args
            }
            _ => Value::Null,
        })
    }
    fn picture(&self, _page: PageId) -> Result<Vec<u8>, PageError> {
        if self.picture.is_empty() {
            return Err(PageError::no_answer("No picture here."));
        }
        self.note("picture".into());
        Ok(self.picture.clone())
    }
    fn real_input(&self) -> bool {
        self.real_input
    }
    fn input(&self, input: Input) -> Result<(), PageError> {
        self.note(format!("input {input:?}"));
        Ok(())
    }
    fn navigate(&self, to: Navigation) -> Result<Value, PageError> {
        self.note(format!("navigate {to:?}"));
        Ok(json!({}))
    }
    fn tab_state(&self) -> Result<Value, PageError> {
        Ok(json!({}))
    }
    fn tabs(&self) -> Result<Value, PageError> {
        Ok(json!([]))
    }
    fn tab(&self, _action: &Kind) -> Result<Value, PageError> {
        Err(PageError::new("No tabs here."))
    }
    fn open_research(&self, urls: Vec<String>) -> Result<Value, PageError> {
        self.note(format!("open research {urls:?}"));
        *self.research.lock().unwrap() = urls;
        Ok(json!({}))
    }
    fn close_research(&self) {
        self.note("close research".into());
    }
    fn files(&self, _ask: FileAsk) -> Result<Value, PageError> {
        Ok(Value::Null)
    }
    fn session_fetch(&self, _request: SessionFetch) -> Result<Value, PageError> {
        Err(PageError::new("No session here."))
    }
    fn session_cookies(&self, _address: &str) -> Result<Value, PageError> {
        Err(PageError::new("No session here."))
    }
    fn looked(&self) {}
}

fn tab_on(page: Scripted) -> Tab {
    Tab::new(Box::new(page), Pace::default(), Teller::new(|_| {}))
}

fn act(tab: &mut Tab, kinds: Vec<Kind>) -> Vec<ActionResult> {
    let actions: Vec<_> = kinds.into_iter().enumerate().map(|(at, kind)| Action::new(format!("a{at}"), kind)).collect();
    tab.act(&actions).unwrap()
}

/// What a gate was shown: the page, and the document seen on it.
type Shown = Arc<Mutex<Vec<(String, Option<(String, String)>)>>>;

/// A gate that refuses whatever it is asked, and keeps what it was shown.
struct Refusing(Shown);

impl Judge for Refusing {
    fn judge(&self, _action: &Action, page: &str, document: Option<&(String, String)>) -> Result<Option<String>, String> {
        self.0.lock().unwrap().push((page.to_owned(), document.cloned()));
        Ok(Some("refused by the gate".into()))
    }
}

#[test]
fn a_platform_with_no_real_input_works_the_page_by_script_events_and_gives_a_drag_to_the_person() {
    let (page, asked) = Scripted::new(false);
    let mut tab = tab_on(page);
    tab.observe(false).unwrap();
    let results = act(&mut tab, vec![Kind::Key { keys: "Enter".into() }]);
    assert!(results[0].ok, "{}", results[0].error);
    let drag = Kind::Drag { path: vec![Point { x: 10., y: 10. }, Point { x: 60., y: 10. }], modifiers: String::new() };
    let results = act(&mut tab, vec![drag]);
    assert!(results[0].error.starts_with(NO_REAL_INPUT) && results[0].error.contains("drag"), "{}", results[0].error);
    let asked = asked.lock().unwrap().clone();
    assert!(asked.contains(&r#"script input {"type":"key","chord":"Enter"}"#.to_owned()), "{asked:#?}");
    assert!(!asked.iter().any(|ask| ask.starts_with("input ")), "no real input is asked of it: {asked:#?}");

    let (page, asked) = Scripted::new(true);
    let mut tab = tab_on(page);
    tab.observe(false).unwrap();
    let results = act(&mut tab, vec![Kind::Key { keys: "Enter".into() }]);
    assert!(results[0].ok, "{}", results[0].error);
    assert!(asked.lock().unwrap().contains(&r#"input Key { chord: "Enter" }"#.to_owned()));
}

#[test]
fn a_gate_that_refuses_keeps_the_action_from_running_and_is_shown_the_page_seen() {
    let (page, asked) = Scripted::new(true);
    let shown = Arc::new(Mutex::new(Vec::new()));
    let mut tab = tab_on(page).with_judge(Some(Box::new(Refusing(shown.clone()))));
    tab.observe(false).unwrap();
    let results = act(&mut tab, vec![Kind::Navigate { url: "https://other.example/".into() }]);
    assert_eq!(results[0].error, "refused by the gate");
    assert!(!asked.lock().unwrap().iter().any(|ask| ask.starts_with("navigate")));
    assert_eq!(*shown.lock().unwrap(), [(URL.to_owned(), Some(("d1".to_owned(), URL.to_owned())))]);
}

#[test]
fn a_detail_the_run_was_not_handed_is_not_typed_and_nothing_after_it_runs() {
    let (page, asked) = Scripted::new(true);
    let mut tab = tab_on(page);
    tab.observe(false).unwrap();
    let results = act(
        &mut tab,
        vec![
            Kind::Type { text: String::new(), secret: true, vault: Some("national-id".into()) },
            Kind::Navigate { url: "https://example.org/next".into() },
        ],
    );
    assert!(results[0].error.contains("\"national-id\" was not handed"), "{}", results[0].error);
    assert!(results[1].error.starts_with("not run: "), "{}", results[1].error);
    assert!(!asked.lock().unwrap().iter().any(|ask| ask.starts_with("input") || ask.starts_with("navigate")));
    // Once it is handed, it is typed.
    tab.keep_secret("national-id", "123-45-6789");
    let results = act(&mut tab, vec![Kind::Type { text: String::new(), secret: true, vault: Some("national-id".into()) }]);
    assert!(results[0].ok, "{}", results[0].error);
    assert!(asked.lock().unwrap().contains(&r#"input Text("123-45-6789")"#.to_owned()));
}

#[test]
fn a_read_only_run_does_not_click() {
    let (page, asked) = Scripted::new(true);
    let mut tab = tab_on(page).reading_only(true);
    tab.observe(false).unwrap();
    let results = act(&mut tab, vec![Kind::Click { x: 10., y: 10., modifiers: String::new() }]);
    assert!(results[0].error.starts_with("not run: the person set the agent to Read only"), "{}", results[0].error);
    assert!(!asked.lock().unwrap().iter().any(|ask| ask.starts_with("input")));
}

#[test]
fn pages_read_out_of_sight_start_together_keep_the_tab_and_go_with_the_next_look() {
    let (page, asked) = Scripted::new(true);
    let mut tab = tab_on(page).with_tabs(true);
    tab.look.saw("https://writer.example/draft".into(), Viewport::default());
    let urls: Vec<_> = (0..40).map(|i| format!("https://source{i}.example/")).collect();
    let results = act(&mut tab, vec![Kind::ReadPages { urls: urls.clone(), extract: vec![] }]);
    assert_eq!(results[0].detail, "Read 40 of 40 pages. The current tab stayed open.", "{}", results[0].error);
    assert_eq!(tab.look.observation().map(|(url, _)| url.as_str()), Some("https://writer.example/draft"));
    let asked = asked.lock().unwrap().clone();
    assert_eq!((asked.first(), asked.last()), (Some(&format!("open research {urls:?}")), Some(&"close research".to_owned())));
    let look = tab.observe(false).unwrap();
    assert_eq!(look.pages_read.iter().map(|page| page.url.as_str()).collect::<Vec<_>>(), urls);
    assert!(tab.pages_read.is_empty());
}

/// The preview of the run's tab is each look's own picture (docs/full-agent-harness.md §11 W4): it asks the page nothing
/// more than the look does, and a tab nobody watches hands none.
#[test]
fn each_look_hands_its_picture_as_the_tab_s_preview_and_asks_the_page_nothing_more() {
    let pictured = || {
        let (mut page, asked) = Scripted::new(true);
        let mut out = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut out).encode_image(&image::RgbImage::new(800, 600)).unwrap();
        page.picture = out;
        (page, asked)
    };
    let (page, asked_plain) = pictured();
    let mut plain = tab_on(page);
    let plain_look = plain.observe(false).unwrap();
    let (page, asked) = pictured();
    let previews = Arc::new(Mutex::new(Vec::new()));
    let kept = previews.clone();
    let mut tab = tab_on(page).with_previews(Some(Arc::new(move |preview: Preview| kept.lock().unwrap().push(preview))));
    let look = tab.observe(false).unwrap();
    assert!(!look.screenshot.is_empty() && look.screenshot == plain_look.screenshot);
    assert_eq!(*previews.lock().unwrap(), [Preview { picture: look.screenshot.clone(), url: look.url.clone() }]);
    assert_eq!(*asked.lock().unwrap(), *asked_plain.lock().unwrap());
    tab.observe(false).unwrap();
    assert_eq!(previews.lock().unwrap().len(), 2, "one preview a look");
}


/// The person's hand on the tab (docs/full-agent-harness.md §11 W4b): while they hold it the run waits, what it planned
/// on its last look is not run once they took it, and after a look at the page as it is now the run acts again.
#[test]
fn what_the_run_planned_before_the_person_took_its_tab_is_not_run_and_it_acts_again_after_a_fresh_look() {
    let (page, asked) = Scripted::new(true);
    let hand = Hand::default();
    let mut tab = Tab::new(Box::new(page), Pace::default().with_hand(Some(hand.clone())), Teller::new(|_| {}));
    tab.observe(false).unwrap();
    // The person takes the tab while the model thinks, and gives it back a moment later.
    hand.take();
    let giving = {
        let hand = hand.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(120));
            hand.give_back();
        })
    };
    let started = Instant::now();
    let results = act(&mut tab, vec![Kind::Key { keys: "Enter".into() }, Kind::Navigate { url: "https://example.org/next".into() }]);
    giving.join().unwrap();
    assert!(started.elapsed() >= Duration::from_millis(100), "the run waited while the person had the tab");
    assert!(results.iter().all(|result| result.skipped && !result.ok), "{results:?}");
    assert!(results[0].error.contains("fresh look"), "{}", results[0].error);
    assert!(!asked.lock().unwrap().iter().any(|ask| ask.starts_with("input") || ask.starts_with("navigate")));
    let look = tab.observe(false).unwrap();
    assert_eq!(look.url, URL);
    let results = act(&mut tab, vec![Kind::Key { keys: "Enter".into() }]);
    assert!(results[0].ok, "{}", results[0].error);
}

#[test]
fn a_hidden_editor_does_not_receive_a_table_as_unverified_keystrokes() {
    let (page,asked) = Scripted::new(true);
    let tab = tab_on(page);
    let state = json!({"editable":true,"offscreenEditor":true});
    assert!(tab.type_text("Title\tSource\nOne\tTwo",false,&state).unwrap_err().contains("paste"));
    assert!(asked.lock().unwrap().is_empty());
}

#[test]
fn parallel_readers_feed_the_same_tabs_workspace_in_source_order() {
    use crate::{ports::{Model,ModelRequest,ModelResponse,Error},run::{Agent,Config},task::Task,profile::Profile};
    struct Readers(Mutex<usize>, Condvar);
    impl Model for Readers {
        fn name(&self) -> &str { "reader" }
        fn complete(&self, request: ModelRequest) -> Result<ModelResponse,Error> {
            assert_eq!(request.schema_name,"research_rows");
            let mut n = self.0.lock().unwrap();
            *n += 1;
            self.1.notify_all();
            let (n, _) = self.1.wait_timeout_while(n,Duration::from_secs(3),|n| *n < 5).unwrap();
            assert_eq!(*n,5);
            let data:Value = serde_json::from_str(&request.messages[1].text).unwrap();
            let rows:Vec<_> = data["sources"].as_array().unwrap().iter().rev()
                .map(|p| json!({"id":p["id"], "values":[p["url"],"A page"]})).collect();
            let mut reply = ModelResponse{content:json!({"rows":rows}).to_string(),..Default::default()};
            reply.usage.output_tokens = 2;
            Ok(reply)
        }
    }
    let agent = Agent::new(Config::default(),Box::new(Readers(Mutex::new(0),Condvar::new())));
    let mut task = Task::new("Collect a table of pages");
    task.browser.session = true;
    let id = agent.start(task, Profile::default());
    let (page,_) = Scripted::new(true);
    let mut tab = tab_on(page).with_tabs(true);
    let urls:Vec<_> = (0..40).map(|i|format!("https://source{i}.example/")).collect();
    let read = Kind::ReadPages{urls:urls.clone(),extract:vec!["url".into(),"title".into()]};
    let session = agent.session(&id).unwrap();
    session.lock().unwrap().by_id.insert("a0".into(),Action::new("a0",read.clone()));
    let results = act(&mut tab,vec![read]);
    let mut obs = tab.observe(false).unwrap();
    obs.results = results;
    crate::conduct::research::collect(&agent,&id,&mut tab,&mut obs).unwrap();
    assert_eq!(session.lock().unwrap().usage.output_tokens,10);
    assert!(obs.pages_read.iter().all(|p| !p.extracted.is_empty() && p.page.is_some()));
    let eval = Kind::Eval {origin:String::new(),source:"return [sid.check(),sid.table()]".into(),
        write:false,skills:vec![],allowed:vec![]};
    let results = act(&mut tab,vec![eval]);
    assert!(results[0].ok,"{}",results[0].error);
    let data:Value = serde_json::from_str(&results[0].detail).unwrap();
    assert_eq!(data[0],json!({"count":40,"unique":40,"failed":[],"missing":[]}));
    assert_eq!(data[1][0],json!(["url","title"]));
    for (i,url) in urls.iter().enumerate() { assert_eq!(data[1][i+1],json!([url,"A page"])); }
}

#[test]
fn diagnostics_reach_disk_before_a_step_finishes_without_table_or_script_contents() {
    use crate::{run::{Agent,Config},task::Task,profile::Profile};
    let (model,_)=crate::testing::Sequenced::new(&["{}"]);
    let root=std::env::temp_dir().join(format!("sid-diagnostic-test-{}-{}",std::process::id(),time::OffsetDateTime::now_utc().unix_timestamp_nanos()));
    let agent=Agent::new(Config::default(),model).with_trace_dir(&root);
    let id=agent.start(Task::new("exercise logging"),Profile::default());
    let (page,_)=Scripted::new(true);
    let mut tab=tab_on(page).with_view("full");
    agent.connect_diagnostics(&id,&mut tab);
    tab.observe(false).unwrap();
    let results=act(&mut tab,vec![Kind::Eval{
        origin:String::new(),source:"return googleSheets.create('private title', [['private cell']])".into(),write:false,
        skills:vec!["google-sheets".into()],allowed:vec![]
    }]);
    assert!(!results[0].ok);
    let log=std::fs::read_to_string(root.join(&id).join("diagnostics.jsonl")).unwrap();
    let _=std::fs::remove_dir_all(&root);
    assert!(!log.contains("private title") && !log.contains("private cell"));
    let events:Vec<Value>=log.lines().map(|line|serde_json::from_str(line).unwrap()).collect();
    assert!(events.iter().all(|e|e["id"]==id && e["step"].is_number() && e["schema"]==1));
    assert_eq!(events[0]["view"],"full");
    assert!(events.iter().any(|e|e["phase"]=="observe.attempt"));
    assert!(events.iter().any(|e|e["phase"]=="sheets.validate"),"{log}");
    assert!(!events.iter().any(|e|e["phase"]=="sheets.editor.start"));
}

#[test]
fn a_human_check_in_one_background_tab_does_not_hide_the_other_result() {
    let (page, _) = Scripted::new(true);
    let mut tab = tab_on(page).with_tabs(true);
    let results = act(
        &mut tab,
        vec![Kind::ReadPages {
            urls: vec![
                "https://blocked.example/".into(),
                "https://source.example/".into(),
            ],
            extract: vec![],
        }],
    );
    assert!(results[0].ok);
    let obs = tab.observe(false).unwrap();
    assert!(!obs.pages_read[0].was_read());
    assert_eq!(
        crate::conduct::diagnostics::reason(&obs.pages_read[0].note),
        "human_verification"
    );
    assert!(obs.pages_read[1].was_read());
}

/// A page whose click lands on a native dropdown, and whose dropdown has the keyboard.
fn on_a_dropdown() -> (Tab, Arc<Mutex<Vec<String>>>) {
    let (mut page, asked) = Scripted::new(true);
    page.dropdown = true;
    let mut tab = tab_on(page);
    tab.observe(false).unwrap();
    (tab, asked)
}

#[test]
fn a_click_on_a_native_dropdown_gives_it_the_keyboard_and_opens_no_list() {
    let (mut tab, asked) = on_a_dropdown();
    let results = act(&mut tab, vec![Kind::Click { x: 10., y: 10., modifiers: String::new() }]);
    assert!(results[0].error.is_empty(), "{}", results[0].error);
    let asked = asked.lock().unwrap();
    assert!(asked.iter().any(|ask| ask.starts_with("script input") && ask.contains(r#""type":"dropdown""#)), "{asked:#?}");
    assert!(!asked.iter().any(|ask| ask.contains("Pressed")), "no press, so no native list: {asked:#?}");
}

#[test]
fn a_click_on_anything_else_is_a_click() {
    let (page, asked) = Scripted::new(true);
    let mut tab = tab_on(page);
    tab.observe(false).unwrap();
    act(&mut tab, vec![Kind::Click { x: 10., y: 10., modifiers: String::new() }]);
    let asked = asked.lock().unwrap();
    assert!(asked.iter().any(|ask| ask.contains("Pressed")), "{asked:#?}");
}

#[test]
fn a_key_that_opens_a_focused_dropdowns_list_is_not_sent_and_a_letter_is() {
    let (mut tab, asked) = on_a_dropdown();
    let results = act(&mut tab, vec![Kind::Key { keys: "ArrowDown".into() }]);
    assert_eq!(results[0].error, super::dropdown::OPENS_LIST);
    assert!(!asked.lock().unwrap().iter().any(|ask| ask.starts_with("input Key")));
    tab.observe(false).unwrap();
    let results = act(&mut tab, vec![Kind::Key { keys: "j".into() }]);
    assert!(results[0].error.is_empty(), "{}", results[0].error);
    assert!(asked.lock().unwrap().iter().any(|ask| ask.starts_with("input Key")), "a letter picks by its first letter");
}

#[test]
fn a_choice_gives_its_dropdown_the_keyboard_before_it_chooses() {
    let (mut tab, asked) = on_a_dropdown();
    let mut choose = Action::new("a0", Kind::Choose { option: "January".into(), hint: String::new() });
    choose.target = Some(crate::action::Target { id: 7, role: "combobox".into(), name: "Month".into(), ..Default::default() });
    let results = tab.act(&[choose]).unwrap();
    assert!(results[0].error.is_empty(), "{}", results[0].error);
    let asked = asked.lock().unwrap();
    let focus = asked.iter().position(|ask| ask.starts_with("script input") && ask.contains(r#""id":7"#));
    let chose = asked.iter().position(|ask| ask.starts_with("script choose"));
    assert!(matches!((focus, chose), (Some(focus), Some(chose)) if focus < chose), "{asked:#?}");
    assert!(!asked.iter().any(|ask| ask.contains("Pressed")), "no press, so no native list: {asked:#?}");
}


mod form;
