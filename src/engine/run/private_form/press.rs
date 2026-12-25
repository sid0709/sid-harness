//! Whether filling the form in also presses the page's button. Only what the run could press itself is pressed: the click is read as every
//! click of a run is (`gate/effect.rs`), and is held to what the person allowed. Else the form is only filled in, and the run presses the
//! button by itself later, through its gate.

use super::*;

/// What becomes of the page's button once the form is filled in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Press {
    /// It is pressed.
    Goes,
    /// The person has to allow it first: it does this.
    Asks(Irreversible),
    /// It is left to the run.
    Stays,
}

impl Agent {
    /// What becomes of the button of `made` when each of its fields is filled in, on the page as `seen` has it.
    pub(crate) fn form_press(&self, id: &str, made: &Made, seen: &Observation) -> Press {
        let Some(button) = made.page.as_ref().filter(|page| complete(made, page, seen)).and_then(|page| page.button.as_ref()) else { return Press::Stays };
        let Some(session) = self.session(id) else { return Press::Stays };
        let mut s = session.lock().unwrap();
        match self.read_press(&mut s, seen, &button.name) {
            Some(None) => Press::Goes,
            Some(Some(kind)) => self.allowed(&s, &seen.url, kind),
            None => Press::Stays,
        }
    }

    fn allowed(&self, s: &Session, url: &str, kind: Irreversible) -> Press {
        match s.task.allowance_on(url, &s.home, kind) {
            Allowance::Auto => Press::Goes,
            Allowance::Ask => Press::Asks(kind),
            Allowance::Never => Press::Stays,
        }
    }

    /// Asks the person whether the run may press the button named `name` of the page at `url`, which does what `kind` says: with the card every
    /// such click is asked about with. None when they were asked already.
    pub(crate) fn ask_press(&self, id: &str, url: &str, name: &str, kind: Irreversible) -> Option<Question> {
        let session = self.session(id)?;
        let mut s = session.lock().unwrap();
        let what = if name.trim().is_empty() { format!("the click that would {}", kind.verb()) } else { format!("{:?}", name.trim()) };
        let question = s.ask_leave(url, kind, &what)?;
        self.save_state(&s);
        Some(question)
    }

    /// What the person's answer to `ask_press` comes to, once it was taken in (`answer_decided`): what it says to the model is about a click
    /// that is the form's to make, so it is taken back when it is a yes, and waits for the model's next look when it is a no. None when their
    /// answer was neither: the model reads it.
    pub(crate) fn press_answered(&self, id: &str, url: &str, kind: Irreversible) -> Option<Press> {
        let session = self.session(id)?;
        let mut s = session.lock().unwrap();
        let press = self.allowed(&s, url, kind);
        match press {
            Press::Goes => {
                s.inbox.pop();
            }
            Press::Stays => {
                let said = s.inbox.pop();
                s.notes.extend(said);
            }
            Press::Asks(_) => return None,
        }
        self.save_state(&s);
        Some(press)
    }
}

/// Whether the page lacks nothing it requires once the form's fields are filled in: of the form's own fields, and of what else the browser
/// found required beside them (a list to pick from, a box to tick).
fn complete(made: &Made, page: &PageForm, seen: &Observation) -> bool {
    let ours = |id: u64| made.slots.iter().any(|slot| slot.on_page == Some(id));
    if page.fields.iter().any(|field| field.required && field.holds == 0 && !ours(field.id)) {
        return false;
    }
    let named = |label: &str| page.fields.iter().any(|field| ours(field.id) && field.name.trim().eq_ignore_ascii_case(label.trim()));
    let beside: Vec<&str> = seen.required.iter().filter(|field| named(&field.label)).map(|field| field.form.as_str()).collect();
    !seen.required.iter().any(|field| field.empty_required() && !named(&field.label) && beside.contains(&field.form.as_str()))
}
