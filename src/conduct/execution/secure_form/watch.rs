//! The page while its form is up: by code alone, which reads no field and asks no model until the form is gone.

use super::*;
use crate::run::private_form::{grew, still_there};
use crate::vault::safe_page;

impl Forms {
    /// Looks after the page of an open form while the run waits. A person who types into the page's own field does it by hand from then on;
    /// a form that is gone is made anew for what the page asks for now.
    pub(super) fn watch(&mut self, desk: &mut Desk<'_, '_>) -> Result<End, String> {
        let Some(shown) = self.shown.as_ref().filter(|shown| shown.form.state.takes_words() && shown.made.page.is_some()) else { return Ok(End::Stays) };
        let (before, hand) = (shown.made.clone(), shown.stop.is_some());
        if self.is_gone(desk)? {
            if hand {
                return self.changed(desk);
            }
            self.by_key(desk);
            return Ok(End::Stays);
        }
        match self.shown.as_ref() {
            Some(shown) if grew(&before, &shown.made) => self.by_hand(desk),
            _ => Ok(End::Stays),
        }
    }

    /// Whether the page has had no such form for more than a moment. As long as it has, its fields are kept as they are now.
    pub(super) fn is_gone(&mut self, desk: &mut Desk<'_, '_>) -> Result<bool, String> {
        let Some(made) = self.shown.as_ref().map(|shown| shown.made.clone()).filter(|made| made.page.is_some()) else { return Ok(false) };
        let found = still_there(&made, &desk.forms()?, false);
        let Some(shown) = self.shown.as_mut() else { return Ok(false) };
        match found {
            Some(found) => {
                let words = |made: &Made| made.page.as_ref().and_then(|page| page.button.as_ref()).map(|button| button.name.clone());
                // Another button was not read: it is not pressed with the form.
                shown.form.sends &= words(&found) == words(&made);
                (shown.made, shown.missing) = (found, 0);
                self.show(desk);
                Ok(false)
            }
            None => {
                shown.missing += 1;
                Ok(shown.missing >= GONE_AFTER)
            }
        }
    }

    /// The run or the person went on from the page: the answer to its questions is typed by its key, where the page asks for it. What the
    /// person typed into the form so far stands as it is, as it still goes to the same site.
    pub(super) fn by_key(&mut self, desk: &Desk<'_, '_>) {
        let Some(shown) = self.shown.as_mut() else { return };
        if !safe_page(&shown.url) {
            self.passed.extend(shown.made.questions());
            return self.close(desk);
        }
        let same = shown.made.page.as_ref().is_none_or(|page| crate::vault::host_of(&page.url) == crate::vault::host_of(&shown.url));
        shown.made.page = None;
        shown.made.keep_asked();
        shown.made.slots.iter_mut().for_each(|slot| slot.on_page = None);
        shown.form.state = FormState::Open;
        if same {
            return self.show(desk);
        }
        // The form stood in a frame of another site, for which the words were.
        let mut anew = Shown::new(shown.made.clone(), None, shown.url.clone(), false);
        anew.form.after_change = true;
        self.put_up(desk, anew);
    }
}
