//! The port is one the harness can hold and ask from any thread: a page made of scripts answers it.

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::{FileAsk, FileHandle, Frame, Input, Navigation, Page, PageError, PageId, SessionFetch};
use crate::action::Kind;

/// A page that answers each ask from a script, and keeps what it was asked.
#[derive(Default)]
struct Scripted {
    asked: Mutex<Vec<String>>,
}

impl Scripted {
    fn note(&self, what: String) -> Result<Value, PageError> {
        self.asked.lock().unwrap().push(what);
        Ok(json!({}))
    }
}

impl Page for Scripted {
    fn frame(&self, page: PageId) -> Result<Frame, PageError> {
        self.note(format!("frame {page:?}"))?;
        Ok(Frame { url: "https://example.org/".into(), document: "d1".into(), ..Frame::default() })
    }
    fn ready(&self, page: PageId) -> Result<(), PageError> {
        self.note(format!("ready {page:?}")).map(|_| ())
    }
    fn script(&self, page: PageId, operation: &str, args: Value) -> Result<Value, PageError> {
        self.note(format!("script {page:?} {operation} {args}"))
    }
    fn picture(&self, _page: PageId) -> Result<Vec<u8>, PageError> {
        Err(PageError::no_answer("The page gave no picture."))
    }
    fn real_input(&self) -> bool {
        false
    }
    fn input(&self, input: Input) -> Result<(), PageError> {
        self.note(format!("input {input:?}")).map(|_| ())
    }
    fn navigate(&self, to: Navigation) -> Result<Value, PageError> {
        self.note(format!("navigate {to:?}"))
    }
    fn tab_state(&self) -> Result<Value, PageError> {
        self.note("tab state".into())
    }
    fn tabs(&self) -> Result<Value, PageError> {
        self.note("tabs".into())
    }
    fn tab(&self, action: &Kind) -> Result<Value, PageError> {
        self.note(format!("tab {action:?}"))
    }
    fn open_research(&self, urls: Vec<String>) -> Result<Value, PageError> {
        self.note(format!("research {urls:?}"))
    }
    fn close_research(&self) {
        let _ = self.note("close research".into());
    }
    fn files(&self, ask: FileAsk) -> Result<Value, PageError> {
        self.note(format!("files {ask:?}"))
    }
    fn session_fetch(&self, request: SessionFetch) -> Result<Value, PageError> {
        self.note(format!("fetch {}", request.url))
    }
    fn session_cookies(&self, address: &str) -> Result<Value, PageError> {
        self.note(format!("cookies {address}"))
    }
    fn looked(&self) {
        let _ = self.note("looked".into());
    }
}

#[test]
fn a_page_is_asked_one_thing_at_a_time_from_any_thread_and_its_errors_read_as_words() {
    let page: Arc<dyn Page> = Arc::new(Scripted::default());
    let research = page.clone();
    std::thread::spawn(move || {
        research.ready(PageId::Research(0)).unwrap();
        research.script(PageId::Research(0), "snapshot", Value::Null).unwrap();
    })
    .join()
    .unwrap();
    assert_eq!(page.frame(PageId::Run).unwrap().document, "d1");
    page.input(Input::Key { chord: "Enter".into() }).unwrap();
    page.files(FileAsk::Disabled(FileHandle::Object("o1".into()))).unwrap();
    let error = page.picture(PageId::Run).unwrap_err();
    assert!(error.no_answer);
    let said: String = error.into();
    assert_eq!(said, "The page gave no picture.");
    assert!(!page.real_input(), "a page with no real input says so");
}
