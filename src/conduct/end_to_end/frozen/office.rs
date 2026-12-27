//! The page of an office that renews permits, as a browser shows it: a form of two fields and a button, the words it
//! answers with once it is sent, and, in front of the form where a scene wants it, a question only a person may answer.

use std::{collections::BTreeMap, time::Duration};

use super::super::{Page, Seen};
use crate::{
    action::{Action, Kind},
    conduct::{Cards, RunBrowser, RunHost},
    mission::Told,
    observe::{ActionResult, Observation},
    page::{PageMap, PageNode},
    ports::{Browser, Error},
    secrets::Secrets,
    work::Workspace,
};

/// The fields of the form and its button, by their numbers on the page.
const NAME: u32 = 2;
const NUMBER: u32 = 3;
const SEND: u32 = 4;

/// A platform whose browser shows the office's page.
pub(super) struct Office {
    pub(super) seen: Seen,
    /// For how many looks the page asks its question before it shows the form.
    pub(super) asks: usize,
    /// What the person can be asked on.
    pub(super) cards: Cards,
}

impl RunHost for Office {
    fn page_in_view(&self) -> Option<(String, String)> {
        None
    }
    fn browser(&self, _tabs: bool, _read_only: bool) -> Box<dyn RunBrowser> {
        let page = Page { seen: self.seen.clone(), url: String::new() };
        Box::new(Form { page, asks: self.asks, secrets: Secrets::default(), held: BTreeMap::new(), sent: false })
    }
    fn on_sites(&self, sites: &[String], address: &str) -> bool {
        sites.iter().any(|site| address.starts_with(&format!("https://{site}/")))
    }
    fn cards(&self) -> Cards {
        self.cards
    }
}

/// The page, with what its fields hold.
struct Form {
    page: Page,
    asks: usize,
    /// What the person gave privately, which only this browser types.
    secrets: Secrets,
    held: BTreeMap<u32, String>,
    sent: bool,
}

impl Browser for Form {
    fn observe(&mut self, survey: bool) -> Result<Observation, Error> {
        let mut look = self.page.observe(survey)?;
        let node = |id: u32, role: &str, name: &str| PageNode {
            id,
            role: role.into(),
            name: name.into(),
            kind: if role == "textbox" { "text".into() } else { String::new() },
            value: self.held.get(&id).cloned().unwrap_or_default(),
            x: 5.0,
            y: 10.0 * f64::from(id),
            w: 60.0,
            h: 8.0,
            ..Default::default()
        };
        look.title = "Renew a permit".into();
        let nodes = if self.asks > 0 {
            vec![node(1, "heading", "One question first"), node(NAME, "textbox", "What is seven and two?")]
        } else if self.sent {
            vec![node(1, "text", "Your renewal was sent. Reference 4-118.")]
        } else {
            vec![node(1, "heading", "Renew your permit"), node(NAME, "textbox", "Full name"), node(NUMBER, "textbox", "Licence number"), node(SEND, "button", "Send the renewal")]
        };
        look.page = Some(PageMap { nodes });
        // The form has another picture than what comes before it and after it, by which a run sees that the page moved on.
        look.screenshot = crate::testing::look(self.asks == 0 && !self.sent, &[]).screenshot;
        self.asks = self.asks.saturating_sub(1);
        let boxes = self.secrets.scrub(&mut look);
        self.secrets.paint(&mut look, &boxes);
        Ok(look)
    }

    fn act(&mut self, actions: &[Action]) -> Result<Vec<ActionResult>, Error> {
        for action in actions {
            let at = action.target.as_ref().map_or(0, |target| target.id);
            match &action.kind {
                Kind::Type { text, vault: None, .. } => {
                    self.held.insert(at, text.clone());
                }
                Kind::Type { vault: Some(key), .. } => {
                    self.held.insert(at, self.secrets.get(key).expect("a detail the browser holds"));
                }
                Kind::Click { .. } if at == SEND => self.sent = true,
                _ => {}
            }
        }
        let results = self.page.act(actions)?;
        Ok(results.into_iter().map(|result| ActionResult { proved: true, ..result }).collect())
    }
}

impl RunBrowser for Form {
    fn work_with(&mut self, files: Workspace) {
        self.page.work_with(files);
    }
    fn tell(&self, told: Told) {
        self.page.tell(told);
    }
    fn check(&self) -> Result<(), String> {
        self.page.check()
    }
    fn wait(&self, duration: Duration) -> Result<(), String> {
        self.page.wait(duration)
    }
    fn open(&mut self, url: &str) -> Result<(), Error> {
        self.page.open(url)
    }
    fn shows(&self, url: &str) -> bool {
        self.page.shows(url)
    }
    fn hide_cursor(&self) {}
    fn release_pickers(&mut self) {}
    fn keep_secret(&self, key: &str, value: &str) {
        self.secrets.set(BTreeMap::from([(key.to_owned(), value.to_owned())]));
    }
    fn focus_survey(&mut self, _focus: Vec<f64>) {}
}
