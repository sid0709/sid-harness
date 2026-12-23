//! What is told of a control that does not take its value as it was given, and what a list makes of the words.

use super::*;

/// What a control does not take is told with the reason, in words the next step can act on, and the others are filled all the same.
#[test]
fn what_a_control_does_not_take_is_told_and_holds_nothing_up() {
    let mut browser = browser(
        r#"<html lang="en-GB"><form>
        <label>Name <input id="name"></label>
        <label>Country <select><option value="">Choose</option><option>United States of America</option><option>United Kingdom</option><option>France</option></select></label>
        <label>Size <select><option>Small</option><option>Large</option></select></label>
        <label>Region <select disabled><option>None</option></select></label>
        <label>Member since <input type="date"></label>
        <label>Born <input type="date"></label>
        <label>Age <input type="number"></label>
        <label>Code <input maxlength="4"></label>
        <label>Reference <input readonly value="R-1"></label>
        <label>Post code <input id="post" aria-describedby="post-why"></label><span id="post-why"></span>
        <label><input type="checkbox" id="stubborn"> Remember me</label>
        <label>Phone <input id="phone"></label>
        <label><input type="radio" name="r" checked> By post</label><label><input type="radio" name="r"> By courier</label>
        </form><script>
        stubborn.addEventListener("click", event => event.preventDefault());
        post.addEventListener("blur", () => { post.setAttribute("aria-invalid", "true"); document.getElementById("post-why").textContent = "A post code has five digits."; });
        phone.addEventListener("input", () => { phone.value = phone.value.replace(/^\+1\s*/, ""); });
        </script>"#,
    );
    let results = fill(&mut browser, &[
        ("Name", Text("Ada")),
        ("Country", Pick("United States")),
        ("Size", Pick("Medium")),
        ("Region", Pick("North")),
        ("Member since", Text("soon")),
        ("Born", Text("03/09/1990")),
        ("Age", Text("about forty")),
        ("Code", Text("12345")),
        ("Reference", Text("R-2")),
        ("Post code", Text("123")),
        ("Remember me", Set(true)),
        ("Phone", Text("+1 208 555 0142")),
        ("By post", Set(false)),
    ]);
    let told = |name: &str| {
        let result = &results[name];
        (result.ok, result.proved, if result.ok { result.detail.clone() } else { result.error.clone() })
    };
    assert_eq!(told("Name"), (true, true, String::new()));
    assert_eq!(told("Country"), (true, false, "it took \"United States of America\", the one option like it".into()));
    assert_eq!(told("Size"), (false, false, "no option of it is \"Medium\"; it has \"Small\", \"Large\"".into()));
    assert_eq!(told("Region"), (false, false, "it is disabled".into()));
    assert_eq!(told("Member since"), (false, false, "it takes a date as YYYY-MM-DD".into()));
    assert_eq!(told("Born"), (true, true, String::new()), "the third of September: the page is written in British English");
    assert_eq!(told("Age"), (false, false, "it takes a number".into()));
    assert_eq!(told("Code"), (false, false, "it takes 4 characters at the most, and this has 5".into()));
    assert!(told("Reference").2.contains("cannot be typed into"), "{:?}", told("Reference"));
    assert_eq!(told("Post code"), (true, false, "the page says of it: \"A post code has five digits.\"".into()));
    assert_eq!(told("Remember me"), (false, false, "it stayed off".into()));
    assert_eq!(told("Phone"), (true, false, "it shows \"208 555 0142\"".into()));
    assert_eq!(told("By post"), (false, false, "one of its group stays chosen: choose another in its place".into()));
    let seen = look(&mut browser);
    assert_eq!(node(&seen, "Born").value, "1990-09-03");
    assert_eq!(node(&seen, "Name").value, "Ada");
}

/// A field that offers what the site knows of the words typed there: the whole words of one option choose it, and words that fit
/// several stay as they were typed, with the options told.
#[test]
fn a_field_that_offers_options_takes_one_or_keeps_the_words() {
    let mut browser = browser(SURVEY);
    let results = fill(&mut browser, &[("Home town", Text("Mill Creek, Idaho, United States"))]);
    assert!(results["Home town"].ok, "{results:?}");
    let results = fill(&mut browser, &[("Home town", Pick("Mill Creek, Idaho, United States"))]);
    assert!(results["Home town"].ok && results["Home town"].proved, "{results:?}");
    let results = fill(&mut browser, &[("Home town", Pick("Mill Creek"))]);
    let told = &results["Home town"];
    assert!(told.ok && !told.proved && told.detail.contains("Mill Creek, Oregon, United States"), "{told:?}");
    assert_eq!(heard(&mut browser)["town"], "Mill Creek");
}

/// Lists whose rows open others: `Place` keeps every level in view, `Trip` puts the next in the place of the one before, and `Town` is a
/// native list in groups that hold an option of the same name.
const LEVELS: &str = r#"<form>
    <p id="l1">Place</p><div id="place" role="combobox" tabindex="0" aria-labelledby="l1" aria-expanded="false">Choose</div>
    <p id="l2">Trip</p><div id="trip" role="combobox" tabindex="0" aria-labelledby="l2" aria-expanded="false">Choose</div>
    <label>Town <select id="town"><option></option><optgroup label="Idaho"><option value="i">Twin Falls</option></optgroup>
        <optgroup label="Oregon"><option value="o">Twin Falls</option></optgroup></select></label>
    </form><pre id="heard"></pre><script>
    const tree = {Rivers: ["Snake River", "Salmon River", "Other"], Lakes: ["Payette", "Other"], Other: ["None"]};
    const said = {};
    const tell = (name, value) => { said[name] = value; heard.textContent = JSON.stringify(said); };
    const list = names => `<ul>${names.map(name => `<li>${name}</li>`).join("")}</ul>`;
    const open = (el, pop, pick) => el.addEventListener("click", () => {
        if (el.getAttribute("aria-expanded") === "true") return;
        el.setAttribute("aria-expanded", "true");
        document.body.append(pop());
    });
    const done = (el, pop, value) => { pop.remove(); el.textContent = value; el.setAttribute("aria-expanded", "false"); tell(el.id, value); };
    open(place, () => {
        const pop = document.createElement("div");
        pop.innerHTML = list(Object.keys(tree));
        pop.addEventListener("click", ({target}) => {
            const name = target.textContent;
            if (target.closest("ul") !== pop.firstElementChild) return done(place, pop, `${pop.dataset.of} / ${name}`);
            pop.children[1]?.remove();
            pop.dataset.of = name;
            setTimeout(() => pop.insertAdjacentHTML("beforeend", list(tree[name])), 120);
        });
        return pop;
    });
    open(trip, () => {
        const pop = document.createElement("div");
        const show = names => pop.replaceChildren(...names.map(name => Object.assign(document.createElement("div"), {role: "option", textContent: name})));
        pop.role = "listbox";
        show(Object.keys(tree));
        pop.addEventListener("click", ({target}) => tree[target.textContent] && !pop.dataset.of
            ? (pop.dataset.of = target.textContent, setTimeout(show, 120, tree[target.textContent])) : done(trip, pop, target.textContent));
        return pop;
    });
    town.addEventListener("change", () => tell("town", town.value));
    document.addEventListener("keydown", ({key}) => key === "Escape" && document.querySelectorAll("[role=combobox]").forEach(el => {
        el.setAttribute("aria-expanded", "false");
        document.querySelectorAll("body > div").forEach(pop => pop.remove());
    }));
    </script>"#;

/// An option below another is named by the way to it, and what the last list has instead is told when it is not there.
#[test]
fn a_list_that_goes_down_levels_is_chosen_from_by_the_way_there() {
    let mut browser = browser(LEVELS);
    all_hold(&fill(&mut browser, &[("Place", Pick("Lakes > Other")), ("Trip", Pick("Rivers > Snake River")), ("Town", Pick("Oregon > Twin Falls"))]));
    assert_eq!(heard(&mut browser), json!({"place": "Lakes / Other", "trip": "Snake River", "town": "o"}));
    let results = fill(&mut browser, &[("Place", Pick("Rivers > Nile")), ("Trip", Pick("Payette"))]);
    assert_eq!(results["Place"].error, "no option of it is \"Nile\"; it has \"Snake River\", \"Salmon River\", \"Other\"");
    assert_eq!(results["Trip"].error, "no option of it is \"Payette\"; it has \"Rivers\", \"Lakes\", \"Other\"", "what a row holds is not known before it is opened");
}

/// A choice that is an action of its own is made in every list a fill chooses in: in the one it names, or in the one that has the
/// keyboard.
#[test]
fn a_choice_by_itself_is_made_in_a_list_of_the_page_s_own() {
    let mut browser = browser(LEVELS);
    let seen = look(&mut browser);
    let choose = |named: Option<&str>, option: &str| {
        let mut action = Action::new("a1", Kind::Choose { option: option.into(), hint: String::new() });
        action.target = named.map(|name| node(&seen, name)).map(|node| sid_harness::action::Target { id: node.id, role: node.role.clone(), name: node.name.clone(), ..Default::default() });
        action
    };
    let results = browser.act(&[choose(Some("Trip"), "Lakes > Payette")]).unwrap();
    assert!(results[0].ok, "{results:?}");
    let results = browser.act(&[choose(None, "Rivers > Other")]).unwrap();
    assert!(results[0].ok, "the list chosen in last has the keyboard: {results:?}");
    assert_eq!(heard(&mut browser)["trip"], "Other");
    let results = browser.act(&[choose(Some("Trip"), "Seas")]).unwrap();
    assert!(!results[0].ok && results[0].error.contains("it has \"Rivers\", \"Lakes\", \"Other\""), "{results:?}");
}

/// An answer that the page shows and does not know of is given anew when the page refused the form for want of it, or marks the
/// control as wrong: only a change tells it. Without either it is left alone.
#[test]
fn an_answer_the_page_does_not_know_of_is_given_anew() {
    let mut browser = browser(
        r#"<form><label>State <select id="state"><option></option><option>Idaho</option><option>Oregon</option></select></label>
        <label>Town <input id="town"></label><label>Day <input type="date" id="day"></label><label><input type="checkbox" id="terms"> Terms</label>
        <div id="size" role="combobox" tabindex="0" aria-label="Size" aria-expanded="false">Large</div>
        <label>Post code <input id="post" aria-invalid="true"></label></form><pre id="heard">{}</pre><script>
        const known = {};
        const tell = (name, value) => { known[name] = value; heard.textContent = JSON.stringify(known); };
        state.value = "Oregon"; town.value = "Bend"; day.value = "2027-03-09"; terms.checked = true; post.value = "97701";
        // As a framework hears of a field: only when its value is another than the last one it saw.
        for (const el of [state, town, day, post]) {
            let last = el.value;
            el.addEventListener("input", () => { if (el.value !== last) tell(el.id, last = el.value); });
        }
        terms.addEventListener("change", () => tell("terms", terms.checked));
        size.addEventListener("click", () => {
            const list = document.createElement("div");
            list.innerHTML = '<div role="option" aria-selected="false">Small</div><div role="option" aria-selected="true">Large</div>';
            list.addEventListener("click", ({target}) => { list.remove(); size.textContent = target.textContent; tell("size", target.textContent); });
            document.body.append(list);
        });
        </script>"#,
    );
    let answers = [("State", Pick("Oregon")), ("Town", Text("Bend")), ("Day", Text("2027-03-09")), ("Terms", Set(true)), ("Size", Pick("Large")), ("Post code", Text("97701"))];
    let results = fill(&mut browser, &answers);
    assert_eq!(results.values().filter(|result| result.skipped).count(), 5, "{results:#?}");
    assert_eq!(heard(&mut browser), json!({"post": "97701"}), "only the one the page marks as wrong");
    let seen = look(&mut browser);
    let mut again = entries(&seen, &answers);
    for action in &mut again {
        action.entry.as_mut().unwrap().anew = true;
    }
    let results = browser.act(&again).unwrap();
    assert!(results.iter().all(|result| result.ok && !result.skipped), "{results:#?}");
    assert_eq!(heard(&mut browser), json!({"post": "97701", "state": "Oregon", "town": "Bend", "day": "2027-03-09", "terms": true, "size": "Large"}));
}
