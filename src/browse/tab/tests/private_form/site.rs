//! A page with forms: what its script says of them, and what the keyboard and the mouse do there.

use super::*;

/// What a page does by itself when something is done to it.
type Does = Option<Box<dyn FnMut(&mut State) + Send>>;

#[derive(Clone)]
pub(super) struct Field {
    pub told: FormField,
    /// What its boxes hold.
    pub boxes: Vec<String>,
    /// How much it takes.
    pub most: usize,
    /// The page takes no words in it now.
    pub closed: bool,
    /// A script that empties it has the page put back what it held.
    pub puts_back: bool,
}

impl Field {
    pub fn new(id: u64, kind: FieldKind, name: &str) -> Self {
        let told = FormField { id, kind, name: name.into(), boxes: 1, ..FormField::default() };
        Self { told, boxes: vec![String::new()], most: 0, closed: false, puts_back: false }
    }

    /// One that shows dots.
    pub fn hidden(mut self) -> Self {
        self.told.masked = true;
        self
    }

    pub fn in_boxes(mut self, count: u32) -> Self {
        self.told.boxes = count;
        self.boxes = vec![String::new(); count as usize];
        self
    }

    pub fn at_most(mut self, most: usize) -> Self {
        self.most = most;
        self
    }

    pub fn words(&self) -> String {
        self.boxes.concat()
    }
}

#[derive(Clone)]
pub(super) struct Form {
    pub told: PageForm,
    pub fields: Vec<Field>,
    pub covered: bool,
    /// Whether its button can be pressed, and whether something lies over it until it is scrolled to.
    pub able: bool,
    pub button_covered: bool,
}

impl Form {
    pub fn new(id: u64) -> Self {
        Self { told: PageForm { id, url: URL.into(), ..PageForm::default() }, fields: Vec::new(), covered: false, able: true, button_covered: false }
    }

    pub fn with(mut self, field: Field) -> Self {
        self.fields.push(field);
        self
    }

    pub fn sent_by(mut self, id: u64, name: &str) -> Self {
        self.told.button = Some(FormButton { id, name: name.into() });
        self
    }

    /// The same form drawn anew: with other numbers, and nothing in it.
    pub fn anew(&self) -> Self {
        let mut form = self.clone();
        form.told.id += 100;
        for field in &mut form.fields {
            field.told.id += 100;
            field.boxes.iter_mut().for_each(String::clear);
        }
        if let Some(button) = &mut form.told.button {
            button.id += 100;
        }
        form
    }
}

#[derive(Default)]
pub(super) struct State {
    pub url: String,
    pub document: String,
    pub failure: Option<String>,
    pub forms: Vec<Form>,
    pub asked: Vec<Asked>,
    /// Which box has the keyboard.
    pub focus: Option<(u64, usize)>,
    /// What the page does when a box got words, when a button was pressed, when a field was left, and each time it is read.
    pub on_words: Does,
    pub on_press: Does,
    pub on_leave: Does,
    pub on_read: Does,
    /// The page cannot be asked.
    pub deaf: bool,
}

impl State {
    pub fn new(forms: impl IntoIterator<Item = Form>) -> Self {
        Self { url: URL.into(), document: "d1".into(), forms: forms.into_iter().collect(), ..Self::default() }
    }

    /// The page goes to another document, with these forms.
    pub fn goes_to(&mut self, url: &str, forms: impl IntoIterator<Item = Form>) {
        self.url = url.into();
        self.document += "+";
        self.focus = None;
        self.forms = forms.into_iter().collect();
        for form in &mut self.forms {
            form.told.url = url.into();
        }
    }

    pub fn field(&mut self, id: u64) -> Option<&mut Field> {
        self.forms.iter_mut().flat_map(|form| &mut form.fields).find(|field| field.told.id == id)
    }

    pub fn words(&mut self, id: u64) -> String {
        self.field(id).map(|field| field.words()).unwrap_or_default()
    }

    fn does(&mut self, which: fn(&mut State) -> &mut Does) {
        if let Some(mut does) = which(self).take() {
            does(self);
            which(self).get_or_insert(does);
        }
    }

    fn button(&self, id: u64) -> Option<&Form> {
        self.forms.iter().find(|form| form.told.button.as_ref().is_some_and(|button| button.id == id))
    }

    fn form_field(&mut self, args: &Value) -> Value {
        let (id, at) = (args["id"].as_u64().unwrap(), args["at"].as_u64().unwrap() as usize);
        if args["act"] == "able" {
            return self.button(id).map_or(Value::Null, |form| json!(form.able));
        }
        if args["act"] == "leave" {
            self.focus = None;
            self.does(|state| &mut state.on_leave);
        }
        let empties = args["act"] == "empty" || args["act"] == "enter" && at == 0;
        let Some(field) = self.field(id) else { return Value::Null };
        if empties && !field.puts_back {
            field.boxes.iter_mut().for_each(String::clear);
        }
        let (words, most, closed, boxes) = (field.words(), field.most, field.closed, field.boxes.len());
        if args["act"] == "enter" {
            let entered = at < boxes && !closed;
            if entered {
                self.focus = Some((id, at));
            }
            return json!({"entered": entered, "length": words.chars().count()});
        }
        let core = words.chars().filter(|c| c.is_alphanumeric()).count();
        json!({"length": words.chars().count(), "core": core, "open": !closed, "full": most > 0 && words.chars().count() >= most})
    }
}

pub(in super::super) struct Site(pub(super) Arc<Mutex<State>>);

impl Site {
    pub fn frame(&self) -> Frame {
        let mut state = self.0.lock().unwrap();
        state.does(|state| &mut state.on_read);
        Frame { url: state.url.clone(), document: state.document.clone(), load_failure: state.failure.clone(), start_page: false }
    }

    pub fn asked(&self) -> Vec<Asked> {
        self.0.lock().unwrap().asked.clone()
    }

    pub fn reply(&self, operation: &str, args: &Value) -> Option<Result<Value, PageError>> {
        let mut state = self.0.lock().unwrap();
        if state.deaf {
            return Some(Err(PageError::new("The page does not answer.")));
        }
        Some(Ok(match operation {
            "forms" => state.forms.iter().map(|form| {
                let mut told = form.told.clone();
                let open = form.fields.iter().filter(|field| !field.closed);
                told.fields = open.map(|field| FormField { holds: field.words().chars().count(), ..field.told.clone() }).collect();
                let mut told = serde_json::to_value(told).unwrap();
                told["covered"] = json!(form.covered);
                told
            }).filter(|form| form["fields"] != json!([])).collect(),
            "form_field" => state.form_field(args),
            "measure" => {
                let focus = state.focus.map(|(id, _)| id);
                let masked = focus.and_then(|id| state.field(id)).is_some_and(|field| field.told.masked);
                json!({"url": state.url, "viewport": viewport(), "revision": 0, "focusId": focus,
                    "editable": focus.is_some() && !masked, "secretField": masked, "focusBox": {"x": 10, "y": 30 * focus.unwrap_or(0), "w": 300, "h": 24}})
            }
            "scroll" => {
                state.forms.iter_mut().for_each(|form| form.button_covered = false);
                json!(true)
            }
            "target" => match state.button(args[0].as_u64().unwrap()) {
                Some(form) if form.button_covered => json!({"role": "button", "covered": true}),
                Some(_) => json!({"role": "button", "x": 50, "y": 200}),
                None => Value::Null,
            },
            "rest" => json!({"still": true, "loading": false, "quiet": 5000}),
            _ => return None,
        }))
    }

    pub fn input(&self, input: &Input) -> Result<(), PageError> {
        let mut state = self.0.lock().unwrap();
        match input {
            Input::Text(words) => {
                let (id, at) = state.focus.expect("a box has the keyboard");
                let field = state.field(id).unwrap();
                let most = if field.boxes.len() > 1 { 1 } else if field.most > 0 { field.most } else { usize::MAX };
                // What a box holds is selected when it gets the keyboard.
                field.boxes[at] = words.chars().take(most).collect();
                state.does(|state| &mut state.on_words);
            }
            Input::Key { chord } => {
                assert_eq!(chord, "Backspace");
                let (id, _) = state.focus.expect("a box has the keyboard");
                state.field(id).unwrap().boxes.iter_mut().for_each(String::clear);
            }
            Input::Mouse { event: MouseEvent::Released, .. } => state.does(|state| &mut state.on_press),
            _ => {}
        }
        Ok(())
    }
}
