//! Which form of the page is meant, and which of its fields. HTML's own marks come first: a password box, a field for a code. Where they do
//! not settle it, the decision model reads the run's words beside the names of the page's empty fields; it is never told what one holds.

use super::*;
use crate::forms::FormField;
use crate::ports::{Decision, Part, Question as Asks, Verdicts};
use crate::vault::safe_page;

/// How sure the decision model must be of a form or a field.
const PICK_AT: f64 = 0.7;
const NONE: &str = "none";
/// The most fields the person is shown at once: of a longer form, only those that HTML marks as theirs to type.
const MAX_FIELDS: usize = 8;
/// The most fields, or forms, the decision model picks from.
const MAX_PICKS: usize = 40;
/// The most characters a field's name has in the form.
const MAX_NAME: usize = 40;

impl Agent {
    /// The form of the page the person has to fill in for what the run handed the page over for (`stop`): the one with fields that HTML marks
    /// for it, or the one the run's words are about when there are several, or none is marked. None when that is not sure: the page is then
    /// theirs to fill in by hand.
    pub(crate) fn form_for_hand(&self, id: &str, stop: &StopInfo, forms: &[PageForm]) -> Option<Made> {
        let wanted: &[FieldKind] = match stop.reason {
            StopReason::Credentials => &[FieldKind::Username, FieldKind::Password, FieldKind::NewPassword],
            StopReason::VerificationCode => &[FieldKind::Code],
            _ => return None,
        };
        let open: Vec<&PageForm> = forms.iter().filter(|form| safe(form) && form.fields.iter().any(empty)).collect();
        let marked = |fits: &dyn Fn(FieldKind) -> bool| -> Vec<&PageForm> {
            open.iter().copied().filter(|form| form.fields.iter().any(|field| empty(field) && fits(field.kind))).collect()
        };
        let mut meant = marked(&|kind| wanted.contains(&kind));
        if meant.is_empty() {
            // A card is not what one signs in with.
            meant = marked(&|kind| kind.is_private() && kind != FieldKind::Card);
        }
        let form = match meant.as_slice() {
            [form] => form,
            [] => self.meant_form(id, stop, &open)?,
            several => self.meant_form(id, stop, several)?,
        };
        made_of(form)
    }

    fn meant_form<'a>(&self, id: &str, stop: &StopInfo, forms: &[&'a PageForm]) -> Option<&'a PageForm> {
        let named: Vec<&PageForm> = forms.iter().copied().filter(|form| form.fields.iter().any(|field| empty(field) && !field.name.trim().is_empty())).take(MAX_PICKS).collect();
        if named.is_empty() {
            return None;
        }
        let mut options: BTreeMap<String, String> = named.iter().enumerate().map(|(at, form)| (key(at), described(form))).collect();
        options.insert(NONE.into(), "None of them, or it cannot be told.".into());
        let asks = format!(
            "A helper works on this page for a person and handed it over to them, as only they can go on: {} {} Which of the page's forms do they have to fill in for that?",
            stop.problem.trim(),
            stop.action.trim()
        );
        let picked = self.picks(id, BTreeMap::from([("form".to_owned(), Asks::choice(asks, options))]))?;
        named.into_iter().enumerate().find(|(at, _)| sure(&picked, "form", &key(*at))).map(|(_, form)| form)
    }

    /// The form for the run's private questions `asked`, all of the page at `url`: with one field for each that has its field in the same form
    /// of the page; when the first has none that is sure, one for each such, for the run to type by its key.
    pub(crate) fn form_for_questions(&self, id: &str, url: &str, asked: &[Question], forms: &[PageForm]) -> Option<Made> {
        let found = self.fields_for(id, asked, forms);
        let first = found.first()?.map(|(form, _)| form);
        let page = first.map(|at| forms[at].clone());
        if page.is_none() && !safe_page(url) {
            return None;
        }
        let mut made = Made { page, slots: Vec::new() };
        for (question, field) in asked.iter().zip(&found) {
            if field.map(|(form, _)| form) == first {
                add(&mut made, question, field.map(|(_, field)| field));
            }
        }
        Some(made)
    }

    /// Adds the questions `asked` to a form that is open for others, those that go into the same form of the page. Whether any did.
    pub(crate) fn add_questions(&self, id: &str, made: &mut Made, asked: &[Question], forms: &[PageForm]) -> bool {
        let found = self.fields_for(id, asked, forms);
        let had = made.slots.len();
        for (question, field) in asked.iter().zip(found) {
            let same = match (field, &made.page) {
                (Some((form, _)), Some(page)) => forms[form].id == page.id && forms[form].url == page.url,
                (None, None) => true,
                _ => false,
            };
            if same && made.slots.iter().all(|slot| field.is_none() || slot.on_page != field.map(|(_, field)| field)) {
                add(made, question, field.map(|(_, field)| field));
            }
        }
        made.slots.len() > had
    }

    /// The field of the page each question asks for, by its form's place in `forms` and its own number: none where that is not sure.
    fn fields_for(&self, id: &str, asked: &[Question], forms: &[PageForm]) -> Vec<Option<(usize, u64)>> {
        let fields: Vec<(usize, &FormField)> = forms
            .iter()
            .enumerate()
            .filter(|(_, form)| safe(form))
            .flat_map(|(at, form)| form.fields.iter().filter(|field| empty(field) && !field.name.trim().is_empty()).map(move |field| (at, field)))
            .take(MAX_PICKS)
            .collect();
        let mut found = vec![None; asked.len()];
        if fields.is_empty() {
            return found;
        }
        let several = fields.iter().any(|(form, _)| *form != fields[0].0);
        let mut options: BTreeMap<String, String> = fields
            .iter()
            .enumerate()
            .map(|(at, (form, field))| (key(at), if several { format!("The field {:?} of the form with {}.", field.name, button(&forms[*form])) } else { format!("The field {:?}.", field.name) }))
            .collect();
        options.insert(NONE.into(), "None of them, or it cannot be told.".into());
        let questions = asked.iter().enumerate().map(|(at, question)| {
            let what = if question.about.is_empty() { String::new() } else { format!(" (their {})", question.about) };
            let asks = format!("A helper fills in this page for a person and asked them: {:?}{what}. Into which of the page's empty fields does their answer go?", question.text);
            (question_key(at), Asks::choice(asks, options.clone()))
        });
        let Some(picked) = self.picks(id, questions.collect()) else { return found };
        for at in 0..asked.len() {
            let field = (0..fields.len()).find(|field| sure(&picked, &question_key(at), &key(*field))).map(|field| (fields[field].0, fields[field].1.id));
            // Two questions do not ask for one field.
            if field.is_some() && !found.contains(&field) {
                found[at] = field;
            }
        }
        found
    }

    fn picks(&self, id: &str, questions: BTreeMap<String, Asks>) -> Option<Verdicts> {
        let session = self.session(id)?;
        let mut s = session.lock().unwrap();
        let state = vec![Part::Text(format!("A page with the title {:?}. Of what it has, only the names of its empty fields are told here.", s.page_title.trim()))];
        self.decide_surely(&mut s, Decision { state, questions, rule: "private_form" }, "which field of the page the person has to fill in").ok()
    }
}

/// The form of the page as the person fills it in: every empty field of it; of a long one, those that HTML marks. None when none is empty.
pub(crate) fn made_of(form: &PageForm) -> Option<Made> {
    let mut fields: Vec<&FormField> = form.fields.iter().filter(|field| empty(field)).collect();
    if fields.len() > MAX_FIELDS {
        fields.retain(|field| field.kind != FieldKind::Other);
        fields.truncate(MAX_FIELDS);
    }
    let mut made = Made { page: Some(form.clone()), slots: Vec::new() };
    for field in fields {
        let id = (made.slots.len() + 1).to_string();
        made.slots.push(Slot { field: SecureField { id, required: field.required || field.kind != FieldKind::Other, ..shown_as(field) }, on_page: Some(field.id), question: None });
    }
    (!made.slots.is_empty()).then_some(made)
}

/// A field of the page as the form has it. Only a user name is no secret there: what else HTML has no word for may well be one.
fn shown_as(field: &FormField) -> SecureField {
    let password = matches!(field.kind, FieldKind::Password | FieldKind::NewPassword);
    SecureField {
        id: String::new(),
        kind: field.kind,
        name: plain(&field.name),
        private: field.kind != FieldKind::Username,
        shown: password && !field.masked,
        required: field.required,
        boxes: field.boxes.max(1),
    }
}

/// One more field, for a question of the run: under the page's name for it, or under the question's own.
fn add(made: &mut Made, question: &Question, on_page: Option<u64>) {
    let field = made.page.as_ref().and_then(|page| page.fields.iter().find(|field| Some(field.id) == on_page));
    let own = if question.about.trim().is_empty() { &question.text } else { &question.about };
    let id = (made.slots.len() + 1).to_string();
    let field = match field {
        Some(field) => SecureField { id, private: true, ..shown_as(field) },
        None => SecureField { id, name: plain(own), private: true, boxes: 1, ..SecureField::default() },
    };
    made.slots.push(Slot { field, on_page, question: Some(question.id.clone()) });
}

fn empty(field: &FormField) -> bool {
    field.holds == 0
}

/// A form in words, for a model to tell it from another: the names of its empty fields, and its button.
fn described(form: &PageForm) -> String {
    let names: Vec<String> = form.fields.iter().filter(|field| empty(field) && !field.name.trim().is_empty()).map(|field| format!("{:?}", field.name)).collect();
    format!("The form with the empty fields {} and {}.", names.join(", "), button(form))
}

fn button(form: &PageForm) -> String {
    match &form.button {
        Some(button) if !button.name.trim().is_empty() => format!("the button {:?}", button.name),
        Some(_) => "a button without words".to_owned(),
        None => "no button".to_owned(),
    }
}

fn key(at: usize) -> String {
    format!("f{}", at + 1)
}

fn question_key(at: usize) -> String {
    format!("q{}", at + 1)
}

fn sure(picked: &Verdicts, question: &str, option: &str) -> bool {
    picked.answers.get(question).and_then(|answer| answer.likely(option)).is_some_and(|p| p >= PICK_AT)
}

/// The page's name for a field as one plain line, without the characters that turn the direction of what follows them or take no room.
pub(super) fn plain(name: &str) -> String {
    let unseen = |c: char| c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}');
    let spaced: String = name.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| !unseen(*c)).collect();
    let line = spaced.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= MAX_NAME { line } else { format!("{}…", model::clip_text(&line, MAX_NAME - 1).trim_end()) }
}
