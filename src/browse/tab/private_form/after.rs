//! What the page shows once a form was sent: the same form again, the next step of it, or something else. A page may take its time, show
//! something for a moment, or go through several addresses before it is there, so that nothing is decided until the page has stood still
//! with no answer still to come. Nobody looks at it meanwhile.

use std::time::{Duration, Instant};

use serde_json::json;

use super::{Listed, Tab, known, seen};
use crate::{
    browse::PageId,
    forms::{After, FieldKind, PageForm},
    words::phrase,
};

/// How often the page is asked.
const TURN: Duration = Duration::from_millis(250);
/// How long it shows the same forms before that is what it shows.
const STANDS: Duration = Duration::from_millis(500);
/// The same for a page that is never still, of which nothing is waited for.
const STANDS_RESTLESS: Duration = Duration::from_secs(5);
/// The same for a form that something lies over: a sheet that a page draws while it works, or what it says of the form.
const STANDS_COVERED: Duration = Duration::from_secs(3);
/// How long nothing of it may have changed: where the platform tells what the page still asks for, and where it does not.
const STILL: Duration = Duration::from_millis(600);
const STILL_UNTOLD: Duration = Duration::from_millis(1500);
/// How long an answer to what was sent is waited for. A request that is open for longer is one that stays open.
const ANSWERED: Duration = Duration::from_secs(10);
/// What a page does with an answer shows this soon after it came.
const TAKEN_IN: Duration = Duration::from_millis(100);
/// How long before the wait began the form may have been sent.
const JUST_NOW: Duration = Duration::from_secs(2);

impl Tab {
    /// Waits, `limit` at most, for what the page shows once the form `sent` was sent. When it is the same one again, what is private in it is
    /// taken out before this comes back. An error is a page that could not be read, of which it is not known whether it took the form.
    pub fn after_form(&mut self, sent: &PageForm, limit: Duration) -> Result<After, String> {
        let began = Instant::now();
        let mut stands: Option<(String, Vec<u64>, Instant)> = None;
        loop {
            self.wait(TURN.min(limit.saturating_sub(began.elapsed())))?;
            let over = began.elapsed() >= limit;
            let (frame, forms) = match self.read_forms() {
                Ok(read) => read,
                Err(why) => {
                    // Between two documents there is none to ask.
                    self.check()?;
                    if over {
                        return Err(why);
                    }
                    stands = None;
                    continue;
                }
            };
            if let Some(reason) = &frame.load_failure {
                return Err(phrase("The browser could not open the page ({}).", &[reason]));
            }
            if frame.start_page {
                return Err("The page is not open any more.".into());
            }
            let ids = |listed: &Listed| [listed.form.id].into_iter().chain(listed.form.fields.iter().map(|field| field.id)).collect::<Vec<_>>();
            let numbers: Vec<u64> = forms.iter().flat_map(ids).collect();
            let since = match &stands {
                Some((document, known, since)) if *document == frame.document && *known == numbers => *since,
                _ => Instant::now(),
            };
            stands = Some((frame.document.clone(), numbers, since));
            let same_document = self.sent.as_ref().is_some_and(|last| last.document == frame.document);
            let under = forms.iter().any(|Listed { form, covered }| *covered && known::again(sent, form, same_document));
            if over || (!under || since.elapsed() >= STANDS_COVERED) && self.came_to_rest(began, since.elapsed()) {
                return Ok(self.what_came(sent, forms, same_document));
            }
        }
    }

    /// Whether the page has done with what was sent, when it has shown the same forms for so long.
    fn came_to_rest(&self, began: Instant, stands: Duration) -> bool {
        let asked = self.page.asked(PageId::Run);
        let since = began.elapsed() + JUST_NOW;
        let awaited = asked.iter().flatten().any(|one| {
            (one.leaves || !one.stays) && one.began <= since && one.ended.map_or(one.began < ANSWERED, |ended| ended < TAKEN_IN)
        });
        if awaited || stands < STANDS {
            return false;
        }
        let still = if asked.is_some() { STILL } else { STILL_UNTOLD };
        let Ok(at) = self.page.script(PageId::Run, "rest", json!({"still": still.as_millis() as u64, "most": 0})) else { return false };
        // A page that waits for its last picture shows what it has.
        let whole = at["loading"] != true || at["quiet"].as_u64() >= Some(STILL_UNTOLD.as_millis() as u64);
        at["still"] == true && whole || stands >= STANDS_RESTLESS
    }

    fn what_came(&self, sent: &PageForm, forms: Vec<Listed>, same_document: bool) -> After {
        let every: Vec<PageForm> = forms.iter().map(|listed| listed.form.clone()).collect();
        let again = |forms: &[PageForm]| forms.iter().find(|form| known::again(sent, form, same_document)).cloned();
        if let Some(form) = again(&every) {
            self.take_out_again(&form);
            // What it holds now is asked once more; a page that went on meanwhile has the form as it was, with nothing in it.
            let now = self.list_forms().ok().and_then(|forms| again(&forms.into_iter().map(|listed| listed.form).collect::<Vec<_>>()));
            return After::Again { form: now.unwrap_or(form) };
        }
        let others = self.sent.iter().flat_map(|last| &last.others);
        let stood = |form: &PageForm| others.clone().any(|other| known::again(other, form, same_document));
        let next = seen(forms).into_iter().find(|form| form.fields.iter().any(|field| field.kind.is_private()) && !stood(form));
        next.map_or(After::Gone, |form| After::Next { form })
    }

    /// Empties what is private in a form that is there again: by its marks, and what was typed into it but for a user name.
    fn take_out_again(&self, form: &PageForm) {
        let typed = self.sent.iter().flat_map(|last| &last.typed).filter(|field| field.kind != FieldKind::Username);
        for field in form.fields.iter().filter(|field| field.holds > 0) {
            if field.kind.is_private() || typed.clone().any(|typed| typed.kind == field.kind && typed.name == field.name) {
                self.empty(field.id);
            }
        }
    }
}
