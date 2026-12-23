//! Values written in another way than the control keeps them: numbers, sums and dates. What stands there afterwards is the value
//! that was given, or the result says what stands there.

use super::*;

/// What the controls of these fields hold after a fill, and what was told of each.
fn held(form: &str, given: &[(&str, &str)]) -> Vec<(String, String)> {
    let mut browser = browser(&format!("<html lang=\"en-US\"><form>{form}</form></html>"));
    let given: Vec<(&str, Given)> = given.iter().map(|(name, value)| (*name, Text(value))).collect();
    let results = fill(&mut browser, &given);
    let seen = look(&mut browser);
    given
        .iter()
        .map(|(name, _)| {
            let result = &results[*name];
            assert_eq!(result.proved, result.ok && result.detail.is_empty(), "{result:?}");
            (node(&seen, name).value.clone(), if result.ok { result.detail.clone() } else { result.error.clone() })
        })
        .collect()
}

fn pairs(all: &[(&str, &str)]) -> Vec<(String, String)> {
    all.iter().map(|(value, told)| ((*value).to_string(), (*told).to_string())).collect()
}

/// A comma between thousands is no part of a number, and one before what is less than one is its point: a sum of 12,5 is never 125.
#[test]
fn a_number_is_the_same_one_however_its_digits_are_set_apart() {
    let names = ["Half", "Sum", "Thousands", "Millions", "Apart", "Plain", "Below", "Odd"];
    let form: String = names.iter().map(|name| format!("<label>{name} <input type=\"number\" step=\"any\"></label>")).collect();
    let given = ["12,5", "1.234,56", "1,234", "1,234,567.5", "1 234", "0.75", "-3,25", "1,23,4"];
    let given: Vec<(&str, &str)> = names.into_iter().zip(given).collect();
    assert_eq!(
        held(&form, &given),
        pairs(&[("12.5", ""), ("1234.56", ""), ("1234", ""), ("1234567.5", ""), ("1234", ""), ("0.75", ""), ("-3.25", ""), ("", "it takes a number")])
    );
}

/// A field that sets the digits of a sum apart shows the same sum; one that makes another sum of them does not, and says what it shows.
#[test]
fn a_sum_is_held_when_the_field_shows_that_sum() {
    let form = r#"<label>Fee <input id="fee"></label><label>Rent <input id="rent"></label><label>Tip <input id="tip"></label><label>Phone <input id="phone"></label><script>
        const digits = el => el.value.replace(/\D/g, "");
        // From the right: the last two digits typed are the cents.
        fee.addEventListener("input", () => { fee.value = (Number(digits(fee)) / 100).toFixed(2); });
        rent.addEventListener("input", () => { const [whole, part] = rent.value.replace(/[^\d.]/g, "").split("."); rent.value = Number(whole).toLocaleString("en-US") + (part === undefined ? "" : `.${part}`); });
        tip.addEventListener("input", () => { tip.value = digits(tip); });
        phone.addEventListener("input", () => { phone.value = digits(phone).replace(/^(\d\d\d)(\d\d\d)/, "($1) $2-"); });
        </script>"#;
    assert_eq!(
        held(form, &[("Fee", "1500"), ("Rent", "1234567.50"), ("Tip", "1234.56"), ("Phone", "208 555 0142")]),
        pairs(&[("15.00", "it shows \"15.00\""), ("1,234,567.50", ""), ("123456", "it shows \"123456\""), ("(208) 555-0142", "")])
    );
}

/// The day of a date is the one that is written, whatever time zone stands behind it, and a day that nobody gave is told.
#[test]
fn a_date_is_the_day_that_is_written() {
    let names = ["Zoned", "Local", "Said", "Month", "Start", "Since", "Hour", "Evening"];
    let form: String = names.iter().zip(["date", "date", "date", "month", "date", "date", "time", "time"]).map(|(name, kind)| format!("<label>{name} <input type=\"{kind}\"></label>")).collect();
    let given = ["2027-03-09T00:00:00Z", "2027-03-09 23:30", "March 9, 2027", "2027-03-09T00:00:00Z", "March 2027", "03/2027", "9:05", "9:05 pm"];
    let given: Vec<(&str, &str)> = names.into_iter().zip(given).collect();
    let first = "it shows \"2027-03-01\"";
    assert_eq!(
        held(&form, &given),
        pairs(&[("2027-03-09", ""), ("2027-03-09", ""), ("2027-03-09", ""), ("2027-03", ""), ("2027-03-01", first), ("2027-03-01", first), ("09:05", ""), ("21:05", "")])
    );
}

/// Words that several options hold choose none of them, though they stand at the beginning of one alone.
#[test]
fn words_that_several_options_hold_choose_none() {
    let mut browser = browser(
        r#"<form><label>Country <select><option></option><option>US Minor Outlying Islands</option><option>United States (US)</option></select></label>
        <label>Level <select><option></option><option>Manager</option><option>Senior manager of things</option></select></label>
        <label>Window seat <select id="seat"><option></option><option>Yes</option><option>No</option></select></label><label>Pets <select><option></option><option>Yes</option><option>No</option></select></label>
        <label>Land <select><option></option><option>United States</option><option>United Kingdom</option></select></label></form>"#,
    );
    let results = fill(&mut browser, &[("Country", Pick("US")), ("Level", Pick("Senior manager")), ("Window seat", Pick("No preference")), ("Pets", Pick("No, never")), ("Land", Pick("United States of America"))]);
    assert_eq!(results["Country"].error, "no option of it is \"US\"; it has \"US Minor Outlying Islands\", \"United States (US)\"");
    assert_eq!(results["Window seat"].error, "no option of it is \"No preference\"; it has \"No\", \"Yes\"", "words that only begin like an option may be another answer");
    for (name, picked) in [("Level", "Senior manager of things"), ("Pets", "No"), ("Land", "United States")] {
        assert_eq!(results[name].detail, format!("it took {picked:?}, the one option like it"));
    }
}

/// One of several boxes, given another's words, is that other one: the box that was named is not pressed for it.
#[test]
fn a_box_given_another_one_s_words_is_that_other_one() {
    let boxes = |name: &str, drawn: bool, words: [&str; 3]| -> String {
        words
            .iter()
            .map(|word| match drawn {
                false => format!("<label><input type=\"radio\" name=\"{name}\" value=\"{word}\"> {word}</label>"),
                true => format!("<div role=\"radio\" aria-checked=\"false\" tabindex=\"0\">{word}</div>"),
            })
            .collect()
    };
    let mut browser = browser(&format!(
        r#"<form><fieldset><legend>Ferry</legend>{}</fieldset><div role="radiogroup" aria-label="Cabin">{}</div></form><pre id="heard">{{}}</pre><script>
        const known = {{}}, tell = (name, value) => {{ known[name] = value; heard.textContent = JSON.stringify(known); }}, order = [];
        document.addEventListener("change", ({{target}}) => {{ order.push(target.value); tell("ferry", order); }});
        for (const one of document.querySelectorAll("[role=radio]")) one.addEventListener("click", () => {{
            for (const other of document.querySelectorAll("[role=radio]")) other.setAttribute("aria-checked", other === one);
            tell("cabin", one.textContent);
        }});</script>"#,
        boxes("ferry", false, ["Morning", "Noon", "Evening"]),
        boxes("cabin", true, ["Inside", "Window", "Balcony"])
    ));
    let results = fill(&mut browser, &[("Morning", Pick("Evening")), ("Inside", Pick("Balcony"))]);
    assert!(results.values().all(|result| result.ok), "{results:#?}");
    assert_eq!(heard(&mut browser), json!({"ferry": ["Evening"], "cabin": "Balcony"}));
    let results = fill(&mut browser, &[("Morning", Pick("Midnight"))]);
    assert_eq!(results["Morning"].error, "no option of it is \"Midnight\"; it has \"Morning\", \"Noon\", \"Evening\"");
    assert_eq!(heard(&mut browser)["ferry"], json!(["Evening"]));
}
