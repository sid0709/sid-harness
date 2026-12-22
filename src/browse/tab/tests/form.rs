use super::*;

#[derive(Default)]
pub(super) struct Field {
    covered: Mutex<bool>,
    stays_covered: bool,
    focus: Mutex<u32>,
    disabled: bool,
    /// Whether the run typed into it before, and the text is still there.
    typed_before: bool,
}

/// The node of a button beside the field.
const EDIT: u32 = 7;

impl Field {
    pub(super) fn reply(&self, operation: &str, args: &Value) -> Option<Value> {
        let focus = *self.focus.lock().unwrap();
        Some(match operation {
            "measure" => json!({"url":URL, "viewport":viewport(), "revision":0,
                "focusId":focus, "editable":focus != 0}),
            "target" if self.disabled => json!({"name":"City","role":"textbox","x":30,"y":40,"disabled":true}),
            "target" if *self.covered.lock().unwrap() => {
                json!({"name":"City","role":"textbox","covered":true})
            }
            "target" if args[0] == EDIT => json!({"name":"Edit","role":"button","x":90,"y":40}),
            "target" => json!({"name":"City","role":"textbox","x":30,"y":40}),
            "scroll" => {
                assert_eq!(args[3], 1);
                *self.covered.lock().unwrap() = self.stays_covered;
                json!(true)
            }
            "input" if args["type"] == "focusField" => {
                if focus != 99 {
                    *self.focus.lock().unwrap() = args["id"].as_u64().unwrap() as u32;
                }
                json!(true)
            }
            "input" if args["type"] == "retype" => json!(self.typed_before && args["select"] == true),
            "input" if args["type"] == "refocus" => {
                assert_eq!(args["id"], 1);
                *self.focus.lock().unwrap() = 1;
                json!(true)
            }
            _ => return None,
        })
    }
}

fn run(focus: u32, stays_covered: bool) -> (Vec<ActionResult>, Vec<String>) {
    let (mut page, asked) = Scripted::new(true);
    page.field = Some(Field {
        covered: Mutex::new(true),
        stays_covered,
        focus: Mutex::new(focus),
        ..Field::default()
    });
    let mut tab = tab_on(page);
    tab.observe(false).unwrap();
    let mut click = Action::new(
        "c",
        Kind::Click {
            x: 30.,
            y: 40.,
            modifiers: String::new(),
        },
    );
    click.target = Some(crate::action::Target {
        id: 1,
        role: "textbox".into(),
        name: "City".into(),
        ..Default::default()
    });
    let typing = Action::new(
        "t",
        Kind::Type {
            text: "Boston".into(),
            secret: false,
            vault: None,
        },
    );
    let results = tab.act(&[click, typing]).unwrap();
    (results, asked.lock().unwrap().clone())
}

#[test]
fn reveal_and_restore_only_once_before_typing() {
    let (results, log) = run(0, false);
    assert!(results.iter().all(|r| r.ok), "{results:?}");
    for marker in ["field scroll", "refocus", "input Text", "Pressed"] {
        assert_eq!(
            log.iter().filter(|line| line.contains(marker)).count(),
            1,
            "{log:?}"
        );
    }
}

#[test]
fn covered_or_redirected_fields_never_receive_text() {
    for (focus, covered) in [(0, true), (2, false)] {
        let (results, log) = run(focus, covered);
        assert!(!results[1].ok);
        assert_eq!(results[1].skipped, covered);
        assert!(
            !log.iter()
                .any(|line| line.contains("refocus") || line.contains("input Text"))
        );
        assert_eq!(
            log.iter()
                .filter(|line| line.contains("field scroll"))
                .count(),
            1
        );
    }
}

#[test]
fn direct_targets_move_focus_without_clicking_and_reject_redirects() {
    for focus in [1, 99] {
        let (mut page, log) = Scripted::new(true);
        page.field = Some(Field {
            focus: Mutex::new(focus),
            ..Field::default()
        });
        let mut tab = tab_on(page);
        tab.observe(false).unwrap();
        let mut a = Action::new(
            "t",
            Kind::Type {
                text: "Oak".into(),
                secret: false,
                vault: None,
            },
        );
        a.target = Some(crate::action::Target {
            id: 2,
            role: "textbox".into(),
            name: "City".into(),
            ..Default::default()
        });
        let result = tab.act(&[a]).unwrap();
        let events = log.lock().unwrap();
        assert_eq!(result[0].ok, focus == 1, "{events:?}");
        assert_eq!(
            events.iter().filter(|s| s.contains("input Text")).count(),
            usize::from(focus == 1)
        );
        assert!(!events.iter().any(|s| s.contains("Pressed")));
    }
}

/// The field of the made-up page, for an action on it.
fn on_field(id: &str, kind: Kind) -> Action {
    let mut action = Action::new(id, kind);
    action.target = Some(crate::action::Target { id: 1, role: "textbox".into(), name: "City".into(), ..Default::default() });
    action
}

fn typing(text: &str) -> Kind {
    Kind::Type { text: text.into(), secret: false, vault: None }
}

fn click() -> Kind {
    Kind::Click { x: 30., y: 40., modifiers: String::new() }
}

/// What the page is asked before the text goes in, for each way a plan can get there; the text that replaced another says so.
#[test]
fn text_typed_again_replaces_the_run_s_own_unless_the_plan_placed_the_caret() {
    let end = || Action::new("k", Kind::Key { keys: "End".into() });
    let mut edit = on_field("c", click());
    edit.target = Some(crate::action::Target { id: EDIT, role: "button".into(), name: "Edit".into(), ..Default::default() });
    let plans = [
        (vec![on_field("c", click()), Action::new("t", typing("Boston"))], true),
        (vec![on_field("c", click()), Action::new("w", Kind::Wait { ms: 1 }), Action::new("t", typing("Boston"))], true),
        (vec![on_field("t", typing("Boston"))], true),
        (vec![Action::new("t", typing("Boston"))], false),
        (vec![end(), on_field("t", typing(" City"))], false),
        (vec![on_field("c", click()), end(), Action::new("t", typing(" City"))], false),
        (vec![on_field("c", Kind::Click { x: 30., y: 40., modifiers: "shift".into() }), Action::new("t", typing(" City"))], false),
        (vec![edit, Action::new("t", typing(" City"))], false),
        (vec![on_field("s", typing("New ")), on_field("t", typing("York"))], false),
    ];
    for (plan, replaces) in plans {
        for typed_before in [true, false] {
            let (mut page, asked) = Scripted::new(true);
            page.field = Some(Field { focus: Mutex::new(1), typed_before, ..Field::default() });
            let mut tab = tab_on(page);
            tab.observe(false).unwrap();
            let results = tab.act(&plan).unwrap();
            assert!(results.iter().all(|result| result.ok), "{results:?}");
            let asked = asked.lock().unwrap();
            let last = asked.iter().rposition(|line| line.starts_with("field input") && line.contains("retype")).expect("the page is asked each time");
            assert!(asked[last].contains(&format!("\"select\":{replaces}")), "{plan:?}: {}", asked[last]);
            assert!(asked[last..].iter().any(|line| line.starts_with("input Text")), "it is asked before the text goes in: {asked:?}");
            assert_eq!(results.last().unwrap().detail.contains("replaced"), replaces && typed_before, "{plan:?}");
        }
    }
}

/// A disabled field is told as disabled and gets no click and no text; a pointer may rest on it, for what the page says there.
#[test]
fn a_disabled_control_is_told_and_gets_no_input() {
    let act = |actions: &[Action]| {
        let (mut page, asked) = Scripted::new(true);
        page.field = Some(Field { disabled: true, ..Field::default() });
        let mut tab = tab_on(page);
        tab.observe(false).unwrap();
        let results = tab.act(actions).unwrap();
        let sent = asked.lock().unwrap().iter().filter(|line| line.starts_with("input ")).count();
        (results, sent)
    };
    let double = Kind::DoubleClick { x: 30., y: 40., modifiers: String::new() };
    for kind in [click(), double, typing("Boston")] {
        let (results, sent) = act(&[on_field("a", kind)]);
        assert!(!results[0].ok && results[0].error.contains("disabled") && sent == 0, "{results:?}");
    }
    let (results, sent) = act(&[on_field("c", click()), Action::new("t", typing("Boston"))]);
    assert!(results[0].error.contains("disabled") && results[1].skipped && sent == 0, "{results:?}");
    let (results, sent) = act(&[on_field("h", Kind::Hover { x: 30., y: 40., modifiers: String::new() })]);
    assert!(results[0].ok && sent == 1, "{results:?}");
}
