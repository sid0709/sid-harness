//! What code checks before the person is asked for something private, and once more before it is typed. No model has a say in it.

use std::net::IpAddr;

use super::Made;
use crate::forms::{FormField, PageForm};
use crate::vault::{host_of, safe_page};

/// How many forms the person is shown for one site in a run: a page that asks on and on gets no more.
pub(crate) const FORMS_A_SITE: u32 = 3;

/// The site of an address, by which its forms are counted: its host for an address of numbers and one with no dot.
pub(crate) fn site(url: &str) -> String {
    let host = host_of(url);
    let numbers = host.trim_matches(['[', ']']).parse::<IpAddr>().is_ok();
    let named = if numbers { String::new() } else { crate::recipes::site_of(url) };
    if named.is_empty() { host } else { named }
}

/// `url` when it is of another site than `than`, and else nothing: also when it names none.
pub(crate) fn other_site(url: &str, than: &str) -> String {
    if url.is_empty() || site(url) == site(than) { String::new() } else { url.to_owned() }
}

/// Whether what is typed into the form can be read by nobody on its way: its own document, the page around it, and where it sends.
pub(crate) fn safe(form: &PageForm) -> bool {
    safe_page(&form.url) && [&form.page, &form.sends_to].into_iter().all(|url| url.is_empty() || safe_page(url))
}

/// The form on the page as it is now, with its fields found again: the same address and the same fields, whatever the page has done to them
/// meanwhile. With `pressed`, its button must also be the one that was read: what it does was judged by its words. None when it is another
/// form, or gone.
pub(crate) fn still_there(made: &Made, forms: &[PageForm], pressed: bool) -> Option<Made> {
    let old = made.page.as_ref()?;
    let again = |now: &PageForm| {
        let same = |one: &str, other: &str| host_of(one) == host_of(other);
        let button = |form: &PageForm| form.button.as_ref().map(|button| button.name.clone());
        if !same(&now.url, &old.url) || !same(&now.page, &old.page) || !safe(now) || (pressed && button(now) != button(old)) {
            return None;
        }
        let mut found = Made { page: Some(now.clone()), slots: made.slots.clone() };
        for slot in &mut found.slots {
            let was = old.fields.iter().find(|field| Some(field.id) == slot.on_page)?;
            slot.on_page = Some(field_again(was, now)?.id);
        }
        let mut taken: Vec<_> = found.slots.iter().map(|slot| slot.on_page).collect();
        taken.sort_unstable();
        taken.dedup();
        (taken.len() == found.slots.len()).then_some(found)
    };
    forms.iter().filter(|now| now.id == old.id).chain(forms.iter().filter(|now| now.id != old.id)).find_map(again)
}

/// The field `was` in the form as it is now: the same one, under a name that says more or less than it did, or one drawn anew in its place.
fn field_again<'a>(was: &FormField, now: &'a PageForm) -> Option<&'a FormField> {
    let alike = |field: &FormField| field.name.contains(&was.name) || was.name.contains(&field.name);
    let own = now.fields.iter().find(|field| field.id == was.id && field.kind == was.kind && alike(field));
    own.or_else(|| {
        let mut anew = now.fields.iter().filter(|field| field.kind == was.kind && field.name == was.name && field.boxes == was.boxes);
        anew.next().filter(|_| anew.next().is_none())
    })
}

/// Whether a private field of the form holds more than it did, which only a hand on the page can have done.
pub(crate) fn grew(before: &Made, now: &Made) -> bool {
    let holds = |made: &Made, at: usize| {
        let page = made.page.as_ref()?;
        page.fields.iter().find(|field| Some(field.id) == made.slots[at].on_page).map(|field| field.holds)
    };
    (0..now.slots.len()).filter(|at| now.slots[*at].field.private).any(|at| holds(now, at) > holds(before, at))
}
