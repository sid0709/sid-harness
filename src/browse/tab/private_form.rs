//! The person's private details in a form of the page: the run's secure form (`engine/run/private_form.rs`) says which value goes into which
//! field, and the browser finds the fields again, types with its own keys and presses the form's button, in one step. No model and no
//! picture has a part in it, no script is given a value (`see/page_forms.js` tells how long a field's is), and what was typed is hidden from
//! the looks that come after (`Secrets`). What the page shows then is `after.rs`; whether a form is still the one that was shown, `known.rs`.

mod after;
mod known;

use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Value, json};
use zeroize::Zeroizing;

use super::Tab;
use crate::{
    browse::{Frame, Input, PageId},
    forms::{FieldKind, Filling, FormField, FormFill, PageForm},
};
use known::Found;

/// How long the page is given to put back or to write its own way what was typed, before it is counted once more.
const SETTLE: Duration = Duration::from_millis(60);
/// How long the button is waited for that a page lets be pressed once its fields are filled in, and a form that something lies over meanwhile.
const PRESSABLE: Duration = Duration::from_secs(3);
/// How soon it is asked for again.
const AGAIN: Duration = Duration::from_millis(80);

const NOT_HERE: &str = "This run types no private details into a form.";
const NOT_AT_HAND: &str = "The private detail is not at hand.";

/// A form of the page as its script tells it.
#[derive(Deserialize)]
struct Listed {
    #[serde(flatten)]
    form: PageForm,
    /// Something else lies over all of it that is on the screen.
    #[serde(default)]
    covered: bool,
}

/// What the last form was that the browser filled in, for what comes after it.
pub(super) struct Sent {
    /// The document it was in, and the page's other forms at that time.
    document: String,
    others: Vec<PageForm>,
    /// The fields that something was typed into.
    typed: Vec<FormField>,
}

/// A value that goes into a field.
struct Typed {
    /// The field's place among those of the form that was shown.
    place: usize,
    key: String,
    words: Zeroizing<String>,
}

/// How much a field holds.
#[derive(Deserialize)]
struct Held {
    length: usize,
    /// Without what may stand between the letters of a number or a date.
    core: usize,
    /// As much as it takes.
    full: bool,
}

/// What became of the words that were typed into a field.
#[derive(Clone, Copy, PartialEq)]
enum Step {
    Taken,
    NotTaken,
    /// The field is not there any more: the page went on with what it had.
    Gone,
}

/// The form that is being filled in, as the page has it after what was typed.
enum Now {
    There(Found),
    /// The page takes no more words in it: its fields are closed, or something else lies over them, and it stays so.
    Closed,
    /// It sends somewhere else, asks for something else, or shows what it hid.
    Another,
    Gone,
}

impl Tab {
    /// Whether the run may type a private detail into a form at all: by real keys, and with somebody there who gave it.
    fn fills_forms(&self) -> bool {
        self.page.real_input() && !self.read_only && self.judge.is_none()
    }

    /// The page's forms that a person can fill in, in the page and in its frames. No value is read.
    pub fn forms(&mut self) -> Result<Vec<PageForm>, String> {
        if !self.fills_forms() {
            return Ok(Vec::new());
        }
        Ok(seen(self.read_forms()?.1))
    }

    /// The page's document, and the forms it has now. The page is read afresh for it, so that its frames of other sites are those of now;
    /// what was read goes nowhere.
    fn read_forms(&self) -> Result<(Frame, Vec<Listed>), String> {
        let frame = self.page.frame(PageId::Run)?;
        if frame.start_page || frame.load_failure.is_some() {
            return Ok((frame, Vec::new()));
        }
        self.page.ready(PageId::Run)?;
        self.page.script(PageId::Run, "snapshot", Value::Null)?;
        Ok((frame, self.list_forms()?))
    }

    fn list_forms(&self) -> Result<Vec<Listed>, String> {
        let found = self.page.script(PageId::Run, "forms", Value::Null)?;
        serde_json::from_value(found).map_err(|_| "The page's forms could not be read.".into())
    }

    /// Has the page script do `act` to a field or a button of a form (`form_field` in `page_forms.js`). Null when it is not there.
    fn field(&self, id: u64, act: &str, at: usize) -> Result<Value, String> {
        Ok(self.page.script(PageId::Run, "form_field", json!({"id": id, "act": act, "at": at}))?)
    }

    /// Types the values of `fill` into the page's form and presses its button when it is told to. Everything is checked before the first key,
    /// and before each field after it: the site, where the form sends, the fields, and that a box that showed dots shows them still.
    pub fn fill_form(&mut self, fill: &FormFill) -> Result<Filling, String> {
        if !self.fills_forms() {
            return Err(NOT_HERE.into());
        }
        self.check()?;
        let mut typed = Vec::new();
        for (id, key) in &fill.values {
            let Some(place) = fill.form.fields.iter().position(|field| field.id == *id) else { return Ok(Filling::Changed) };
            let words = self.secrets.get(key).map(Zeroizing::new).ok_or(NOT_AT_HAND)?;
            typed.push(Typed { place, key: key.clone(), words });
        }
        let started = Instant::now();
        let (frame, forms) = self.read_forms()?;
        let forms = seen(forms);
        let Some(mut found) = known::shown(&fill.form, &forms) else { return Ok(Filling::Changed) };
        self.sent = Some(Sent {
            document: frame.document,
            others: forms.into_iter().filter(|form| form.id != found.form.id).collect(),
            typed: typed.iter().map(|one| fill.form.fields[one.place].clone()).collect(),
        });
        let came = self.fill_in(fill, &mut found, &typed);
        self.look.touched(started, true);
        if !matches!(came, Ok(Filling::Pressed | Filling::Filled | Filling::Changed)) {
            self.take_out(&fill.form, &found, &typed);
        }
        came
    }

    fn fill_in(&mut self, fill: &FormFill, found: &mut Found, typed: &[Typed]) -> Result<Filling, String> {
        let not_taken = |one: &Typed| Ok(Filling::NotTaken { field: fill.form.fields[one.place].id });
        for (at, one) in typed.iter().enumerate() {
            self.check()?;
            // The page may have exchanged a field since the form was shown, or drawn them all anew with the one before.
            if at == 0 {
                match known::now(&fill.form, found, &seen(self.list_forms()?)) {
                    Some(now) => *found = now,
                    None => return Ok(Filling::Changed),
                }
            } else {
                match self.form_now(&fill.form, found, typed)? {
                    Now::There(now) => *found = now,
                    _ => return not_taken(one),
                }
            }
            // Whether one that is not there any more was drawn anew or went on by itself, the form tells.
            if self.type_into(found.field(one.place), one)? == Step::NotTaken {
                return not_taken(one);
            }
        }
        self.wait(SETTLE)?;
        let until = Instant::now() + PRESSABLE;
        let mut left = false;
        loop {
            match self.form_now(&fill.form, found, typed)? {
                Now::There(now) => *found = now,
                // A page that goes on by itself once it has the last of it.
                Now::Gone | Now::Closed => return Ok(Filling::Pressed),
                Now::Another => return typed.first().map_or(Ok(Filling::Changed), not_taken),
            }
            // A page may have put its own values back, or cut one off, once it had them all.
            for one in typed {
                match self.took(found.field(one.place), one)? {
                    Step::Taken => {}
                    Step::Gone => return Ok(Filling::Pressed),
                    Step::NotTaken => return not_taken(one),
                }
            }
            let Some(button) = fill.form.button.as_ref().filter(|_| fill.press) else { return Ok(Filling::Filled) };
            let there = found.form.button.as_ref().filter(|now| now.id == button.id || now.name == button.name).map(|now| now.id);
            if let Some(id) = there
                && self.field(id, "able", 0)? == true
                && let Some(point) = self.point_of(id)?
            {
                self.send_click(point, "left", 1, 0)?;
                return Ok(Filling::Pressed);
            }
            if Instant::now() >= until {
                return Ok(Filling::Filled);
            }
            // Some pages look at a field only when it is left.
            if let Some(last) = typed.last().filter(|_| !std::mem::replace(&mut left, true)) {
                self.field(found.field(last.place).id, "leave", 0)?;
            }
            self.wait(AGAIN)?;
        }
    }

    /// The form `found` as the page has it now that something was typed into it. One that is not there as it was is waited for a little: a
    /// page may lay something over it, or draw it anew, while it takes the words in.
    fn form_now(&self, shown: &PageForm, found: &Found, typed: &[Typed]) -> Result<Now, String> {
        let until = Instant::now() + PRESSABLE;
        loop {
            let Some(forms) = self.or_gone(self.list_forms())? else { return Ok(Now::Gone) };
            let every: Vec<PageForm> = forms.iter().map(|listed| listed.form.clone()).collect();
            if let Some(now) = known::now(shown, found, &seen(forms)) {
                return Ok(Now::There(now));
            }
            let mut left = Vec::new();
            for one in typed {
                left.extend(self.or_gone(self.field(found.field(one.place).id, "length", 0))?.filter(|held| !held.is_null()));
            }
            if left.is_empty() && !typed.is_empty() {
                return Ok(Now::Gone);
            }
            if Instant::now() >= until {
                let closed = !left.is_empty() && left.iter().all(|held| held["open"] == false);
                return Ok(if closed || known::now(shown, found, &every).is_some() { Now::Closed } else { Now::Another });
            }
            self.wait(AGAIN)?;
        }
    }

    /// What the page answered, or none when it cannot be asked any more: its document may be on its way out. An error is a run that was stopped.
    fn or_gone<T>(&self, answer: Result<T, String>) -> Result<Option<T>, String> {
        answer.map(Some).or_else(|_| self.check().map(|()| None))
    }

    /// Where a pointer reaches a button, scrolled to when it is out of sight or under something that stays in place.
    fn point_of(&self, id: u64) -> Result<Option<(f64, f64)>, String> {
        for scrolled in [false, true] {
            if scrolled {
                self.page.script(PageId::Run, "scroll", json!([0, 0, true, id]))?;
            }
            let found = self.page.script(PageId::Run, "target", json!([id, true]))?;
            if let (Some(x), Some(y)) = (found["x"].as_f64(), found["y"].as_f64()) {
                return Ok(Some((x, y)));
            }
        }
        Ok(None)
    }

    /// Gives a field the keyboard, with nothing left in it, and types the words of the detail there: in a row of boxes one letter each, since
    /// not every page goes on to the next box by itself.
    fn type_into(&self, field: &FormField, one: &Typed) -> Result<Step, String> {
        let parts: Vec<Option<String>> = if field.boxes > 1 { letters(&one.words).into_iter().map(Some).collect() } else { vec![None] };
        if parts.len() > field.boxes.max(1) as usize {
            return Ok(Step::NotTaken);
        }
        for (at, letter) in parts.into_iter().enumerate() {
            if self.field(field.id, "enter", at)?["entered"] != true {
                return Ok(Step::NotTaken);
            }
            let state = self.page.script(PageId::Run, "measure", Value::Null)?;
            if at == 0 && state["focusId"].as_u64() != Some(field.id) || field.masked && state["secretField"] != true {
                return Ok(Step::NotTaken);
            }
            match letter {
                Some(letter) => self.type_kept(letter, &state)?,
                None => self.type_detail(&one.key, &state)?,
            }
        }
        self.took(field, one)
    }

    /// Whether a field holds what was typed into it, as far as its length tells.
    fn took(&self, field: &FormField, one: &Typed) -> Result<Step, String> {
        let held = self.or_gone(self.field(field.id, "length", 0))?.and_then(|held| serde_json::from_value::<Held>(held).ok());
        let words = if field.boxes > 1 { Zeroizing::new(letters(&one.words).concat()) } else { one.words.clone() };
        Ok(match held {
            None => Step::Gone,
            Some(held) if holds(&held, &words, field.masked) => Step::Taken,
            Some(_) => Step::NotTaken,
        })
    }

    /// Takes what was typed out of the form again, but for a user name.
    fn take_out(&self, shown: &PageForm, found: &Found, typed: &[Typed]) {
        let now = self.list_forms().ok().and_then(|forms| known::now(shown, found, &seen(forms)));
        let found = now.as_ref().unwrap_or(found);
        for one in typed.iter().filter(|one| shown.fields[one.place].kind != FieldKind::Username) {
            self.empty(found.field(one.place).id);
        }
    }

    /// Empties a field: by the page script, and by the keyboard where the page puts back what a script takes out.
    fn empty(&self, id: u64) {
        let left = |found: Result<Value, String>| found.is_ok_and(|held| held["length"].as_u64() > Some(0));
        if left(self.field(id, "empty", 0)) && self.field(id, "enter", 0).is_ok_and(|now| now["entered"] == true && now["length"].as_u64() > Some(0)) {
            let _ = self.input(Input::Key { chord: "Backspace".into() });
        }
    }
}

/// The forms that a person sees.
fn seen(forms: Vec<Listed>) -> Vec<PageForm> {
    forms.into_iter().filter(|form| !form.covered).map(|form| form.form).collect()
}

/// The letters and digits of words that go into a row of boxes, however they were written.
fn letters(words: &str) -> Vec<String> {
    words.chars().filter(|c| c.is_alphanumeric()).map(String::from).collect()
}

/// Whether so much is what was typed. A page may write a number or a date its own way, with something between its parts or without; what is
/// shown as dots it takes as it is.
fn holds(held: &Held, words: &str, masked: bool) -> bool {
    let length = words.encode_utf16().count();
    let core: usize = words.chars().filter(|c| !c.is_whitespace() && !"-./()+,".contains(*c)).map(char::len_utf16).sum();
    held.length == length || !masked && core > 0 && held.core == core && !(held.full && held.length < length)
}
