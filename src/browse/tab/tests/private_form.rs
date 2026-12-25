//! The person's private details typed into a form of the page, and what the page shows then. The page here has its forms as the page script
//! tells them (`see/page_forms.test.mjs` has how it finds them), and does with what is typed what each test says.

mod after;
mod filling;
mod site;

use super::*;
use crate::{
    browse::{MouseEvent, PageError},
    forms::{After, FieldKind, Filling, FormButton, FormField, FormFill, PageForm},
};
pub(super) use site::Site;
use site::{Field, Form, State};

/// The run's tab on a site, the site to look at and to change, and what the page was asked.
fn tab_at(state: State) -> (Tab, Arc<Mutex<State>>, Arc<Mutex<Vec<String>>>) {
    let (mut page, asked) = Scripted::new(true);
    let state = Arc::new(Mutex::new(state));
    page.site = Some(Site(state.clone()));
    (tab_on(page), state, asked)
}

/// A form with a user name, a password and a button, as many pages have it.
fn sign_in() -> Form {
    Form::new(10)
        .with(Field::new(1, FieldKind::Username, "User name"))
        .with(Field::new(2, FieldKind::Password, "Password").hidden())
        .sent_by(3, "Sign in")
}

/// Types `values` into the fields of the page's first form, in their order, and presses its button.
fn fill(tab: &mut Tab, values: &[&str]) -> Result<Filling, String> {
    let form = tab.forms().unwrap().remove(0);
    fill_shown(tab, form, values)
}

/// The same into the form that was shown before.
fn fill_shown(tab: &mut Tab, form: PageForm, values: &[&str]) -> Result<Filling, String> {
    let values = form.fields.iter().zip(values).map(|(field, value)| {
        let key = format!("form:{}", field.id);
        tab.keep_secret(&key, value);
        (field.id, key)
    });
    let values = values.collect();
    tab.fill_form(&FormFill { form, values, press: true })
}

/// What a field of the page holds.
fn holds(state: &Mutex<State>, id: u64) -> String {
    state.lock().unwrap().words(id)
}

/// What the page got by the keyboard and the mouse.
fn given(asked: &Arc<Mutex<Vec<String>>>) -> Vec<String> {
    // Of the mouse only what it did.
    let brief = |ask: &str| if ask.starts_with("Mouse") { ask.split([',', '{']).nth(1).unwrap().trim().into() } else { ask.into() };
    asked.lock().unwrap().iter().filter_map(|ask| ask.strip_prefix("input ")).map(brief).collect()
}
