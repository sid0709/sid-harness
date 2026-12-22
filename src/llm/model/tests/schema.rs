//! The reply schema and reading a reply: the schema's order, what every provider takes, the replies kept.

use super::*;

#[test]
fn a_search_and_a_document_are_actions_in_every_mode() {
    let vp = Viewport { width: 800, height: 600, page_width: 800.0, page_height: 600.0, ..Default::default() };
    let page = crate::page::PageMap::default();
    let written = vec![
        raw(r#"{"kind":"search","query":"  four supply   deals 2023 "}"#),
        raw(r#"{"kind":"search","query":"   "}"#),
        raw(r#"{"kind":"read_document","url":"https://a.example/report.pdf"}"#),
        raw(r#"{"kind":"read_document","url":"a.example/report.pdf"}"#),
    ];
    let (valid, dropped) = check_actions(1, written, &vp, 30, &[], Some(&page), &NoResolver);
    assert_eq!(valid.iter().map(|a| a.kind.clone()).collect::<Vec<_>>(), vec![Kind::Search { query: "four supply deals 2023".into() }, Kind::ReadDocument { url: "https://a.example/report.pdf".into() }]);
    assert_eq!(dropped.len(), 2, "{dropped:?}");
    assert!(dropped[0].contains("nothing to search for") && dropped[1].contains("not a web address"), "{dropped:?}");
    for schema in [reply_schema(true, true, false, false, &Vault::default()), reply_schema(false, true, true, false, &Vault::default())] {
        let text = schema.to_string();
        assert!(text.contains("\"search\"") && text.contains("read_document"), "offered in every mode");
    }
}

#[test]
fn the_reply_is_read_past_leading_text_and_the_schema_keeps_its_order() {
    let reply = parse_reply("Sure. {\"status\":\"working\",\"message\":\"\",\"actions\":[{\"kind\":\"wait\",\"ms\":100}]}").unwrap();
    assert_eq!(reply.status, Status::Working);
    assert_eq!(reply.actions[0].kind, "wait");
    assert!(parse_reply("").is_err());
    let reply = parse_reply("{\"status\":\"done\",\"message\":\"\",\"proof\":\"the row shows 9 to 5\",\"answer\":\"Weekdays: 9 to 5\",\"source\":[{\"node\":85,\"text\":\"9:00 to 17:00\"}],\"learned\":[\"The table is at /visit/hours.html\"],\"actions\":[]}").unwrap();
    assert_eq!(reply.proof.as_deref(), Some("the row shows 9 to 5"));
    assert_eq!(reply.answer.as_deref(), Some("Weekdays: 9 to 5"));
    assert_eq!(reply.source.as_deref(), Some(&[RawSource { node: Some(85), text: "9:00 to 17:00".into() }][..]));
    assert_eq!(reply.learned.as_deref(), Some(&["The table is at /visit/hours.html".to_string()][..]));
    let schema = reply_schema(true, true, false, false, &Vault::default()).to_string();
    assert!(schema.find("\"observation\"").unwrap() < schema.find("\"actions\"").unwrap());
    assert!(schema.contains("\"proof\""));
    assert!(schema.contains("\"answer\""));
    assert!(schema.contains("\"source\"") && schema.contains("\"node\""));
    assert!(schema.contains("\"learned\""));
    assert!(schema.contains("\"choose\""));
    assert!(schema.contains("\"survey\""));
    assert!(schema.contains("\"needs_person\""));
    let plain = reply_schema(false, false, false, false, &Vault::default()).to_string();
    assert!(!plain.contains("\"check\"") && !plain.contains("\"fields\""));
    let dom = reply_schema(true, true, true, false, &Vault::default()).to_string();
    assert!(dom.contains("\"target\"") && dom.contains("\"read\"") && dom.contains("\"to\"") && !dom.contains("\"survey\"") && !dom.contains("\"screen\""), "{dom}");
    // A click's shape in DOM mode has no point; in hybrid mode it may have one instead of a target.
    assert!(!dom.contains("\"x\":{\"anyOf\":[{\"type\":\"null\"},{\"type\":\"number\"}]}"), "{dom}");
    let hybrid = reply_schema(true, true, true, true, &Vault::default()).to_string();
    assert!(hybrid.contains("\"target\":{\"anyOf\":[{\"type\":\"null\"},{\"type\":\"integer\"}]}") && hybrid.contains("\"x\":{\"anyOf\":[{\"type\":\"null\"},{\"type\":\"number\"}]}"), "{hybrid}");
}

/// What in a schema some provider's strict mode refuses, by where it is: OpenAI's wants every object closed and every
/// property required, and the objects of an `anyOf` told apart by their first property (its name, or the words it may hold);
/// Anthropic's refuses an `enum` on a list of types, and keywords outside the few used here.
fn unportable(schema: &Value, at: &str, problems: &mut Vec<String>) {
    let Some(node) = schema.as_object() else {
        problems.push(format!("{at}: not a schema"));
        return;
    };
    for key in node.keys() {
        if !["type", "enum", "anyOf", "properties", "required", "additionalProperties", "items"].contains(&key.as_str()) {
            problems.push(format!("{at}: the keyword \"{key}\""));
        }
    }
    if node.get("type").is_some_and(|kind| !kind.is_string()) {
        problems.push(format!("{at}: a list of types (null goes through anyOf)"));
    }
    if let Some(values) = node.get("enum") {
        let strings = values.as_array().is_some_and(|values| values.iter().all(Value::is_string));
        if node.get("type").and_then(Value::as_str) != Some("string") || !strings {
            problems.push(format!("{at}: an enum that is not of strings on the type string"));
        }
    }
    if node.get("type").and_then(Value::as_str) == Some("object") {
        let required: Vec<&str> = node.get("required").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
        let properties = node.get("properties").and_then(Value::as_object);
        if node.get("additionalProperties") != Some(&Value::Bool(false)) {
            problems.push(format!("{at}: an object not closed"));
        }
        if properties.is_none_or(|properties| properties.len() != required.len() || properties.keys().any(|name| !required.contains(&name.as_str()))) {
            problems.push(format!("{at}: a property not required"));
        }
    }
    for (name, inner) in node.get("properties").and_then(Value::as_object).into_iter().flatten() {
        unportable(inner, &format!("{at}.{name}"), problems);
    }
    if let Some(items) = node.get("items") {
        unportable(items, &format!("{at}[]"), problems);
    }
    let mut firsts: Vec<String> = Vec::new();
    for (index, member) in node.get("anyOf").and_then(Value::as_array).into_iter().flatten().enumerate() {
        unportable(member, &format!("{at}|{index}"), problems);
        if let Some((name, first)) = member.get("properties").and_then(Value::as_object).and_then(|properties| properties.iter().next()) {
            let first = first.get("enum").map_or_else(|| name.clone(), |words| format!("{name} {words}"));
            if firsts.contains(&first) {
                problems.push(format!("{at}|{index}: it begins as another does"));
            }
            firsts.push(first);
        }
    }
}

/// The reply schema goes to whatever model drives, through each provider's strict mode. A field written as
/// `["string", "null"]` with an enum is taken by one provider and refused by another at a run's first step.
#[test]
fn every_reply_schema_is_one_every_provider_takes() {
    // A vault with every part that adds to the reply: a detail typed by key, an answer to recall, the mail's code, a
    // saved sign-in.
    let full = Vault {
        fields: vec![
            crate::vault::Field::new("national_id", "National ID number", "", crate::vault::Policy::Ask, true),
            crate::vault::Field::new(crate::vault::MAIL_CODE_KEY, "The code from the e-mail", "", crate::vault::Policy::Fill, true),
        ],
        answers: vec![crate::vault::Answer { id: "why".into(), title: "Why".into(), text: "Because.".into() }],
        logins: vec![crate::vault::Login { key: "login_1".into(), host: "shop.example".into(), user: "jane".into(), policy: crate::vault::Policy::Fill }],
        ..Default::default()
    };
    for flags in 0..128u32 {
        let on = |bit: u32| flags & (1 << bit) != 0;
        let vault = if on(5) { full.clone() } else { Vault::default() };
        let mut problems = Vec::new();
        unportable(&reply_schema_with(on(0), on(1), on(2), on(3), &vault, on(4), on(6)), "reply", &mut problems);
        assert!(problems.is_empty(), "flags {flags:07b}: {problems:#?}");
    }
    // A task with no milestones is asked nothing of them.
    assert!(!reply_schema_for(true, true, true, true, &full, true).to_string().contains("\"milestone\""));
    assert!(reply_schema_with(true, true, true, true, &full, true, true).to_string().contains("\"milestone\""));
    let mut problems = Vec::new();
    unportable(&crate::history::summary::schema(), "summary", &mut problems);
    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
fn what_a_secret_typed_is_never_put_in_a_check_and_typing_the_map_can_answer_for_is_checked() {
    use crate::page::{PageMap, PageNode};
    let vp = Viewport { width: 800, height: 600, page_width: 800.0, page_height: 900.0, ..Default::default() };
    let node = |id: u32, role: &str, name: &str, kind: &str| PageNode { id, role: role.into(), name: name.into(), kind: kind.into(), x: 100.0, y: 10.0 * id as f64, w: 20.0, h: 10.0, ..Default::default() };
    let page = PageMap {
        nodes: vec![
            node(1, "textbox", "Email Address", ""),
            node(2, "textbox", "Password", "password"),
            node(3, "textbox", "Verify", "password"),
            node(4, "button", "Create Account", ""),
            node(5, "clickable", "", ""),
        ],
    };
    let written = vec![
        raw(r#"{"kind":"click","target":1}"#),
        raw(r#"{"kind":"type","text":"a@b.test"}"#),
        raw(r#"{"kind":"click","target":2}"#),
        raw(r#"{"kind":"type","text":"Hunter2!","secret":true,"check":"[2] value=\"Hunter2!\""}"#),
        raw(r#"{"kind":"click","target":3}"#),
        // Not marked secret, but into a password box.
        raw(r#"{"kind":"type","text":"Hunter2!","check":"[3] value=\"Hunter2!\""}"#),
        raw(r#"{"kind":"click","target":5}"#),
        raw(r#"{"kind":"type","text":"01"}"#),
        raw(r#"{"kind":"type","text":"already","check":"the model's own words"}"#),
        raw(r#"{"kind":"click","target":4}"#),
        raw(r#"{"kind":"type","text":"into a button"}"#),
    ];
    let (valid, dropped) = check_actions(1, written, &vp, 30, &[], Some(&page), &NoResolver);
    assert!(dropped.is_empty(), "{dropped:?}");
    let checks: Vec<&str> = valid.iter().map(|a| a.check.as_str()).collect();
    assert_eq!(checks[1], "[textbox \"Email Address\"] value~=\"a@b.test\"");
    assert_eq!((checks[3], checks[5]), ("", ""), "{checks:?}");
    assert_eq!(checks[7], "[clickable \"\"] value~=\"01\"");
    assert_eq!(checks[8], "the model's own words");
    assert_eq!(checks[10], "", "a button holds no typed value");
    assert!(checks.iter().all(|check| !check.contains("Hunter2")), "a secret typed is kept out of the checks");
}

/// A fill is offered where the page is read as a map with numbers, before every other action, and an entry has only the fields it needs.
#[test]
fn a_fill_is_offered_with_a_map_and_its_entries_have_no_nulls() {
    let shapes = |schema: Value| schema["properties"]["actions"]["items"]["anyOf"].as_array().unwrap().clone();
    let picture = shapes(reply_schema(true, true, false, false, &Vault::default()));
    assert!(!picture.iter().any(|shape| shape["properties"]["entries"].is_object()), "a picture has no numbers to fill by");
    let held = Vault { fields: vec![crate::vault::Field::new("national_id", "National ID", "", crate::vault::Policy::Ask, true)], ..Default::default() };
    for (points, vault, kinds) in [
        (false, Vault::default(), vec!["target", "secret", "commit"]),
        (true, held, vec!["target", "secret", "commit", "vault", "label"]),
    ] {
        let fill = shapes(reply_schema(true, true, true, points, &vault))[0].clone();
        assert_eq!(fill["properties"].as_object().unwrap().keys().collect::<Vec<_>>(), ["kind", "entries"], "no check: the browser proves it");
        let entries = fill["properties"]["entries"]["items"]["anyOf"].as_array().unwrap();
        let first = |entry: &Value| entry["properties"].as_object().unwrap().keys().next().unwrap().clone();
        assert_eq!(entries.iter().map(first).collect::<Vec<_>>(), kinds);
        assert_eq!(entries[0]["properties"].as_object().unwrap().keys().collect::<Vec<_>>(), ["target", "value"]);
    }
}

#[test]
fn a_skill_action_is_in_the_schema_only_for_a_run_that_was_given_skills() {
    let vault = Vault::default();
    let without = reply_schema_with(true, true, true, true, &vault, true, true).to_string();
    let with = reply_schema_full(true, true, true, true, &vault, true, true, true).to_string();
    assert!(!without.contains("\"skill\"") && with.contains("\"skill\""), "{with}");
    // The CAPTCHA reading action comes with the skills for a human check, and has a question of its own.
    let kinds = |schema: &Value| -> Vec<String> {
        schema
            .pointer("/properties/actions/items/anyOf")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|shape| shape.pointer("/properties/kind/enum/0").and_then(Value::as_str).map(str::to_string))
            .collect()
    };
    assert!(!kinds(&reply_schema_with(true, true, true, true, &vault, true, true)).contains(&"captcha".to_string()));
    assert!(kinds(&reply_schema_full(true, true, true, true, &vault, true, true, true)).contains(&"captcha".to_string()));
    // A run with no skills is asked for the same reply as before.
    assert_eq!(without, reply_schema_full(true, true, true, true, &vault, true, true, false).to_string());
}

#[test]
fn only_the_first_json_object_of_an_answer_is_kept_of_it() {
    assert_eq!(first_json_object(r#"{"a":1}"#), r#"{"a":1}"#);
    // Text before it, and a repeat of it after a stray tag: the object the run acts on, and no more.
    assert_eq!(first_json_object("Sure. {\"a\":{\"b\":\"}\"}} \n</STRAY>\n\n{\"a\":2}"), r#"{"a":{"b":"}"}}"#);
    // A code fence around it is not kept.
    assert_eq!(first_json_object("```json\n{\"a\":1}\n```"), r#"{"a":1}"#);
    // What holds no object that reads is given back as it is, trimmed.
    assert_eq!(first_json_object("  no object here  "), "no object here");
    assert_eq!(first_json_object("{ broken"), "{ broken");
    assert_eq!(first_json_object(""), "");
}

#[test]
fn what_keeps_a_file_is_offered_only_to_a_run_with_a_folder_of_files() {
    let vault = Vault::default();
    for dom in [true, false] {
        let schema = |files| {
            let browser = crate::task::BrowserActions { files, ..Default::default() };
            reply_schema_with_browser(false, true, dom, !dom, &vault, true, false, false, browser)
        };
        let without = schema(false).to_string();
        assert!(!without.contains("capture") && !without.contains("download"));
        let with = schema(true);
        for (kind, fields) in [("capture", ["name", "whole"]), ("download", ["url", "url"])] {
            let shape = with.pointer("/properties/actions/items/anyOf").and_then(Value::as_array).unwrap().iter()
                .find(|shape| shape.pointer("/properties/kind/enum/0") == Some(&json!(kind))).cloned().unwrap();
            assert_eq!(shape.pointer("/properties/target").is_some(), dom, "a node is named only where there is a map");
            assert!(fields.iter().all(|field| shape["properties"][field].is_object()), "{shape}");
        }
        let mut problems = Vec::new();
        unportable(&with, "", &mut problems);
        assert!(problems.is_empty(), "{problems:#?}");
    }
}
