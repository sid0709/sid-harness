//! An office whose page is behind a sign-in, as a browser shows it: the door, a code it may send, the form of the renewal, and what it says once
//! that is sent. The page writes back what it was given, in more spellings than one, and its pictures show it too: every place where private
//! words can be read is drawn in one colour, which no picture that is sent or kept may have.

use std::{
    collections::BTreeMap,
    io::Cursor,
    sync::{Arc, Mutex},
    time::Duration,
};

use base64::Engine;

use super::super::{Page, Seen};
use crate::{
    action::{Action, Kind},
    conduct::{Cards, RunBrowser, RunHost},
    forms::{After, FieldKind, Filling, FormButton, FormField, FormFill, PageForm},
    mission::Told,
    observe::{ActionResult, Observation},
    page::{PageMap, PageNode},
    ports::{Browser, Error},
    secrets::Secrets,
    work::Workspace,
};

/// What private words are drawn in.
pub(in super::super) const INK: [u8; 3] = [30, 200, 60];

pub(in super::super) const NAME: &str = "robin.reed";
pub(in super::super) const PASSWORD: &str = "Quiet-Harbour-7";
pub(in super::super) const CODE: &str = "QX7-RM2";
pub(in super::super) const NUMBER: &str = "KT 40-118";
/// What no model, file or picture may have, in whatever spelling.
pub(in super::super) const PRIVATE: [&str; 3] = [PASSWORD, CODE, NUMBER];

/// The boxes of each page and its button, by their numbers.
const FIRST: u32 = 2;
const SECOND: u32 = 3;
const BUTTON: u32 = 4;

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(in super::super) enum Stage {
    #[default]
    Door,
    Code,
    Renewal,
    Sent,
}

/// The office, and what it does.
#[derive(Default)]
pub(in super::super) struct Office {
    pub(in super::super) stage: Stage,
    /// How many times it does not take the sign-in, and says so with the words it was given.
    pub(in super::super) refuses: u32,
    /// It sends a code after the password.
    pub(in super::super) codes: bool,
    /// Its fields show what is typed, or the person has it show their password.
    pub(in super::super) open: bool,
    /// Its form has no button that a person could press: it is sent another way.
    pub(in super::super) buttonless: bool,
    /// It writes back the words it was given on every page after.
    pub(in super::super) echoes: bool,
    /// What the fields of the page in view hold.
    pub(in super::super) held: BTreeMap<u32, String>,
    /// What it says of a sign-in it did not take.
    pub(in super::super) said: String,
    /// What was typed, by whoever typed it, and how many looks had private words in the clear before they were taken out.
    pub(in super::super) typed: Vec<String>,
    pub(in super::super) inked: usize,
}

impl Office {
    /// The page's form was sent with what its fields hold.
    fn send(&mut self) {
        let given = std::mem::take(&mut self.held);
        if self.stage == Stage::Door && self.refuses > 0 {
            self.refuses -= 1;
            self.said = format!("The password {} is not right.", given.get(&SECOND).cloned().unwrap_or_default());
            return;
        }
        self.said.clear();
        self.stage = match self.stage {
            Stage::Door if self.codes => Stage::Code,
            Stage::Door | Stage::Code => Stage::Renewal,
            Stage::Renewal | Stage::Sent => Stage::Sent,
        };
    }

    /// The person types it into the page's own fields.
    pub(in super::super) fn by_hand(&mut self, words: &[(u32, &str)]) {
        for (field, words) in words {
            self.typed.push((*words).to_owned());
            self.held.insert(*field, (*words).to_owned());
        }
    }

    /// The person presses the page's button themselves.
    pub(in super::super) fn sent_by_hand(&mut self) {
        self.send();
    }

    fn address(&self) -> &'static str {
        match self.stage {
            Stage::Door => "https://permits.example/enter",
            Stage::Code => "https://permits.example/code",
            Stage::Renewal => "https://permits.example/renew",
            Stage::Sent => "https://permits.example/sent",
        }
    }

    fn fields(&self) -> Vec<(u32, FieldKind, &'static str)> {
        match self.stage {
            Stage::Door => vec![(FIRST, FieldKind::Username, "E-mail"), (SECOND, FieldKind::Password, "Password")],
            Stage::Code => vec![(FIRST, FieldKind::Code, "Code")],
            Stage::Renewal => vec![(FIRST, FieldKind::Other, "Full name"), (SECOND, FieldKind::Other, "Licence number")],
            Stage::Sent => Vec::new(),
        }
    }

    fn button(&self) -> &'static str {
        match self.stage {
            Stage::Door => "Sign in",
            Stage::Code => "Verify",
            Stage::Renewal => "Send the renewal",
            Stage::Sent => "",
        }
    }

    fn holds(&self, field: u32) -> String {
        let own = if self.stage == Stage::Renewal && field == FIRST { "Robin Reed" } else { "" };
        self.held.get(&field).cloned().unwrap_or_else(|| own.to_owned())
    }

    fn form(&self) -> Option<PageForm> {
        let fields: Vec<FormField> = self
            .fields()
            .into_iter()
            .map(|(id, kind, name)| FormField {
                id: id.into(),
                kind,
                card: None,
                name: name.into(),
                required: true,
                holds: self.holds(id).chars().count(),
                masked: kind == FieldKind::Password && !self.open,
                boxes: 1,
            })
            .collect();
        let button = (!self.buttonless).then(|| FormButton { id: BUTTON.into(), name: self.button().into() });
        (!fields.is_empty()).then(|| PageForm { id: 1, url: self.address().into(), fields, button, ..PageForm::default() })
    }

    fn nodes(&self) -> Vec<PageNode> {
        let node = |id: u32, role: &str, name: &str| PageNode { id, role: role.into(), name: name.into(), x: 5.0, y: 10.0 * f64::from(id), w: 60.0, h: 8.0, ..Default::default() };
        let heading = match self.stage {
            Stage::Door if !self.said.is_empty() => self.said.as_str(),
            Stage::Door => "Sign in to go on",
            Stage::Code => "We sent you a code",
            Stage::Renewal => "Renew your permit",
            Stage::Sent => "Your renewal was sent. Reference 4-118.",
        };
        let mut nodes = vec![node(1, "text", heading)];
        for (id, kind, name) in self.fields() {
            let held = self.holds(id);
            let password = kind == FieldKind::Password;
            let shown = if password && !self.open { "•".repeat(held.chars().count()) } else { held.clone() };
            nodes.push(PageNode {
                value: shown,
                kind: if password { "password" } else { "text" }.into(),
                secret: kind.is_private(),
                veiled: (password && self.open && !held.is_empty()).then_some(true),
                ..node(id, "textbox", name)
            });
        }
        if !self.button().is_empty() {
            nodes.push(node(BUTTON, "button", self.button()));
        }
        if self.echoes && matches!(self.stage, Stage::Renewal | Stage::Sent) {
            let again: Vec<String> = self.typed.iter().flat_map(|words| [words.clone(), words.replace('-', " ").to_uppercase(), words.replace(['-', ' '], "").to_lowercase()]).collect();
            nodes.push(node(5, "text", &format!("Signed in as {NAME}. You wrote: {}.", again.join(", "))));
        }
        nodes
    }
}

/// Letters and digits alone, in small letters: what two spellings of the same words have in common.
pub(in super::super) fn bare(words: &str) -> String {
    words.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Whether private words stand in `text`, in any spelling.
pub(in super::super) fn tells(text: &str) -> Option<&'static str> {
    let text = bare(text);
    PRIVATE.into_iter().find(|words| text.contains(&bare(words)))
}

/// The picture of a page: each place where private words can be read in ink. Every page has a corner of its own.
fn drawn(stage: Stage, nodes: &[PageNode]) -> (String, bool) {
    let mut picture = image::RgbImage::from_pixel(80, 60, image::Rgb([240, 240, 240]));
    let mut fill = |x: u32, y: u32, w: u32, h: u32, colour: [u8; 3]| {
        for (x, y) in (y..(y + h).min(60)).flat_map(|y| (x..(x + w).min(80)).map(move |x| (x, y))) {
            picture.put_pixel(x, y, image::Rgb(colour));
        }
    };
    fill(70, 12 * stage as u32, 10, 12, [20, 20, 20]);
    let inked: Vec<&PageNode> = nodes.iter().filter(|node| tells(&node.name).or(tells(&node.value)).is_some()).collect();
    for node in &inked {
        fill(node.x as u32, node.y as u32, node.w as u32, node.h as u32, INK);
    }
    let mut png = Vec::new();
    picture.write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
    (format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png)), !inked.is_empty())
}

/// The secure form, and nothing else the person can be asked on.
pub(in super::super) const IN_FORM: Cards = Cards { secure_form: true, unclear: false };

/// A platform whose browser shows the office.
pub(in super::super) struct Counter {
    pub(in super::super) cards: Cards,
    pub(in super::super) seen: Seen,
    pub(in super::super) office: Arc<Mutex<Office>>,
}

impl RunHost for Counter {
    fn page_in_view(&self) -> Option<(String, String)> {
        None
    }
    fn browser(&self, _tabs: bool, _read_only: bool) -> Box<dyn RunBrowser> {
        Box::new(Shown { page: Page { seen: self.seen.clone(), url: String::new() }, office: self.office.clone(), secrets: Secrets::default() })
    }
    fn on_sites(&self, sites: &[String], address: &str) -> bool {
        sites.iter().any(|site| address.starts_with(&format!("https://{site}/")))
    }
    fn cards(&self) -> Cards {
        self.cards
    }
}

struct Shown {
    page: Page,
    office: Arc<Mutex<Office>>,
    /// What the person gave privately, which only this browser types.
    secrets: Secrets,
}

impl Browser for Shown {
    fn observe(&mut self, survey: bool) -> Result<Observation, Error> {
        let mut look = self.page.observe(survey)?;
        let mut office = self.office.lock().unwrap();
        let nodes = office.nodes();
        let (picture, inked) = drawn(office.stage, &nodes);
        office.inked += usize::from(inked);
        (look.url, look.title, look.screenshot, look.page) = (office.address().into(), "The permit office".into(), picture, Some(PageMap { nodes }));
        let boxes = self.secrets.scrub(&mut look);
        self.secrets.paint(&mut look, &boxes);
        Ok(look)
    }

    fn act(&mut self, actions: &[Action]) -> Result<Vec<ActionResult>, Error> {
        for action in actions {
            let at = action.target.as_ref().map_or(0, |target| target.id);
            let mut office = self.office.lock().unwrap();
            match &action.kind {
                Kind::Type { vault: Some(key), .. } => {
                    let words = self.secrets.get(key).expect("a detail the browser holds");
                    office.typed.push(words.clone());
                    office.held.insert(at, words);
                }
                Kind::Type { text, .. } => {
                    office.held.insert(at, text.clone());
                }
                Kind::Click { .. } if at == BUTTON => office.send(),
                _ => {}
            }
        }
        let results = self.page.act(actions)?;
        Ok(results.into_iter().map(|result| ActionResult { proved: true, ..result }).collect())
    }
}

impl RunBrowser for Shown {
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
    fn forget_secret(&self, key: &str) {
        self.secrets.forget(key);
    }
    fn forms(&mut self) -> Result<Vec<PageForm>, String> {
        Ok(self.office.lock().unwrap().form().into_iter().collect())
    }
    fn fill_form(&mut self, fill: &FormFill) -> Result<Filling, String> {
        let mut office = self.office.lock().unwrap();
        for (field, key) in &fill.values {
            let words = self.secrets.get(key).expect("a detail the browser holds");
            office.typed.push(words.clone());
            office.held.insert(*field as u32, words);
        }
        if !fill.press {
            return Ok(Filling::Filled);
        }
        office.send();
        Ok(Filling::Pressed)
    }
    fn after_form(&mut self, sent: &PageForm, _: Duration) -> Result<After, String> {
        let office = self.office.lock().unwrap();
        Ok(match office.form() {
            Some(form) if form.url == sent.url => After::Again { form },
            Some(form) if form.fields.iter().any(|field| field.kind.is_private()) => After::Next { form },
            _ => After::Gone,
        })
    }
    fn focus_survey(&mut self, _focus: Vec<f64>) {}
}
