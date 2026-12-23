//! A whole form, of every kind of control: what each ends up holding, and what it costs.

use super::*;

pub(super) const ANSWERS: &[(&str, Given)] = &[
    ("First name", Text("Ada")),
    ("Last name", Text("Marsh")),
    ("Email", Text("ada@marsh.example")),
    ("Phone", Text("208 555 0142")),
    ("Website", Text("https://marsh.example/boats")),
    ("Years on the river", Text("12")),
    ("Expected distance", Text("40 km")),
    ("Start date", Text("03/09/2027")),
    ("First season", Text("June 2015")),
    ("Best time", Text("6:30 am")),
    ("Colour of your boat", Text("#1e6f5c")),
    ("Comfort in cold water", Text("8")),
    ("About you", Text("I grew up by a river.\nI still paddle it.")),
    ("Motto", Text("Go with the flow")),
    ("Country", Pick("United States")),
    ("State", Pick("Oregon")),
    ("Kayak", Set(true)),
    ("I own a boat", Set(true)),
    ("Weekends only", Set(false)),
    ("I have read the rules", Set(true)),
    ("Do you swim well?", Pick("Yes, I swim well")),
    ("Send me news", Set(true)),
    ("Level", Pick("Guide")),
    ("River", Pick("Snake River")),
    ("Gauge", Pick("Gauge 137")),
    ("Story", Text("We went down in spring.")),
];

/// One call of the model's fills a form of every kind of control, most of it below the screen, and the page itself knows of every
/// answer: also of the list that came only once another was answered, of the one it draws, of the one it searches and of the one
/// that holds only the rows that show.
#[test]
fn a_form_with_every_kind_of_control_is_filled_in_one_go() {
    let mut browser = browser(SURVEY);
    let results = fill(&mut browser, ANSWERS);
    all_hold(&results);
    assert!(results["Motto"].skipped, "it held it already: {:?}", results["Motto"]);

    let heard = heard(&mut browser);
    for (name, value) in [
        ("first", json!("Ada")),
        ("last", json!("Marsh")),
        ("email", json!("ada@marsh.example")),
        ("phone", json!("(208) 555-0142")),
        ("site", json!("https://marsh.example/boats")),
        ("years", json!("12")),
        ("distance", json!("40 km")),
        ("start", json!("2027-03-09")),
        ("season", json!("2015-06")),
        ("time", json!("06:30")),
        ("colour", json!("#1e6f5c")),
        ("cold", json!("8")),
        ("about", json!("I grew up by a river.\nI still paddle it.")),
        ("country", json!("US")),
        ("state", json!("Oregon")),
        ("boat", json!("kayak")),
        ("own", json!(true)),
        ("weekend", json!(false)),
        ("rules", json!(true)),
        ("swims", json!("Yes, I swim well")),
        ("news", json!("true")),
        ("level", json!("Guide")),
        ("river", json!("Snake River")),
        ("gauge", json!("Gauge 137")),
        ("story", json!("We went down in spring.")),
    ] {
        assert_eq!(heard[name], value, "{name}: {heard}");
    }
    assert_eq!(heard["motto"], Value::Null, "nothing was typed where nothing had to be");
    let left = heard["left"].as_array().unwrap();
    for name in ["first", "about", "country"] {
        assert!(left.contains(&json!(name)), "the page was told that {name} was left: {heard}");
    }
}

/// What one form costs: the calls to the browser and the time it takes, filled in one go and by single actions as a plan of clicks
/// and typing gives them. `cargo test --test fill_form -- --nocapture measured`.
#[test]
fn what_a_form_costs_is_measured() {
    let plain: Vec<(&str, Given)> = ANSWERS.iter().filter(|(name, _)| !["Level", "River", "Gauge", "Do you swim well?", "Story", "State"].contains(name)).copied().collect();
    let run = |given: &[(&str, Given)], one_go: bool| {
        let page = chromium(SURVEY);
        let asked = page.calls();
        let mut browser = tab(page);
        let seen = look(&mut browser);
        let mut actions = entries(&seen, given);
        if !one_go {
            for action in &mut actions {
                action.entry = None;
            }
        }
        let before = asked.lock().unwrap().len();
        let started = Instant::now();
        let results = browser.act(&actions).unwrap();
        let held = results.iter().filter(|result| result.ok).count();
        (given.len(), held, asked.lock().unwrap().len() - before, started.elapsed().as_millis())
    };
    let (single, together, whole) = (run(&plain, false), run(&plain, true), run(ANSWERS, true));
    println!("controls, held, calls, ms: single actions {single:?}; in one go {together:?}; with the drawn lists {whole:?}");
    assert_eq!((together.0, whole.0), (together.1, whole.1), "every control holds its value");
    assert!(together.2 <= 12 && together.2 * 4 < single.2, "a form in one go takes few calls: {together:?} {single:?}");
}

/// A page that keeps the form's state itself and draws the whole form anew at every change, as many do: each control is found again
/// in its place, also the second of two of one name.
#[test]
fn a_form_drawn_anew_at_every_change_is_filled() {
    let mut browser = browser(
        r#"<div id="root"></div><pre id="heard"></pre><script>
        const state = {first: "", street: "", street2: "", size: "", gift: false, note: ""};
        let draws = 0;
        const row = (name, label) => `<p><label for="${name}${draws}">${label}</label><input id="${name}${draws}" data-of="${name}" value="${state[name]}"></p>`;
        const draw = () => {
            draws++;
            root.innerHTML = row("first", "First name") + row("street", "Street") + row("street2", "Street")
                + `<label>Size <select data-of="size">${["", "Small", "Large"].map(size => `<option ${size === state.size ? "selected" : ""}>${size}</option>`).join("")}</select></label>`
                + `<label><input type="checkbox" data-of="gift" ${state.gift ? "checked" : ""}> A gift</label>` + row("note", "Note");
            heard.textContent = JSON.stringify(state);
        };
        const change = ({target}) => {
            state[target.dataset.of] = target.type === "checkbox" ? target.checked : target.value;
            setTimeout(draw, 5);
        };
        root.addEventListener("input", change);
        root.addEventListener("change", change);
        draw();
        </script>"#,
    );
    let seen = look(&mut browser);
    let streets: Vec<&PageNode> = nodes(&seen).iter().filter(|node| node.role == "textbox" && node.name == "Street").collect();
    let given = [
        entry(0, node(&seen, "First name"), &Text("Ada")),
        entry(1, streets[0], &Text("4 Mill Lane")),
        entry(2, streets[1], &Text("Flat 2")),
        entry(3, node(&seen, "Size"), &Pick("Large")),
        entry(4, node(&seen, "A gift"), &Set(true)),
        entry(5, node(&seen, "Note"), &Text("Ring twice")),
    ];
    let results = browser.act(&given).unwrap();
    assert!(results.iter().all(|result| result.ok && result.proved), "{results:#?}");
    let expected = json!({"first": "Ada", "street": "4 Mill Lane", "street2": "Flat 2", "size": "Large", "gift": true, "note": "Ring twice"});
    assert_eq!(heard(&mut browser), expected);
}

/// A page in a tab that is not in front, with the person's keyboard elsewhere, hears of a form that is filled what one in front
/// hears: a field that is left is checked, a list that closes when it is left closes.
#[test]
fn a_page_behind_hears_the_same() {
    let page = chromium(SURVEY);
    page.behind().unwrap();
    let mut browser = tab(page);
    let given = [("First name", Text("Ada")), ("About you", Text("Hello")), ("Level", Pick("Guide")), ("River", Pick("Salmon River")), ("Country", Pick("Canada")), ("State", Pick("Yukon"))];
    all_hold(&fill(&mut browser, &given));
    let heard = heard(&mut browser);
    for (name, value) in [("first", "Ada"), ("about", "Hello"), ("level", "Guide"), ("river", "Salmon River"), ("country", "CA"), ("state", "Yukon")] {
        assert_eq!(heard[name], json!(value), "{heard}");
    }
    assert_eq!(heard["left"], json!(["first", "about", "country", "state"]), "each field once, in turn");
    let seen = look(&mut browser);
    assert!(!nodes(&seen).iter().any(|node| node.role == "listbox"), "no list was left open");
}
