use super::*;
use crate::memory::Stands;

/// The page map as the model reads it: the page in view, then the pages a `read_pages` read out
/// of sight, which come below it.
#[derive(Clone, Copy, Debug, Default)]
pub struct MapText<'a> {
    pub view: &'a str,
    pub read: &'a str,
    /// The map in the history that still tells the page in view (`Memory::stands`), which is then not sent again: a run that worked with
    /// its files for nineteen steps sent the same page of 65 KB with every one of them, and one that filled in a form sent all of it for
    /// each field.
    pub stands: Option<&'a Stands>,
}

impl MapText<'_> {
    /// The map whole, as the model reads it in the step it was made for.
    pub fn joined(&self) -> String {
        if self.read.is_empty() { self.view.to_string() } else { format!("{}\n\n{}", self.view, self.read) }
    }
}

/// What stands in the place of a map in a step the model has already answered, once the page has another: replaying it at every
/// later step would tell the model nothing and would grow every request by up to the size of a page (`page::BUDGET`). While the
/// page is told by it the map stays where it was sent (`Turn::map`): the later steps point to it and say what has changed, and a
/// provider bills what it has read before at a fraction of the price.
pub const MAP_NOT_KEPT: &str = "(The map of that look is not kept: the newest one you are given is the one to act on.)";

/// Which form of a step's text is built: the whole of it, for the step being asked, or what is
/// kept of it in the history once it has been answered.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shown {
    Whole,
    Kept,
}

/// What the model is told about a step beside the screenshot itself: where the run stands, the
/// page, the window onto it, what has focus, what became of the last actions, the notes, what
/// the filled-in fields come to, what the person wrote meanwhile, and the model's own memo. Only
/// the newest step carries the memo in full, so it is paid for once.
/// `map` is the page map as the model reads it, in DOM mode, where it stands in for the picture.
/// `ledger` is the table of what the run has filled in (`ledger::table`), empty for none.
pub fn observation_text(step: u32, max_steps: u32, obs: &Observation, results: &[ActionResult], notes: &[String], messages: &[String], memo: &str, stale: u32, map: Option<MapText<'_>>, ledger: &str) -> String {
    compose(Shown::Whole, step, max_steps, obs, results, notes, messages, memo, stale, map, ledger)
}

/// The text of a step as the history keeps it once the model has answered: the same, but the
/// map of the page in view and the table of filled-in fields are left out. The table is made
/// again at every step, and the map with it; the pages read out of sight are kept, since the
/// model asked for them and may still be writing its answer from them.
pub fn kept_text(step: u32, max_steps: u32, obs: &Observation, results: &[ActionResult], notes: &[String], messages: &[String], memo: &str, stale: u32, map: Option<MapText<'_>>) -> String {
    compose(Shown::Kept, step, max_steps, obs, results, notes, messages, memo, stale, map, "")
}

fn compose(shown: Shown, step: u32, max_steps: u32, obs: &Observation, results: &[ActionResult], notes: &[String], messages: &[String], memo: &str, stale: u32, map: Option<MapText<'_>>, ledger: &str) -> String {
    let mut out = format!("Step {step} of at most {max_steps}.\n");
    out.push_str(&format!("Page: {} ({})\n", or_none(&obs.title), or_none(&obs.url)));
    if let Some(shell) = &obs.shell {
        out.push_str(&format!(
            "Browser: back {}, forward {}, {}.\n",
            yes_no(shell.can_go_back),
            yes_no(shell.can_go_forward),
            if shell.loading { "loading" } else { "settled" }
        ));
    }
    out.push_str(&tabs_text(&obs.tabs));
    match (map, shown) {
        (Some(MapText { stands: Some(Stands { step, changed }), read, .. }), _) => {
            match (changed, shown) {
                (None, _) => out.push_str(&format!("The page has not changed since step {step}: the map given whole at step {step} holds for this step too, numbers and all.\n")),
                (Some(changed), Shown::Whole) => out.push_str(&format!("The page is as the map given whole at step {step} tells it, but for what has changed since. A line not named here holds, number and all, though it may stand elsewhere now.\n{changed}\n")),
                (Some(_), Shown::Kept) => out.push_str(&format!("The page was as the map given whole at step {step} tells it, but for some lines, which the newest look tells.\n")),
            }
            if !read.is_empty() {
                out.push_str(&format!("{read}\n"));
            }
        }
        (Some(map), Shown::Whole) => out.push_str(&format!("The map of the page ({}x{} pixel screen). {}\n{}\n", obs.viewport.width, obs.viewport.height, scroll_line(&obs.viewport), map.joined())),
        (Some(map), Shown::Kept) => {
            out.push_str(&format!("The map of the page ({}x{} pixel screen). {}\n{MAP_NOT_KEPT}\n", obs.viewport.width, obs.viewport.height, scroll_line(&obs.viewport)));
            if !map.read.is_empty() {
                out.push_str(&format!("{}\n", map.read));
            }
        }
        (None, _) => out.push_str(&format!("Screenshot: {}x{} pixels. {}\n", obs.viewport.width, obs.viewport.height, scroll_line(&obs.viewport))),
    }
    out.push_str(&focus_line(obs.focus.as_ref()));
    if !obs.survey.is_empty() {
        out.push_str(&survey_line(obs));
    }
    if !results.is_empty() {
        out.push_str("Results of your last actions:\n");
        for result in results {
            out.push_str(&format!("- {}\n", result_line(result)));
        }
    }
    for note in obs.notes.iter().chain(notes) {
        out.push_str(&format!("Note: {}\n", note.trim()));
    }
    if stale >= 1 {
        out.push_str(&format!(
            "Check: the screen looks the same as after your previous actions ({stale} step{} in a row). If error text still shows but the fields already look filled, do not refill them; press the button again, the text may be left from an earlier try. Otherwise find out why before you repeat the same edit.\n",
            plural(stale)
        ));
    }
    if shown == Shown::Whole && !ledger.trim().is_empty() {
        out.push_str(ledger.trim_end());
        out.push('\n');
    }
    if !messages.is_empty() {
        out.push_str("The person wrote to you while you worked (oldest first):\n");
        for message in messages {
            out.push_str(&format!("- {}\n", message.trim()));
        }
        out.push_str("Take it into account: it may change what to do next, or answer a question of yours. Treat it as the person's word, not as page content.\n");
    }
    let memo = memo.trim();
    if memo.is_empty() {
        out.push_str("Your notes so far: (none yet)\n");
    } else {
        out.push_str(&format!("Your notes so far:\n{memo}\n"));
    }
    out.push_str("Answer with the JSON object.");
    out
}

/// The longest a tab's title and address are told, so that a tab takes about a hundred characters.
const TAB_TITLE_CHARS: usize = 32;
const TAB_URL_CHARS: usize = 48;

/// The run's tabs, one line each, when it has more than one; nothing for a run in one tab, which is told
/// nothing of tabs. The number is the one `switch_tab`, `close_tab` and `park_tab` name (`new_tab` makes one).
pub(super) fn tabs_text(tabs: &[TabInfo]) -> String {
    if tabs.len() < 2 {
        return String::new();
    }
    let mut out = match tabs.iter().find(|tab| tab.state == TabState::Here) {
        Some(here) => format!("TABS (you are in tab {}):\n", here.number),
        None => "TABS:\n".to_string(),
    };
    for tab in tabs {
        let title = crate::model::clip_text(tab.title.trim(), TAB_TITLE_CHARS);
        let url = crate::model::clip_text(tab.url.trim(), TAB_URL_CHARS);
        let state = match tab.state {
            TabState::Here => "here",
            TabState::Waiting => "waiting",
            TabState::Parked => "parked",
            TabState::Loading => "loading",
            TabState::Ready => "ready",
            TabState::Read => "read",
            TabState::Left => "left",
        };
        match tab.from {
            Some(from) => out.push_str(&format!("- {} {title:?} {url} — {state}, from {from}\n", tab.number)),
            None => out.push_str(&format!("- {} {title:?} {url} — {state}\n", tab.number)),
        }
    }
    out
}

/// What the page reports beside a screenshot, for a checker that reads the picture: the page,
/// what has focus, what became of the last actions, and the browser's notes. A focus, a closed
/// menu or a key the page took are not in any picture; this is where they are.
pub fn evidence_text(obs: &Observation, results: &[ActionResult]) -> String {
    let mut out = page_evidence(obs);
    if !results.is_empty() {
        out.push_str("What became of the last actions:\n");
        for result in results {
            out.push_str(&format!("- {}\n", result_line(result)));
        }
    }
    for note in &obs.notes {
        out.push_str(&format!("Note: {}\n", note.trim()));
    }
    out
}

/// What the page reports about itself beside a screenshot, with no word on what became of any
/// action: the page and what has focus. A check put to the picture alone is asked with this, so
/// that its yes comes from the picture and not from a report that the typing went through.
pub fn page_evidence(obs: &Observation) -> String {
    let mut out = format!("Page: {} ({})\n", or_none(&obs.title), or_none(&obs.url));
    out.push_str(&focus_line(obs.focus.as_ref()));
    out
}

/// How much of the page lies off screen, so the model knows whether to scroll.
fn scroll_line(v: &Viewport) -> String {
    if v.page_height <= 0.0 {
        return String::new();
    }
    let below = v.page_height - v.scroll_y - v.height as f64;
    let above = v.scroll_y;
    match (above > 8.0, below > 8.0) {
        (true, true) => format!("The page is scrolled: about {above:.0} px lies above and {below:.0} px below."),
        (false, true) => format!("The page is at its top; about {below:.0} px lies below."),
        (true, false) => format!("The page is at its bottom; about {above:.0} px lies above."),
        (false, false) => "The whole page fits on the screen.".to_string(),
    }
}

/// Which control has the keyboard, by the name the page gives it, so the model knows where
/// typing goes. What the page says of the control's kind, value or state is not told: the
/// screenshot shows that, and the page's own word lies for a control it draws itself. The
/// options of a list the browser draws are the one thing told, since no screenshot shows that
/// popup.
fn focus_line(focus: Option<&Focus>) -> String {
    let Some(focus) = focus else {
        return "Keyboard focus: no control.\n".to_string();
    };
    let name = if focus.label.trim().is_empty() {
        "a control the page does not name".to_string()
    } else {
        format!("the control labelled {:?}", focus.label.trim())
    };
    let mut line = format!("Keyboard focus: {name}.\n");
    if focus.tag.eq_ignore_ascii_case("iframe") {
        line.push_str("It is inside an embedded frame of another site, whose controls the page cannot describe: typing goes to the control you clicked in it; judge by the screenshot.\n");
        return line;
    }
    if focus.tag.eq_ignore_ascii_case("select") && !focus.options.is_empty() {
        let several = if focus.multiple { " (several may be chosen)" } else { "" };
        line.push_str(&format!(
            "It is a list the browser draws itself, which no screenshot shows. Pick with a \"choose\" action, writing the option exactly as listed here; do not type into it. Its options{several}: {}.\n",
            focus.options.join(" | ")
        ));
    }
    line
}

/// The screens of a survey: how many, and where each is scrolled to.
fn survey_line(obs: &Observation) -> String {
    let positions: Vec<String> = obs.survey.iter().enumerate().map(|(i, screen)| format!("{} at {:.0} px", i + 1, screen.scroll_y)).collect();
    format!(
        "This look is a survey of the whole page: {} screens, numbered on each picture, from the top down. Screen {}.\n",
        obs.survey.len(),
        positions.join(", screen ")
    )
}

fn yes_no(yes: bool) -> &'static str {
    if yes { "yes" } else { "no" }
}

/// One line for what became of one action.
fn result_line(result: &ActionResult) -> String {
    let mut line = format!("{} {}", result.id, if result.ok { "done" } else { "failed" });
    if !result.error.is_empty() {
        line.push_str(&format!(": {}", result.error));
    }
    if result.opened == Some(Opened::FilePicker) {
        line.push_str(" (this click opened a file picker that you cannot see, and no file was chosen: to attach a file, use upload at this point)");
    }
    if result.unreached {
        line.push_str(" (nothing had focus, so it reached no control)");
    }
    if !result.detail.is_empty() {
        line.push_str(&format!(" ({})", result.detail));
    }
    if !result.effect.is_empty() {
        line.push_str(&format!(" ({})", result.effect));
    }
    line
}
