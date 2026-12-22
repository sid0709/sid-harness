//! What became of the click that sent the page or went on, as the page's own words say it.
//!
//! A recorded run made an account on a site that would not make it. The site took the code of its human check and said so, by
//! dropping its message about the code; what it said instead was that the account could not be created. The run read that as
//! the code being wrong, and typed a new one again and again until the person stopped it. The harness had asked whether the
//! page refused the click once, while the page was still loading, and knew one kind of refusal: an answer missing or wrong.
//!
//! So the click is judged here once the page has settled, on what came with it and what went away: whether the page is still
//! at work on it, took it, refused it for an answer, or refused it for another reason. The page's sentence is quoted to the
//! model; what no sentence of the page says is a guess, and is told as one (`cause.rs`). A page that refuses twice in a row
//! brings the thinking on. Nothing counts the tries down: a wrong answer is put right and sent again as before.

use super::*;
use crate::page::PageMap;
use crate::run::Step;

mod asked;
pub(crate) mod cause;
mod ending;
mod told;
mod words;

use asked::Outcome;
pub(super) use ending::ends_for;
pub use words::PageWords;

/// A refusal for another reason that still shows brings the thinking on again at the model's third look since it came, then at
/// the sixth, the twelfth...: a run may go round without ever sending the page again.
const THINK_AGAIN_AFTER: u32 = 3;

/// The last click that sent the page or went on, until it is judged.
#[derive(Clone, Debug, PartialEq)]
pub struct Pressed {
    /// The page it was made on: its address, without the fragment, and what it said just before.
    url: String,
    before: PageWords,
    /// The id of the click, the click as it is told (`the click on "Send"`), and its control, as it is found again.
    id: String,
    click: String,
    control: String,
    /// Whether the plan went on past it while the check of its batch is still being made (`Agent::defer_check`).
    checking: bool,
    /// How many times the page was waited for because it was still at work on the click.
    waits: u32,
    /// What the page said when it was last asked about with nothing to tell.
    read: Option<PageWords>,
}

/// A refusal the page gave, until the page takes the click or refuses it again.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Refusal {
    /// The address, without its fragment, of the page that says so, and the click it refused, as it is told.
    pub(super) url: String,
    pub(super) click: String,
    /// How many times in a row it refused, and how many of the last of those it gave this same reason.
    pub(super) times: u32,
    pub(super) same: u32,
    /// Whether it gave another reason than an answer.
    pub(super) other: bool,
    /// The page's sentence, empty when no line of the page says so.
    pub(super) said: String,
    /// The sentences of the refusals before this one that the page no longer shows.
    pub(super) gone: Vec<String>,
    /// The last cause the model gave that no sentence of the page states (`cause.rs`), and whether it was told so since this
    /// refusal came.
    pub(super) guess: Option<String>,
    pub(super) guess_told: bool,
    /// How many looks the model had since the one it was told at.
    pub(super) looks: u32,
    /// Whether a stop for it was sent back.
    pub(super) sent_back: bool,
}

impl Session {
    /// Keeps the last click among these results that sent the page or went on, with what the page said before it. Anything else
    /// done to the page since leaves nothing to judge the click by, and lets it go.
    pub(crate) fn note_pressed(&mut self, results: &[crate::observe::ActionResult], before: Option<&PageMap>) {
        let mut touched = false;
        let mut pressed = None;
        for action in results.iter().filter(|result| result.ok && !result.held && !result.skipped).filter_map(|result| self.by_id.get(&result.id)) {
            if leaves_page(action.commit) {
                pressed = Some(action);
            } else {
                touched |= !matches!(action.kind, Kind::Wait { .. } | Kind::Scroll { .. }) && !action.kind.screen_independent();
            }
        }
        let url = self.last_look.as_ref().map(|look| without_fragment(&look.url).to_string());
        if let (Some(click), Some(url)) = (pressed, url) {
            let control = click.target.as_ref().map(|target| words::identity(&target.role, &target.name)).unwrap_or_default();
            let (id, click) = (click.id.clone(), told::the_click(click));
            self.pressed = Some(Pressed { url, before: PageWords::of(before), id, click, control, checking: false, waits: 0, read: None });
        } else if touched {
            self.pressed = None;
        }
    }

    /// The plan goes on past a click among these results, all since the model last looked, with no look of its own: the checker saw
    /// what the model expected of the click, so the page took it. While that check is still being made, its answer says so
    /// (`settle_pressed`).
    pub(crate) fn went_past_pressed(&mut self, step: &Step, results: &[crate::observe::ActionResult]) {
        let waits = step.actions.iter().all(|action| matches!(action.kind, Kind::Wait { .. }));
        let Some(pressed) = self.pressed.as_mut().filter(|pressed| results.iter().any(|result| result.id == pressed.id)) else { return };
        if waits || self.unsure_checks > 0 {
            return;
        }
        if self.pending_check.is_some() {
            pressed.checking = true;
        } else {
            self.page_took_pressed();
        }
    }

    /// Takes in the check that was made while the plan went on past the click. Anything but a "yes" leaves the click to be judged.
    pub(crate) fn settle_pressed(&mut self, confirmed: bool) {
        let went_past = self.pressed.as_mut().is_some_and(|pressed| std::mem::take(&mut pressed.checking));
        if went_past && confirmed {
            self.page_took_pressed();
        }
    }

    /// The page took the click: there is nothing to judge, and the refusals before it are over.
    fn page_took_pressed(&mut self) {
        self.pressed = None;
        self.refusal = None;
    }

    /// The refusal the page in view still stands by: it is on its address, and the sentence it gave still shows.
    pub(crate) fn refusal_here(&self, obs: &Observation) -> Option<&Refusal> {
        let refusal = self.refusal.as_ref().filter(|refusal| refusal.url == without_fragment(&obs.url))?;
        let shows = refusal.said.is_empty() || obs.page.is_none() || PageWords::of(obs.page.as_ref()).still(&refusal.said).is_some();
        shows.then_some(refusal)
    }

    /// Whether that refusal says why the screen stays as it is: it was told at this very look, or no answer can change it. The line
    /// about a screen that did not change, which takes a message still showing for an old one, is then not told.
    pub(crate) fn refusal_explains(&self, obs: &Observation) -> bool {
        self.refusal_here(obs).is_some_and(|refusal| refusal.other || refusal.looks == 0)
    }

    /// The line on that refusal which comes with a look, empty when there is none to tell.
    pub(crate) fn refusal_line(&self, obs: &Observation) -> String {
        self.refusal_here(obs).map(told::standing).unwrap_or_default()
    }
}

impl Agent {
    /// Judges the last click that sent the page or went on, when the page has settled and the model is about to look, and tells
    /// the model of a refusal. The wait to make instead of that look, while the page is still at work on the click.
    pub(crate) fn judge_pressed(&self, s: &mut Session, obs: &Observation) -> Option<Action> {
        let wait = match s.pressed.take() {
            Some(pressed) => self.read_answer(s, obs, pressed),
            None => {
                self.follow_refusal(s, obs);
                None
            }
        };
        if wait.is_none() {
            s.tell_guess(obs);
        }
        wait
    }

    /// Reads what the page answered to the click, and keeps the click while it has not. The wait to make, while it is at work.
    fn read_answer(&self, s: &mut Session, obs: &Observation, mut pressed: Pressed) -> Option<Action> {
        if !self.checks_available() {
            return None;
        }
        let here = without_fragment(&obs.url).to_string();
        let now = PageWords::of(obs.page.as_ref());
        // Another page, that is not the same form drawn again: the click went through.
        if here != pressed.url && !now.same_form(&pressed.before, &pressed.control) {
            s.refusal.take_if(|refusal| refusal.url == pressed.url);
            return None;
        }
        let earlier = s.refusal.clone().filter(|refusal| refusal.url == pressed.url || refusal.url == here);
        let fresh = now.new_since(&pressed.before);
        // Where the page can be read and has not a word more than before the click, there is nothing to judge yet.
        let mute = obs.page.is_some() && obs.notes.is_empty() && fresh.is_empty() && now.loud.is_empty() && now.marked.is_empty() && earlier.is_none();
        if mute || pressed.read.as_ref() == Some(&now) || !self.checks_on(s) {
            s.pressed = Some(pressed);
            self.follow_refusal(s, obs);
            return None;
        }
        let Some((mut outcome, said)) = self.ask_pressed(s, obs, &pressed, &now, earlier.as_ref()) else {
            s.pressed = Some(pressed);
            return None;
        };
        self.log_event(s, "submit", serde_json::json!({"outcome": outcome.option(), "click": pressed.click, "said": said, "new": fresh.len(), "waits": pressed.waits, "refusedBefore": earlier.as_ref().map_or(0, |refusal| refusal.times)}));
        // A refusal is told on what the page says: one that no line of the map bears out, no field it marks as wrong and nothing the
        // browser reports beside it, is only what the decision model thinks.
        let borne_out = !said.is_empty() || obs.page.is_none() || !obs.notes.is_empty() || (outcome == Outcome::Answers && !now.marked.is_empty());
        if matches!(outcome, Outcome::Answers | Outcome::Other) && !borne_out {
            outcome = Outcome::Silent;
        }
        match outcome {
            Outcome::Working => {
                // The page may have been waited for already, as one that was loading.
                pressed.waits = pressed.waits.max(s.hollow_waits) + 1;
                let waits = pressed.waits;
                if waits > self.config.hollow_waits {
                    s.notes.push(told::still_working(&pressed.click));
                    s.pressed = Some(pressed);
                    return None;
                }
                s.pressed = Some(pressed);
                let ms = (self.config.hollow_wait_ms * waits as u64).min(self.config.hollow_wait_max_ms);
                self.log_stream(s, crate::ask::STREAM_STALLS, serde_json::json!({"kind": "submit_wait", "ms": ms, "wait": waits}));
                Some(Action::new(format!("s{}p{waits}", s.step), Kind::Wait { ms }))
            }
            Outcome::Accepted => {
                s.refusal.take_if(|refusal| refusal.url == pressed.url || refusal.url == here);
                None
            }
            // An answer may still come: the click is asked about again when the page says something else.
            Outcome::Silent => {
                pressed.read = Some(now);
                s.pressed = Some(pressed);
                self.follow_refusal(s, obs);
                None
            }
            Outcome::Answers | Outcome::Other => {
                let refusal = Refusal { url: here, click: pressed.click, times: 1, same: 1, other: outcome == Outcome::Other, said, ..Default::default() };
                self.tell_refused(s, obs, refusal, earlier, &now, &fresh);
                None
            }
        }
    }

    /// Puts the questions to the decision model: what became of the click, and which line of the page says so. Nothing when it
    /// could not be asked.
    fn ask_pressed(&self, s: &mut Session, obs: &Observation, pressed: &Pressed, now: &PageWords, earlier: Option<&Refusal>) -> Option<(Outcome, String)> {
        let decider = self.decider_for(s)?;
        let lines = asked::lines_to_ask(pressed, now, earlier);
        let mut state = page_state(obs, s.task.dom_mode(), false);
        state.push(Part::Text(asked::since_the_click(pressed, now, earlier)));
        let started = SystemTime::now();
        let answered = decider.decide(Decision { state, questions: asked::questions(&pressed.click, &lines), rule: "submit" });
        s.pending_calls.push(ModelCall::decision("what became of the click that sends the page", answered.as_ref(), started));
        let verdicts = answered.ok()?;
        s.usage.add(verdicts.usage);
        asked::read(&verdicts, &lines)
    }

    /// Keeps the refusal, with what stands from the one before it, and tells the model. The next click that commits is held for one
    /// look when the page refused an answer, so that what it asks for is set first; from the second refusal in a row on, the step is
    /// planned with the thinking on.
    fn tell_refused(&self, s: &mut Session, obs: &Observation, mut refusal: Refusal, earlier: Option<Refusal>, now: &PageWords, fresh: &[String]) {
        if let Some(earlier) = earlier {
            refusal.times += earlier.times;
            refusal.gone = earlier.gone;
            if earlier.other == refusal.other && words::alike(&earlier.said, &refusal.said) {
                refusal.same += earlier.same;
                refusal.guess = earlier.guess;
            } else if !earlier.said.is_empty() && !refusal.gone.contains(&earlier.said) {
                refusal.gone.push(earlier.said);
            }
            refusal.gone.retain(|line| now.still(line).is_none());
        }
        if refusal.times > 1 {
            s.escalate_next = self.escalation.is_some();
        }
        let empty: Vec<String> = s.empty_fields_on(&obs.url).iter().map(|name| name.to_string()).collect();
        s.notes.push(told::refused(&refusal, now, fresh, &empty));
        if !refusal.other {
            s.send_refused = true;
            s.survey_again = true;
        }
        s.refusal = Some(refusal);
    }

    /// Follows a refusal that stands from look to look of the model.
    fn follow_refusal(&self, s: &mut Session, obs: &Observation) {
        if s.refusal_here(obs).is_none() {
            return;
        }
        let Some(refusal) = s.refusal.as_mut() else { return };
        refusal.looks += 1;
        let round = refusal.looks / THINK_AGAIN_AFTER;
        if refusal.other && refusal.looks % THINK_AGAIN_AFTER == 0 && round.is_power_of_two() {
            s.escalate_next = self.escalation.is_some();
        }
    }
}

#[cfg(test)]
mod tests;
