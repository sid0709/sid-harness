use super::*;

pub(super) struct Field {
    covered: Mutex<bool>,
    stays_covered: bool,
    focus: Mutex<u32>,
}

impl Field {
    pub(super) fn reply(&self, operation: &str, args: &Value) -> Option<Value> {
        let focus = *self.focus.lock().unwrap();
        Some(match operation {
            "measure" => json!({"url":URL, "viewport":viewport(), "revision":0,
                "focusId":focus, "editable":focus != 0}),
            "target" if *self.covered.lock().unwrap() => {
                json!({"name":"City","role":"textbox","covered":true})
            }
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
            covered: Mutex::new(false),
            stays_covered: false,
            focus: Mutex::new(focus),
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
