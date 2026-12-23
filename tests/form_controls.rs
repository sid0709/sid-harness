//! What a run does with the controls of a form in a real browser: text typed again into a field, and a button the page
//! holds disabled. Run with `cargo test --test form_controls`.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sid_harness::{
    action::{Action, Kind},
    browse::{Pace, Tab},
    mission::Teller,
    observe::{ActionResult, Observation},
    page::PageNode,
    ports::Browser,
};

#[path = "chromium.rs"]
mod chromium;

use chromium::Chromium;

const FORM: &str = "https://form.example/";

/// The run's browser on a page of the test's own.
fn browser(body: &str) -> Tab {
    let script: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/browser/browser.mjs");
    let chromium = Chromium::launch(&script).expect("Chromium did not start: run npm install in tests/browser");
    chromium.fixture("GET", FORM, 200, body, "text/html; charset=utf-8").unwrap();
    let mut tab = Tab::new(Box::new(chromium), Pace::default(), Teller::new(|_| {}));
    tab.open(FORM).expect("the page did not open");
    tab
}

fn look(browser: &mut Tab) -> Observation {
    browser.observe(false).expect("the page was not read")
}

fn node<'a>(look: &'a Observation, role: &str, name: &str) -> &'a PageNode {
    let nodes = &look.page.as_ref().expect("a page map").nodes;
    nodes.iter().find(|node| node.role == role && node.name == name).unwrap_or_else(|| panic!("no {role} {name:?} in {nodes:#?}"))
}

/// What the field holds now.
fn held(browser: &mut Tab, field: &str) -> String {
    node(&look(browser), "textbox", field).value.clone()
}

fn on(node: &PageNode, mut action: Value) -> Action {
    action["target"] = json!({"id": node.id, "role": node.role, "name": node.name, "frame": node.frame});
    serde_json::from_value(action).unwrap()
}

/// A click on a control of the last look.
fn click(node: &PageNode) -> Action {
    on(node, json!({"id": "a1", "kind": "click", "x": node.x + node.w / 2., "y": node.y + node.h / 2.}))
}

/// Text for the field that a click before it gave the keyboard.
fn typed(text: &str) -> Action {
    Action::new("a2", Kind::Type { text: text.into(), secret: false, vault: None })
}

/// Text for a field it names.
fn typed_into(node: &PageNode, text: &str) -> Action {
    on(node, json!({"id": "a2", "kind": "type", "text": text}))
}

/// Clicks a field and types into it, as a plan does.
fn fill(browser: &mut Tab, field: &str, text: &str) -> ActionResult {
    let seen = look(browser);
    let results = browser.act(&[click(node(&seen, "textbox", field)), typed(text)]).unwrap();
    assert!(results.iter().all(|result| result.ok), "{results:?}");
    results[1].clone()
}

/// Text typed again into a field takes the place of what the run typed there before, whichever way the plan names the field.
#[test]
fn text_typed_again_replaces_what_the_run_typed_there_before() {
    let mut browser = browser(
        r#"<label>Code <input></label> <label>Email <input type="email"></label> <label>Password <input type="password"></label>
        <p id="length"></p>
        <script>
            const password = document.querySelector("[type=password]");
            password.addEventListener("input", () => { document.getElementById("length").textContent = `The password has ${password.value.length} characters.`; });
        </script>"#,
    );
    assert_eq!(fill(&mut browser, "Code", "k7f2x").detail, "", "nothing was replaced the first time");
    let again = fill(&mut browser, "Code", "m3p8q");
    assert_eq!(held(&mut browser, "Code"), "m3p8q");
    assert!(again.detail.contains("replaced"), "{again:?}");

    let seen = look(&mut browser);
    let results = browser.act(&[typed_into(node(&seen, "textbox", "Code"), "z9w4r")]).unwrap();
    assert!(results[0].ok, "{results:?}");
    assert_eq!(held(&mut browser, "Code"), "z9w4r");

    fill(&mut browser, "Email", "ada@old.example");
    fill(&mut browser, "Email", "ada@new.example");
    assert_eq!(held(&mut browser, "Email"), "ada@new.example");

    let seen = look(&mut browser);
    let password = node(&seen, "textbox", "Password");
    for secret in ["long and wrong", "right"] {
        let secret = Action::new("a2", Kind::Type { text: secret.into(), secret: true, vault: None });
        let results = browser.act(&[click(password), secret]).unwrap();
        assert!(results.iter().all(|result| result.ok), "{results:?}");
    }
    node(&look(&mut browser), "text", "The password has 5 characters.");
}

/// What the run did not type there stays, and so does text it is adding to: after a key that places the caret, and in a text area.
#[test]
fn text_the_run_did_not_type_or_is_adding_to_stays() {
    let mut browser = browser(r#"<label>Phone <input type="tel" value="+1 "></label> <label>City <input></label> <label>Notes <textarea></textarea></label>"#);
    fill(&mut browser, "Phone", "555 0100");
    assert_eq!(held(&mut browser, "Phone"), "+1 555 0100");

    fill(&mut browser, "City", "New York");
    let seen = look(&mut browser);
    let city = node(&seen, "textbox", "City");
    let results = browser.act(&[Action::new("a1", Kind::Key { keys: "End".into() }), typed_into(city, " City")]).unwrap();
    assert!(results.iter().all(|result| result.ok), "{results:?}");
    assert_eq!(held(&mut browser, "City"), "New York City");

    fill(&mut browser, "Notes", "One.");
    fill(&mut browser, "Notes", " Two.");
    assert_eq!(held(&mut browser, "Notes"), "One. Two.");
}

/// A button the page holds disabled is told as that, whether or not the page lets a pointer reach it, and takes the click once it is
/// enabled. One only marked as disabled gets the click that lands on it: the page may answer it.
#[test]
fn a_disabled_button_is_told_as_disabled_and_not_as_covered() {
    for reached in ["none", "auto"] {
        let mut browser = browser(&format!(
            r#"<style>button:disabled {{ pointer-events: {reached}; }}</style>
            <label>Code <input></label> <button disabled>Open account</button> <p></p>
            <script>
                const code = document.querySelector("input"), send = document.querySelector("button");
                code.addEventListener("blur", () => {{ send.disabled = code.value.length !== 5; }});
                send.addEventListener("click", () => {{ document.querySelector("p").textContent = "The account is open now."; }});
            </script>"#
        ));
        fill(&mut browser, "Code", "k7f2x");
        let seen = look(&mut browser);
        let send = node(&seen, "button", "Open account");
        assert!(send.states.iter().any(|state| state == "disabled"), "{send:?}");
        let results = browser.act(&[click(send)]).unwrap();
        assert!(!results[0].ok && results[0].error.contains("disabled") && !results[0].error.contains("covered"), "pointer-events {reached}: {results:?}");

        // The page checks the code once its field is left.
        browser.act(&[Action::new("a1", Kind::Key { keys: "Tab".into() })]).unwrap();
        let seen = look(&mut browser);
        let results = browser.act(&[click(node(&seen, "button", "Open account"))]).unwrap();
        assert!(results[0].ok, "pointer-events {reached}: {results:?}");
        node(&look(&mut browser), "text", "The account is open now.");
    }

    let mut browser = browser(
        r#"<button aria-disabled="true">Open account</button> <p></p>
        <script>document.querySelector("button").addEventListener("click", () => { document.querySelector("p").textContent = "The code is missing."; });</script>"#,
    );
    let seen = look(&mut browser);
    let results = browser.act(&[click(node(&seen, "button", "Open account"))]).unwrap();
    assert!(results[0].ok, "{results:?}");
    node(&look(&mut browser), "text", "The code is missing.");
}

/// A box, a choice and a file control that a page hides to draw its own are on the map where the page shows them, and a click by
/// their number works them through what stands for them, past a link in the label. A plain box covered by its own label too.
#[test]
fn a_control_the_page_hides_to_draw_its_own_is_on_the_map_and_takes_a_click() {
    let mut browser = browser(
        r##"<style>
            label { display: block; margin: 12px; } .gone { display: none; } .clear { opacity: 0; position: absolute; }
            .tiny { position: absolute; width: 1px; height: 1px; clip: rect(0 0 0 0); overflow: hidden; } .drawn { display: inline-block; width: 20px; height: 20px; border: 1px solid; }
            .over { position: relative; width: 300px; } .over span { position: absolute; inset: 0; }
        </style>
        <label><input type="checkbox" class="gone"><i class="drawn"></i> <a href="#terms">The terms</a> are fine with me</label>
        <label><input type="radio" name="size" class="tiny"><i class="drawn"></i> Small</label>
        <label><input type="radio" name="size" class="clear"><i class="drawn"></i> Large</label>
        <label class="over"><input type="checkbox"><span>Send me news</span></label>
        <label for="cv">Choose a file</label><input id="cv" type="file" class="gone">
        <button aria-pressed="true" type="button">Bold</button>
        <input type="checkbox" class="gone" aria-label="Kept out of sight">"##,
    );
    for (role, name) in [("checkbox", "The terms are fine with me"), ("radio", "Small"), ("radio", "Large"), ("checkbox", "Send me news")] {
        let seen = look(&mut browser);
        let control = node(&seen, role, name);
        assert!(!control.states.iter().any(|state| state == "checked"), "{control:?}");
        let results = browser.act(&[click(control)]).unwrap();
        assert!(results[0].ok, "{name}: {results:?}");
        let seen = look(&mut browser);
        assert!(node(&seen, role, name).states.iter().any(|state| state == "checked"), "{name}: {:?}", node(&seen, role, name));
        assert!(!seen.url.ends_with("#terms"), "the link in the label was clicked");
    }
    let seen = look(&mut browser);
    assert_eq!(node(&seen, "button", "Choose a file").kind, "file");
    assert!(node(&seen, "button", "Bold").states.iter().any(|state| state == "pressed"));
    assert!(!seen.page.unwrap().nodes.iter().any(|node| node.name == "Kept out of sight"));
}

/// A button of a page's own drawing with the one that works laid over it, clear: how a site gives another's sign-in button its own
/// look. `over` is what is laid over it, `after` what else the page has.
fn drawn_button(over: &str, after: &str) -> Tab {
    browser(&format!(
        r#"<style>
            .drawn {{ position: relative; width: 424px; height: 48px; border: 1px solid; }}
            .drawn h3 {{ position: absolute; inset: 12px 0; margin: 0; pointer-events: none; }}
            .over {{ position: absolute; inset: 0; }} .over > * {{ display: block; width: 100%; height: 100%; }} .clear {{ opacity: 0; }}
        </style>
        <a href="{FORM}companies">Companies</a>
        <div class="drawn">{over}<h3><img alt="mark" width="16" height="16"> Sign in with Harbour</h3></div>{after} <p></p>
        <script>
            const say = text => {{ document.querySelector("p").textContent = text; }};
            document.querySelector(".works")?.addEventListener("click", () => say("Harbour asks who you are."));
            addEventListener("message", event => say(event.data));
        </script>"#
    ))
}

const CLEAR: &str = r#"<div class="over clear"><div class="works" role="button" tabindex="0"><span>Continue with Harbour</span></div></div>"#;

#[test]
fn a_clear_control_laid_over_a_drawn_button_takes_the_click_at_it() {
    let clear_frame = r#"<div class="over clear"><iframe srcdoc="<body style='margin:0;height:100vh' onclick='parent.postMessage(`The frame was pressed.`, `*`)'>Continue</body>"></iframe></div>"#;
    let other_site = r#"<div class="over clear"><iframe sandbox="allow-scripts" srcdoc="<body style='margin:0;height:100vh' onclick='parent.postMessage(`The frame was pressed.`, `*`)'>Continue</body>"></iframe></div>"#;
    for (over, came) in [(CLEAR, "Harbour asks who you are."), (clear_frame, "The frame was pressed."), (other_site, "The frame was pressed.")] {
        let mut browser = drawn_button(over, "");
        let seen = look(&mut browser);
        let results = browser.act(&[click(node(&seen, "heading", "Sign in with Harbour"))]).unwrap();
        assert!(results[0].ok, "{over}: {results:?}");
        node(&look(&mut browser), "text", came);
    }
}

#[test]
fn what_hides_a_button_or_lies_over_more_than_it_still_covers_it() {
    let seen_over = CLEAR.replace("over clear", "over");
    let disabled = CLEAR.replace("tabindex=\"0\"", "aria-disabled=\"true\"");
    let no_control = r#"<div class="over clear"></div>"#;
    let sheet = r#"<button class="works clear" style="position:fixed;inset:0"></button><button>Read the timetable</button>"#;
    for (over, after) in [(seen_over.as_str(), ""), (disabled.as_str(), ""), (no_control, ""), ("", sheet)] {
        let mut browser = drawn_button(over, after);
        let seen = look(&mut browser);
        let results = browser.act(&[click(node(&seen, "heading", "Sign in with Harbour"))]).unwrap();
        assert!(!results[0].ok && results[0].error.contains("covered"), "{over}{after}: {results:?}");
    }
}

/// A thing keeps its number while the page holds it, whatever comes before it on the page, so that a run is told by number what has changed.
/// What takes the place of a thing that went is a new one.
#[test]
fn a_thing_keeps_its_number_and_a_run_is_told_only_what_has_changed() {
    let rows: String = (1..=30).map(|n| format!("<li><a href=\"/part/{n}\">Part number {n} of the list, with a name of its own</a> <button>Add part {n}</button></li>")).collect();
    let mut browser = browser(&format!(
        r#"<h1>Parts</h1> <label>Name <input id="name"></label> <button id="go">Show the offer</button> <p id="count">No offer</p> <ul>{rows}</ul>
        <script>
            document.getElementById("go").onclick = () => {{
                document.querySelector("h1").insertAdjacentHTML("afterend", "<section aria-label='Offer'><h2>Two for one</h2><button>Take it</button></section>");
                document.getElementById("count").textContent = "1 offer";
                document.querySelectorAll("li")[4].remove();
                const sixth = document.querySelectorAll("li")[4];
                sixth.replaceWith(sixth.cloneNode(true));
            }};
        </script>"#
    ));
    let before = look(&mut browser);
    let results = browser.act(&[click(node(&before, "textbox", "Name")), typed("Ada"), click(node(&before, "button", "Show the offer"))]).unwrap();
    assert!(results.iter().all(|result| result.ok), "{results:?}");
    let after = look(&mut browser);
    for (role, name) in [("textbox", "Name"), ("button", "Show the offer"), ("button", "Add part 4"), ("link", "Part number 30 of the list, with a name of its own")] {
        assert_eq!(node(&before, role, name).id, node(&after, role, name).id, "{name}");
    }
    let highest = before.page.as_ref().unwrap().nodes.iter().map(|node| node.id).max().unwrap();
    for (role, name) in [("button", "Take it"), ("button", "Add part 6")] {
        assert!(node(&after, role, name).id > highest, "{name}");
    }
    let written = |look: &Observation| look.page.as_ref().unwrap().written(&look.viewport);
    let told = written(&after).since(&written(&before)).expect("most of the page is as it was");
    for (mark, words) in [("~ ", "value=\"Ada\""), ("+ ", "button[") , ("+ ", "\"Two for one\""), ("gone: ", "\"No offer\"")] {
        assert!(told.lines().any(|line| line.starts_with(mark) && line.contains(words)), "{mark}{words}\n{told}");
    }
    assert!(!told.lines().any(|line| line.contains("Part number 2") && !line.starts_with("after ")) && told.len() * 3 < written(&after).text.len(), "{told}");
    // Its number is what an action finds it by.
    let results = browser.act(&[click(node(&after, "button", "Take it"))]).unwrap();
    assert!(results[0].ok, "{results:?}");
    // Loaded again, the page is numbered anew.
    browser.open(FORM).unwrap();
    let anew = look(&mut browser);
    assert_eq!(node(&anew, "heading", "Parts").id, node(&before, "heading", "Parts").id);
}
