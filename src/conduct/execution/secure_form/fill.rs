//! What the person did with the form: filled it in, left it, or took the page over. What they typed goes into the page in one step of the
//! browser's, which presses the page's button with it when it may, and no look comes between.

use zeroize::Zeroizing;

use super::*;
use crate::forms::{After, CardPart, Filling, FormFill, PageForm};
use crate::run::private_form::{made_of, safe, still_there};
use crate::sealed::Sealed;

/// How long the page is watched for what comes after the form was sent.
const AFTER_FORM: Duration = Duration::from_secs(20);
/// How many steps of one thing follow each other in a form without the run looking at the page.
const MAX_STEPS: u32 = 4;

impl Forms {
    /// What comes of the person's `reply` to the form `id`. One for a form that is not up, or does not take it now, changes nothing.
    pub(super) fn reply(&mut self, desk: &mut Desk<'_, '_>, id: FormId, reply: FormReply) -> Result<End, String> {
        let Some(shown) = self.shown.as_mut().filter(|shown| shown.form.id.number == id.number) else { return Ok(End::Stays) };
        shown.since = Instant::now();
        match reply {
            FormReply::Fill { values } if shown.form.state.takes_words() => self.fill(desk, values),
            FormReply::ByHand if shown.form.state.is_open() => self.by_hand(desk),
            FormReply::Skip if shown.form.state.is_open() => self.skip(desk),
            _ => Ok(End::Stays),
        }
    }

    fn fill(&mut self, desk: &mut Desk<'_, '_>, values: Vec<(String, Sealed)>) -> Result<End, String> {
        self.close_answered(desk);
        // The view has shown that it is being filled in: it is told anew whatever comes.
        self.told = None;
        let Some(shown) = self.shown.as_mut() else { return Ok(End::Stays) };
        let given: Vec<(usize, Sealed)> = values
            .into_iter()
            .filter(|(_, words)| !words.is_empty())
            .filter_map(|(id, words)| shown.made.slots.iter().position(|slot| slot.field.id == id).map(|at| (at, words)))
            .collect();
        if given.is_empty() {
            self.show(desk);
            return Ok(End::Stays);
        }
        let filled: Vec<usize> = given.iter().map(|(at, _)| *at).collect();
        if shown.made.page.is_none() {
            return self.give_by_key(desk, given);
        }
        let press = shown.form.sends && shown.made.slots.iter().enumerate().all(|(at, slot)| !slot.field.required || filled.contains(&at));
        let made = shown.made.clone();
        self.turn(desk, FormState::Filling);
        let now = desk.forms()?;
        let Some(found) = still_there(&made, &now, press) else { return self.changed(desk) };
        let mut fill = FormFill { form: found.page.clone().unwrap_or_default(), values: Vec::new(), press };
        let mut kept = Vec::new();
        for (at, words) in given {
            let Some(field) = found.slots[at].on_page else { continue };
            let words = if found.slots[at].field.card == Some(CardPart::Number) { closed_up(words) } else { words };
            self.values += 1;
            // No detail of the person's vault has a key like it.
            let key = format!("form:{}", self.values);
            desk.browser.keep_secret(&key, words.open());
            fill.values.push((field, key.clone()));
            kept.push((key, words, found.slots[at].field.private));
        }
        let outcome = desk.browser.fill_form(&fill);
        desk.browser.check()?;
        if outcome == Ok(Filling::Changed) {
            for (key, ..) in kept {
                desk.browser.forget_secret(&key);
            }
            return self.changed(desk);
        }
        let Some(shown) = self.shown.as_mut() else { return Ok(End::Stays) };
        shown.made = found;
        for (key, words, private) in kept {
            if private { desk.commands.keep(key, words) } else { shown.names.push(key) }
        }
        match outcome {
            Ok(Filling::Pressed) => self.sent(desk, &filled, &fill.form),
            Ok(Filling::Filled) => {
                self.give(desk, &filled)?;
                self.turn(desk, FormState::Filled);
                Ok(End::Over)
            }
            // How far it came is not known when the browser cannot say: what was typed stays hidden, and nobody says that it was not typed.
            Ok(Filling::NotTaken { .. } | Filling::Changed) | Err(_) => {
                self.turn(desk, FormState::NotTaken);
                Ok(End::Stays)
            }
        }
    }

    /// The form was sent: what the page shows next says whether it was taken.
    fn sent(&mut self, desk: &mut Desk<'_, '_>, filled: &[usize], page: &PageForm) -> Result<End, String> {
        self.turn(desk, FormState::Sent);
        let after = desk.browser.after_form(page, AFTER_FORM);
        desk.browser.check()?;
        let Some(shown) = self.shown.as_mut() else { return Ok(End::Stays) };
        shown.since = Instant::now();
        match after {
            Ok(After::Again { form }) => {
                let sent = shown.made.page.as_ref().and_then(|page| page.button.clone()).map(|button| button.name);
                if let Some(found) = still_there(&shown.made, std::slice::from_ref(&form), false) {
                    shown.form.sends &= form.button.as_ref().map(|button| &button.name) == sent.as_ref();
                    shown.made = found;
                    shown.form.again += 1;
                    self.turn(desk, FormState::Open);
                    return Ok(End::Stays);
                }
                // It asks for something else now.
                if self.next(desk, &form) {
                    return Ok(End::Stays);
                }
                self.give(desk, filled)?;
                self.close(desk);
            }
            Ok(After::Next { form }) => {
                if self.next(desk, &form) {
                    return Ok(End::Stays);
                }
                self.give(desk, filled)?;
                self.done(desk);
            }
            Ok(After::Gone) => {
                self.give(desk, filled)?;
                self.done(desk);
            }
            // It was sent, and nobody knows what came of it: the run looks for itself, and nothing is kept.
            Err(_) => {
                self.give(desk, filled)?;
                self.close(desk);
            }
        }
        Ok(End::Over)
    }

    /// Goes on with the page's next form, when the run handed the page over: the password after the name, the code after the password. The
    /// answer to a question is one answer, and the run goes on after it.
    fn next(&mut self, desk: &mut Desk<'_, '_>, form: &PageForm) -> bool {
        let Some(shown) = self.shown.as_ref().filter(|shown| shown.steps + 1 < MAX_STEPS) else { return false };
        let Some(stop) = shown.stop.clone() else { return false };
        let Some(made) = Some(form).filter(|form| safe(form)).and_then(made_of) else { return false };
        let (follows, steps) = (shown.form.id.number, shown.steps + 1);
        // Leave is asked before the first form comes, and never between two.
        let sends = desk.press(&made) == Press::Goes;
        let mut next = Shown::new(made, Some(stop), form.url.clone(), sends);
        (next.form.follows, next.steps) = (follows, steps);
        self.put_up(desk, next);
        true
    }

    /// The run hears that it is given, in what `filled` names. A question whose field was left empty is not answered.
    fn give(&mut self, desk: &mut Desk<'_, '_>, filled: &[usize]) -> Result<(), String> {
        desk.resume()?;
        let Some(shown) = self.shown.as_mut() else { return Ok(()) };
        if shown.stop.is_none() {
            shown.leave_out(desk, filled)?;
        }
        desk.agent.form_given(desk.id, &shown.made.questions()).map_err(|error| error.to_string())
    }

    /// No field of the page is known for it: the run types it by its key, on the site it was given for.
    fn give_by_key(&mut self, desk: &mut Desk<'_, '_>, given: Vec<(usize, Sealed)>) -> Result<End, String> {
        desk.resume()?;
        let Some(shown) = self.shown.as_mut() else { return Ok(End::Stays) };
        for (at, words) in &given {
            let slot = &shown.made.slots[*at];
            let question = slot.question.as_deref().unwrap_or_default();
            let key = desk.agent.key_for(desk.id, &shown.url, question, &slot.field.name).map_err(|error| error.to_string())?;
            desk.browser.keep_secret(&key, words.open());
            desk.commands.keep(key.clone(), words.clone());
            shown.to_type.push(key);
        }
        shown.leave_out(desk, &given.iter().map(|(at, _)| *at).collect::<Vec<_>>())?;
        self.turn(desk, FormState::Filled);
        Ok(End::Over)
    }

    pub(super) fn by_hand(&mut self, desk: &mut Desk<'_, '_>) -> Result<End, String> {
        desk.resume()?;
        if let Some(shown) = self.shown.as_ref().filter(|shown| shown.stop.is_none() && shown.form.state != FormState::ByHand) {
            desk.agent.form_by_hand(desk.id, &shown.made.questions()).map_err(|error| error.to_string())?;
        }
        desk.browser.mind_passwords();
        self.turn(desk, FormState::ByHand);
        Ok(End::ByHand)
    }

    /// The person does not give it, and this site does not ask them again in this run.
    fn skip(&mut self, desk: &mut Desk<'_, '_>) -> Result<End, String> {
        let Some(shown) = self.shown.as_ref() else { return Ok(End::Stays) };
        self.skipped.insert(site(&shown.url));
        let left = match &shown.stop {
            Some(_) => desk.agent.stop_waiting(desk.id),
            // One they had taken over by hand waits for their hand no more.
            None if shown.form.state == FormState::ByHand => desk.agent.stop_waiting(desk.id),
            None => shown.made.questions().iter().try_for_each(|question| desk.agent.decline(desk.id, question)),
        };
        left.map_err(|error| error.to_string())?;
        // The view has taken the form away by itself.
        self.shown = None;
        self.told = None;
        desk.browser.tell(Told::Form(None));
        Ok(End::Skipped)
    }

    /// The page is not the one the form was made for: nothing was typed. The person is shown a form for what the page asks for now, when
    /// there is one, and else has the page.
    pub(super) fn changed(&mut self, desk: &mut Desk<'_, '_>) -> Result<End, String> {
        let Some(shown) = self.shown.as_ref() else { return Ok(End::Stays) };
        let (stop, url) = (shown.stop.clone(), shown.url.clone());
        let forms = desk.forms()?;
        let made = match &stop {
            _ if self.is_closed_to(&site(&url)) => None,
            Some(stop) => desk.agent.form_for_hand(desk.id, stop, &forms),
            None => {
                let questions = shown.made.questions();
                let asked: Vec<Question> = desk.agent.private_questions(desk.id).into_iter().filter(|question| questions.contains(&question.id)).collect();
                desk.agent.form_for_questions(desk.id, &url, &asked, &forms)
            }
        };
        let Some(made) = made else {
            if stop.is_some() {
                self.turn(desk, FormState::Changed);
                return Ok(End::ByHand);
            }
            // The run types it by its key.
            if let Some(shown) = self.shown.as_mut() {
                shown.form.after_change = true;
            }
            self.by_key(desk);
            return Ok(End::Stays);
        };
        let url = made.page.as_ref().filter(|_| stop.is_some()).map_or(url, |page| page.url.clone());
        let sends = stop.is_some() && desk.press(&made) == Press::Goes;
        self.count(&url);
        let mut anew = Shown::new(made, stop, url, sends);
        anew.form.after_change = true;
        self.put_up(desk, anew);
        Ok(End::Stays)
    }
}

/// A card's number without what people write between its digits, as HTML has it: some pages have room for the digits alone.
fn closed_up(words: Sealed) -> Sealed {
    let mut number = Zeroizing::new(String::with_capacity(words.open().len()));
    number.extend(words.open().chars().filter(|c| !c.is_whitespace() && *c != '-'));
    if number.is_empty() { words } else { number.into() }
}

impl Shown {
    /// Takes out the questions whose fields were left empty: the run hears that they are not given.
    fn leave_out(&mut self, desk: &Desk<'_, '_>, filled: &[usize]) -> Result<(), String> {
        let mut at = 0;
        let mut left = Vec::new();
        self.made.slots.retain(|slot| {
            let keeps = filled.contains(&at);
            at += 1;
            if !keeps {
                left.extend(slot.question.clone());
            }
            keeps
        });
        left.iter().try_for_each(|question| desk.agent.decline(desk.id, question)).map_err(|error| error.to_string())
    }
}
