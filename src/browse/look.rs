//! The run's look at its page, over the platform's page (`Page`): the page map from the page script, the picture taken
//! to the viewport's size, the survey of a long page, the start page, and the waits for a page that loads or for a
//! navigation the engine has not committed yet. Moved from Sid's desktop browser (`browser.rs`, `browser/profile.rs`,
//! `browser/actions/port.rs`) as it was. The run's browser (`Tab`) works the page from what a look leaves.

use std::{
    io::Cursor,
    sync::Mutex,
    time::{Duration, Instant},
};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use image::GenericImageView as _;
use serde_json::{Value, json};
use time::format_description::well_known::Rfc3339;

use super::{BLANK, Pace, Page, PageError, PageId, rest::{self, Before, Rest, Touched}, web_address};
use crate::{
    mission::Told,
    observe::{Observation, Shell, SurveyScreen, Viewport},
    page::{PageMap, PageNode},
    ports::{Error, ErrorKind},
    tools::clock,
    words::{phrase, t},
};

#[cfg(test)]
mod tests;

/// How long the run asks for no picture after one that did not come, so that a page that presents
/// no frame does not cost every look that wait.
const PICTURE_PAUSE: Duration = Duration::from_secs(3);

enum ObservationError {
    Retry(String),
    /// The page is on its way to another document: there is nothing to see of it yet.
    Leaving(String),
    LoadFailed(String),
}

impl From<PageError> for ObservationError {
    fn from(error: PageError) -> Self {
        Self::Retry(error.into())
    }
}

impl From<String> for ObservationError {
    fn from(error: String) -> Self {
        Self::Retry(error)
    }
}

/// What the run knows of its page from its last look.
pub struct Look {
    pub(super) diagnostics: Option<super::Diagnostics>,
    phase: &'static str,
    /// Whether the page script is ready on the run's tab's document: made afresh at each look.
    ready: bool,
    last_cursor: Option<(f64, f64)>,
    observation: Option<(String, Viewport)>,
    last_document: Option<(String, String)>,
    waiting_for_document: bool,
    layout_revision: u64,
    started: time::OffsetDateTime,
    survey_focus: Vec<f64>,
    /// Until when no picture is asked for, after one that did not come (`PICTURE_PAUSE`).
    pictures_paused: Mutex<Option<Instant>>,
    /// What was done to the page and is not over yet, as far as the run knows, and when the run last looked.
    touched: Option<Touched>,
    looked: Option<Instant>,
}

impl Default for Look {
    fn default() -> Self {
        Self::new()
    }
}

impl Look {
    /// The look of a run that starts now.
    pub fn new() -> Self {
        Self {
            diagnostics: None,
            phase: "start",
            ready: false,
            last_cursor: None,
            observation: None,
            last_document: None,
            waiting_for_document: false,
            layout_revision: 0,
            started: time::OffsetDateTime::now_utc(),
            survey_focus: Vec::new(),
            pictures_paused: Mutex::new(None),
            touched: None,
            looked: None,
        }
    }

    /// Forgets the page: the run's tab is another one now.
    pub fn reset_page(&mut self) {
        self.ready = false;
        self.observation = None;
        self.last_cursor = None;
        self.last_document = None;
        self.waiting_for_document = false;
        self.layout_revision = 0;
        self.touched = None;
        self.looked = None;
    }

    /// Whether the page script is ready on the page: a look made it so.
    pub fn ready(&self) -> bool {
        self.ready
    }

    /// Whether the page's controls may be used: a look made the page script ready on the page.
    pub fn ready_to_act(&self) -> Result<(), String> {
        if self.ready {
            Ok(())
        } else {
            Err("Open a website before using page controls.".into())
        }
    }

    /// The address and the viewport of the page the run saw last.
    pub fn observation(&self) -> Option<&(String, Viewport)> {
        self.observation.as_ref()
    }

    /// Takes `url` and `viewport` as the page the run saw last, as a look leaves them.
    pub fn saw(&mut self, url: String, viewport: Viewport) {
        self.observation = Some((url, viewport));
    }

    /// The document the run saw last: the engine's id of it, and its address.
    pub fn document(&self) -> Option<&(String, String)> {
        self.last_document.as_ref()
    }

    /// A navigation went out: the next look waits for the document it brings.
    pub fn navigated(&mut self) {
        self.waiting_for_document = true;
    }

    /// Something was done to the page since `began` that may show on it now or in a moment (`typed`: into a field of it): the next
    /// look waits until the page is at rest.
    pub(super) fn touched(&mut self, began: Instant, typed: bool) {
        let first = self.touched.filter(|touched| !touched.seen).map_or(began, |touched| touched.first);
        self.touched = Some(Touched { first, last: Instant::now(), typed, seen: false });
    }

    /// The page was given time since `began`: the next look is taken as soon as it is at rest, from what was done to it before.
    pub(super) fn waited(&mut self, began: Instant) {
        self.touched.get_or_insert(Touched { first: began, last: began, typed: false, seen: false });
    }

    /// The page script's layout revision at the last look.
    pub fn layout_revision(&self) -> u64 {
        self.layout_revision
    }

    /// Where the next survey looks first, in the page's pixels from its top.
    pub fn focus_survey(&mut self, focus: Vec<f64>) {
        self.survey_focus = focus;
    }

    pub fn hide_cursor(&self, page: &dyn Page) {
        if self.ready {
            let _ = page.script(PageId::Run, "cursor", Value::Null);
        }
    }

    pub fn move_cursor(&mut self, page: &dyn Page, x: f64, y: f64, click: bool) {
        if self.ready {
            self.last_cursor = Some((x, y));
            let _ = page.script(PageId::Run, "cursor", json!([x, y, click]));
        }
    }

    fn capture(&self, page: &dyn Page, viewport: Viewport) -> Result<String, String> {
        let paused = self.pictures_paused.lock().ok().and_then(|until| *until);
        if paused.is_some_and(|until| Instant::now() < until) {
            return Err("The page gave no picture a moment ago.".into());
        }
        let bytes = page.picture(PageId::Run).inspect_err(|error| {
            if error.no_answer
                && let Ok(mut until) = self.pictures_paused.lock()
            {
                *until = Some(Instant::now() + PICTURE_PAUSE);
            }
        })?;
        let picture = image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg).map_err(|error| error.to_string())?;
        if picture.dimensions() == (viewport.width, viewport.height) {
            return Ok(format!("data:image/jpeg;base64,{}", STANDARD.encode(&bytes)));
        }
        // CDP input and DOM coordinates use CSS pixels even when the surface is HiDPI.
        let picture = picture.resize_exact(viewport.width, viewport.height, image::imageops::FilterType::Triangle);
        let mut output = Cursor::new(Vec::new());
        picture.write_to(&mut output, image::ImageFormat::Jpeg).map_err(|error| error.to_string())?;
        Ok(format!("data:image/jpeg;base64,{}", STANDARD.encode(output.into_inner())))
    }

    fn capture_survey(&self, page: &dyn Page, pace: &Pace, base: &Observation) -> Result<Vec<SurveyScreen>, String> {
        let viewport = base.viewport;
        let last = (viewport.page_height - f64::from(viewport.height)).max(0.);
        let stride = f64::from(viewport.height) * 0.8;
        let mut positions: Vec<_> = self
            .survey_focus
            .iter()
            .filter(|value| value.is_finite())
            .map(|y| (*y - stride / 2.).clamp(0., last))
            .take(4)
            .collect();
        positions.extend((0..8).map(|index| (f64::from(index) * stride).min(last)));
        positions.sort_by(f64::total_cmp);
        positions.dedup_by(|a, b| (*a - *b).abs() < 8.);
        let mut screens = Vec::new();
        let result = (|| {
            for y in positions {
                // The picture there is shows the page where it stood, wherever the survey has scrolled it since.
                let (screenshot, stood) = if (y - viewport.scroll_y).abs() < 8. && !base.screenshot.is_empty() {
                    (base.screenshot.clone(), Some(viewport.scroll_y))
                } else {
                    scroll(page, viewport.scroll_x, y, true, None)?;
                    pace.wait(Duration::from_millis(70))?;
                    (self.capture(page, viewport)?, None)
                };
                let position = page.script(PageId::Run, "measure", Value::Null)?;
                if position["url"].as_str() != Some(base.url.as_str()) {
                    return Err(t("The page navigated during the survey.").into());
                }
                let shown = stood.or_else(|| position["viewport"]["scrollY"].as_f64());
                screens.push(SurveyScreen { screenshot, scroll_y: shown.unwrap_or(y) });
            }
            Ok(screens)
        })();
        let _ = scroll(page, viewport.scroll_x, viewport.scroll_y, true, None);
        result
    }

    /// Waits until the page of the document `loader` is at rest (`rest.rs`).
    fn rest(&mut self, page: &dyn Page, pace: &Pace, loader: &str, late: &mut dyn FnMut()) -> Result<Rest, ObservationError> {
        self.phase = "rest";
        let last = self.last_document.as_ref().filter(|(document, _)| document == loader);
        if self.waiting_for_document && last.is_some() {
            // The document before the one the run goes to: it is looked at only to see whether it is still that one.
            let leaves = page.asked(PageId::Run).is_some_and(|asked| asked.iter().any(|one| one.leaves && one.ended.is_none()));
            return if leaves { Err(ObservationError::Leaving(t("Waiting for the browser to commit the navigation.").into())) } else { Ok(Rest::default()) };
        }
        let rest = rest::come_to_rest(page, pace, &Before { touched: self.touched, looked: self.looked, new: last.is_none() }, late);
        if let (Some(log), Ok(rest)) = (&self.diagnostics, &rest) {
            log(json!({"phase": "observe.rest", "elapsedMs": rest.ms, "known": rest.known, "touched": self.touched.is_some(), "new": last.is_none()}));
        }
        pace.check()?;
        let Err(_) = rest else { return Ok(rest?) };
        // The page went elsewhere meanwhile, and the next try is of the page it went to; or it cannot be asked, and is looked at as it is.
        let now = page.frame(PageId::Run)?;
        match now.load_failure {
            Some(reason) => Err(ObservationError::LoadFailed(reason)),
            None if now.document != loader => Err(ObservationError::Leaving(t("The page is still loading.").into())),
            None => Ok(Rest::default()),
        }
    }

    fn observe_once(&mut self, page: &dyn Page, pace: &Pace, survey: bool, started: Instant, late: &mut dyn FnMut()) -> Result<Observation, ObservationError> {
        self.phase = "frame";
        self.hide_cursor(page);
        let frame = page.frame(PageId::Run)?;
        if let Some(reason) = &frame.load_failure {
            return Err(ObservationError::LoadFailed(reason.clone()));
        }
        if frame.start_page {
            self.ready = false;
            self.last_cursor = None;
            self.last_document = None;
            self.waiting_for_document = false;
            let viewport = Viewport { width: 800, height: 600, page_width: 800., page_height: 600., ..Viewport::default() };
            return Ok(Observation {
                url: BLANK.into(),
                title: "Sid start page".into(),
                viewport,
                page: Some(PageMap {
                    nodes: vec![
                        PageNode { id: 1, role: "heading".into(), name: "Sid start page".into(), x: 10., y: 10., w: 250., h: 30., ..PageNode::default() },
                        PageNode {
                            id: 2,
                            role: "text".into(),
                            name: "This is a new tab. Navigate to a website or to a web search for the user’s request.".into(),
                            x: 10.,
                            y: 45.,
                            w: 450.,
                            h: 30.,
                            ..PageNode::default()
                        },
                    ],
                }),
                ..Observation::default()
            });
        }
        let loader = frame.document;
        self.phase = "ready";
        page.ready(PageId::Run)?;
        self.ready = true;
        let rest = self.rest(page, pace, &loader, late)?;
        let settle = started.elapsed() < rest::WHOLE;
        let result: Result<Observation, String> = (|| {
            self.phase = "snapshot";
            let snapshot = page.script(PageId::Run, "snapshot", Value::Null)?;
            self.layout_revision = snapshot["revision"].as_u64().unwrap_or_default();
            let mut observation: Observation = serde_json::from_value(snapshot).map_err(|err| err.to_string())?;
            if let Some(load) = &mut observation.load {
                load.at_rest = rest.known;
            }
            if self.waiting_for_document
                && self.last_document.as_ref().is_some_and(|(previous_loader, url)| *previous_loader == loader && *url == observation.url)
            {
                return Err(t("Waiting for the browser to commit the navigation.").into());
            }
            if web_address(&observation.url).is_none() {
                return Err(t("Sid needs a regular web page to continue.").into());
            }
            if observation.url == BLANK || observation.load.as_ref().is_some_and(|load| !load.drawn) {
                return Err(t("The page is still loading.").into());
            }
            if settle && (observation.load.as_ref().is_some_and(|load| !load.idle)
                || observation.frame.as_ref().is_some_and(|f| f["timedOut"] == true)) {
                return Err(t("The page is still loading.").into());
            }
            let viewport = observation.viewport;
            if !viewport.has_size() {
                return Err(t("The browser reported an empty viewport.").into());
            }
            self.phase = "capture";
            let capture = Instant::now();
            let shot = self.capture(page, viewport);
            if let Some(frame) = &mut observation.frame && frame.is_object() {
                frame["captureMs"] = json!(capture.elapsed().as_millis());
                frame["captured"] = json!(shot.is_ok());
            }
            if let Ok(screenshot) = shot {
                observation.screenshot = screenshot;
                if survey {
                    observation.survey = self.capture_survey(page, pace, &observation)?;
                }
            } else {
                observation.notes.push("The browser could only provide the page map for this look.".into());
            }
            self.phase = "measure";
            let after = page.script(PageId::Run, "measure", Value::Null)?;
            if after["url"].as_str() != Some(observation.url.as_str())
                || after["viewport"]["width"].as_u64() != Some(u64::from(viewport.width))
                || after["viewport"]["height"].as_u64() != Some(u64::from(viewport.height))
            {
                return Err(t("The page changed during observation.").into());
            }
            fill_browser(page, &mut observation);
            Ok(observation)
        })();
        if let Ok(look) = &result {
            self.last_document = Some((loader, look.url.clone()));
            self.waiting_for_document = false;
            self.touched = self.touched.filter(|_| !rest.known).map(|touched| Touched { seen: true, ..touched });
            self.looked = Some(Instant::now());
            let w = f64::from(look.viewport.width);
            let h = f64::from(look.viewport.height);
            let (x, y) = self.last_cursor.unwrap_or((w - 38., h - 42.));
            self.move_cursor(page, x.clamp(0., (w - 1.).max(0.)), y.clamp(0., (h - 1.).max(0.)), false);
        }
        result.map_err(ObservationError::Retry)
    }

    /// A look at the run's page: it waits, telling the person after a second, up to twenty seconds for a page it can
    /// read, and lists the run's tabs on it when the run has them. What the platform adds to a look (the pages read out
    /// of sight, a secret taken out) it adds to what this gives.
    pub fn observe(&mut self, page: &dyn Page, pace: &Pace, survey: bool, tabs: bool, tell: &dyn Fn(Told)) -> Result<Observation, Error> {
        let started = Instant::now();
        let mut announced = false;
        let mut late = || {
            if !announced {
                tell(Told::Progress(t("Waiting for the page to load").into()));
                announced = true;
            }
        };
        let mut attempt=0;
        loop {
            attempt+=1;
            let start=Instant::now();
            let result=self.observe_once(page, pace, survey, started, &mut late);
            if let Some(log)=&self.diagnostics {
                let failure=result.as_ref().err().map(|err| match err {
                    ObservationError::LoadFailed(reason) | ObservationError::Leaving(reason) | ObservationError::Retry(reason) => crate::conduct::diagnostics::reason(reason),
                });
                log(json!({"phase":"observe.attempt","at":self.phase,"attempt":attempt,
                    "elapsedMs":start.elapsed().as_millis(),"failure":failure,"ok":result.is_ok()}));
            }
            let pause = match result {
                Ok(mut observation) => {
                    // The person's own clock beside UTC: a run that writes a time for them read it from a clock tool,
                    // a step of its own, twice in one run.
                    if let Ok(started) = self.started.format(&Rfc3339)
                        && let Ok(now) = time::OffsetDateTime::now_utc().format(&Rfc3339)
                        && let Ok(local) = clock::local_now().format(&Rfc3339)
                    {
                        observation.notes.push(format!("{}{started}. Current observation at {now} ({local} on the person's clock).", crate::observe::CLOCK_NOTE));
                    }
                    self.observation = Some((observation.url.clone(), observation.viewport));
                    if tabs {
                        observation.tabs = serde_json::from_value(page.tabs().map_err(|error| browser_error(error.into()))?)
                            .map_err(|error| browser_error(error.to_string()))?;
                    }
                    return Ok(observation);
                }
                Err(ObservationError::LoadFailed(reason)) => {
                    return Err(browser_error(phrase("The browser could not open the page ({}).", &[&reason])));
                }
                Err(ObservationError::Retry(error) | ObservationError::Leaving(error)) if started.elapsed() >= Duration::from_secs(20) => {
                    return Err(Error::new(ErrorKind::Transport, phrase("Timed out waiting for a readable page. {}", &[&error])));
                }
                Err(ObservationError::Leaving(_)) => Duration::from_millis(50),
                Err(ObservationError::Retry(_)) => Duration::from_millis(250),
            };
            if started.elapsed() >= Duration::from_secs(1) {
                late();
            }
            pace.wait(pause).map_err(browser_error)?;
        }
    }

    /// The page's state now (the page script's `measure`), when it is still the page of the last look and its
    /// viewport has the same size.
    pub fn measured(&self, page: &dyn Page) -> Result<Value, String> {
        let state = page.script(PageId::Run, "measure", Value::Null)?;
        if let Some((url, viewport)) = &self.observation
            && (state["url"].as_str() != Some(url.as_str())
                || state["viewport"]["width"].as_u64() != Some(u64::from(viewport.width))
                || state["viewport"]["height"].as_u64() != Some(u64::from(viewport.height)))
        {
            // The run of 2026-12-21 09:04 was told this once between two looks that saw the same address and size.
            crate::words::diagnostic(
                "look",
                &format!("the tab changed after the look: {url} {}x{} then {} {}x{}", viewport.width, viewport.height,
                    state["url"], state["viewport"]["width"], state["viewport"]["height"]),
            );
            return Err("The tab changed after Sid looked. A fresh observation is needed.".into());
        }
        Ok(state)
    }
}

/// Scrolls the run's page to `x`, `y` (`absolute`) or by them, or a node of the page map (`id`) into view.
pub fn scroll(page: &dyn Page, x: f64, y: f64, absolute: bool, id: Option<u32>) -> Result<(), String> {
    if !x.is_finite() || !y.is_finite() {
        return Err("The requested scroll position is invalid.".into());
    }
    let result = page.script(PageId::Run, "scroll", json!([x, y, absolute, id]))?;
    if result.as_bool() != Some(true) {
        return Err("The scroll target is no longer on the page.".into());
    }
    Ok(())
}

/// The browser's own buttons for one look.
fn fill_browser(page: &dyn Page, observation: &mut Observation) {
    let mut shell = Shell::default();
    // Sid's tab strip knows whether the tab can go back or forward (`Event::TabState`): nothing is asked of the page.
    if let Ok(tab) = page.tab_state() {
        shell.can_go_back = tab["canGoBack"].as_bool().unwrap_or_default();
        shell.can_go_forward = tab["canGoForward"].as_bool().unwrap_or_default();
    }
    shell.loading = observation.load.as_ref().is_some_and(|load| !load.idle);
    observation.shell = Some(shell);
}

fn browser_error(message: String) -> Error {
    Error::new(ErrorKind::Browser, message)
}
