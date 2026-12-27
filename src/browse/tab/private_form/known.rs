//! Whether a form of the page is the one that the person was shown, or the one that was sent. A page may be loaded or drawn anew meanwhile, so
//! a form is known by its site, by where it sends and by its fields; its numbers tell it only as long as its document lives.

use url::Url;

use crate::forms::{FormField, PageForm};

/// The form as the page has it now, and the numbers of the fields that were shown, in the order they were shown in.
pub(super) struct Found {
    pub form: PageForm,
    fields: Vec<u64>,
}

impl Found {
    /// The field that was shown at this place.
    pub(super) fn field(&self, place: usize) -> &FormField {
        let id = self.fields[place];
        self.form.fields.iter().find(|field| field.id == id).expect("the fields found are the form's own")
    }
}

/// The scheme, host and port of an address.
fn origin(address: &str) -> Option<String> {
    Url::parse(address).ok().map(|url| url.origin().ascii_serialization())
}

/// Whether two forms are in documents of one site, on pages of one site.
fn same_place(one: &PageForm, other: &PageForm) -> bool {
    let place = |form: &PageForm| (origin(&form.url), origin(&form.page));
    origin(&one.url).is_some() && place(one) == place(other)
}

/// The site a form sends to: its own when it names none.
fn goes_to(form: &PageForm) -> Option<String> {
    origin(if form.sends_to.is_empty() { &form.url } else { &form.sends_to })
}

/// Whether a box that showed dots still does.
fn as_hidden(was: &FormField, now: &FormField) -> bool {
    now.masked || !was.masked
}

fn same_field(was: &FormField, now: &FormField) -> bool {
    was.kind == now.kind && was.name == now.name && was.boxes == now.boxes && as_hidden(was, now)
}

/// The fields of `now` that are those of `shown`. None when one is missing, or when it asks for something private that was not shown.
fn fields_of(shown: &PageForm, now: &PageForm) -> Option<Vec<u64>> {
    if !same_place(shown, now) || goes_to(shown) != goes_to(now) {
        return None;
    }
    let mut left: Vec<&FormField> = now.fields.iter().collect();
    let mut found = Vec::new();
    for was in &shown.fields {
        let alike = |field: &&FormField| same_field(was, field);
        let at = left.iter().position(|field| field.id == was.id && alike(field)).or_else(|| left.iter().position(alike))?;
        found.push(left.remove(at).id);
    }
    left.iter().all(|field| !field.kind.is_private()).then_some(found)
}

/// The form that was shown to the person, among those the page has now. None when it is not there as it was, or when it cannot be told which
/// of several it is.
pub(super) fn shown(shown: &PageForm, forms: &[PageForm]) -> Option<Found> {
    let alike: Vec<(&PageForm, Vec<u64>)> = forms.iter().filter_map(|form| Some((form, fields_of(shown, form)?))).collect();
    let own = alike.iter().position(|(form, fields)| form.id == shown.id && fields.iter().eq(shown.fields.iter().map(|field| &field.id)));
    let (form, fields) = match (own, alike.len()) {
        (Some(at), _) => alike.into_iter().nth(at)?,
        (None, 1) => alike.into_iter().next()?,
        _ => return None,
    };
    Some(Found { form: form.clone(), fields })
}

/// The form `found` as it is now that something was typed into it. A page may write something beside a field meanwhile, which is a part of its
/// name then: the same fields are known by their numbers. One that was drawn anew has to be the one that was shown.
pub(super) fn now(was: &PageForm, found: &Found, forms: &[PageForm]) -> Option<Found> {
    let still = |was: &FormField, id: u64, form: &PageForm| {
        form.fields.iter().any(|field| field.id == id && field.boxes == was.boxes && as_hidden(was, field))
    };
    let goes_on = |form: &&PageForm| {
        form.id == found.form.id
            && same_place(was, form)
            && goes_to(was) == goes_to(form)
            && was.fields.iter().zip(&found.fields).all(|(was, id)| still(was, *id, form))
    };
    match forms.iter().find(goes_on) {
        Some(form) => Some(Found { form: form.clone(), fields: found.fields.clone() }),
        None => shown(was, forms),
    }
}

/// Whether the page asks for the same again: with the private fields of the form that was sent, or, when it had none, with all of its fields.
/// `same_document`: the numbers of the two are of one document.
pub(super) fn again(sent: &PageForm, now: &PageForm, same_document: bool) -> bool {
    let private = |form: &PageForm| form.fields.iter().filter(|field| field.kind.is_private()).cloned().collect::<Vec<_>>();
    let alike = |was: &FormField, now: &FormField| {
        was.kind == now.kind && was.boxes == now.boxes && (was.name == now.name || same_document && was.id == now.id)
    };
    let (was, is) = (private(sent), private(now));
    same_place(sent, now)
        && was.len() == is.len()
        && was.iter().zip(&is).all(|(was, now)| alike(was, now))
        && (!was.is_empty() || sent.fields.iter().all(|was| now.fields.iter().any(|now| alike(was, now))))
}

#[cfg(test)]
mod tests;
