use super::*;
use crate::ports::{ErrorKind, Verdicts};
use crate::testing::{Asked, Never, Replying, Sure};

/// A reply of the small call: a question with its answers, the first recommended.
fn question(text: &str, options: &[&str]) -> Value {
    let options: Vec<Value> = options.iter().enumerate().map(|(at, label)| json!({"label": label, "detail": format!("detail {at}"), "recommended": at == 0})).collect();
    json!({"text": text, "why": "Two end soon.", "several": false, "options": options})
}

fn reply(questions: &[Value]) -> String {
    json!({"line": "Asked which permit", "questions": questions}).to_string()
}

fn seen(request: &str) -> Seen {
    Seen { request: request.into(), ..Seen::default() }
}

#[test]
fn a_clear_request_asks_nothing_and_no_second_judge() {
    let (model, asked) = Replying::new(r#"{"line": "", "questions": []}"#);
    assert_eq!(unclear(model.as_ref(), &Never, &seen("Renew the permit of the blue car")).unwrap(), None);
    let asked = asked.lock().unwrap();
    assert_eq!(asked.len(), 1);
    assert!(asked[0].contains("Ask only when all four of these hold"), "{}", asked[0]);
    assert!(asked[0].contains("# The request\n\nRenew the permit of the blue car"));
    for absent in ["{{", "}}", "Where the agent stopped", "# The conversation", "# The person", "# What is remembered", "# Connected tools", "# The page"] {
        assert!(!asked[0].contains(absent), "{absent}: {}", asked[0]);
    }
}

#[test]
fn the_small_call_is_shown_what_may_settle_the_request() {
    let (model, asked) = Replying::new(r#"{"line": "", "questions": []}"#);
    let seen = Seen {
        request: "Renew my permit".into(),
        conversation: "Earlier turns: two permits".into(),
        profile: "Lives by the river".into(),
        memories: "The person's Memory Vault: the blue car is at home".into(),
        tools: vec![Tool { id: "mail:find".into(), title: "Find mail".into(), description: "Finds a mail. Input schema: {}".into(), kind: crate::resource::ResourceKind::App, reaches: Vec::new() }],
        page: Some(("https://permits.example/mine?token=abc".into(), "My permits".into())),
        language: "French".into(),
    };
    unclear(model.as_ref(), &Never, &seen).unwrap();
    let asked = asked.lock().unwrap();
    for part in ["Earlier turns: two permits", "Lives by the river", "the blue car is at home", "- Find mail: Finds a mail.", "Title: My permits\nAddress: https://permits.example/mine\n", "in French"] {
        assert!(asked[0].contains(part), "{part}: {}", asked[0]);
    }
    assert!(!asked[0].contains("token"), "what follows the address may be the person's alone");
    assert!(!asked[0].contains("the language they wrote in"));
}

#[test]
fn a_question_is_asked_only_when_the_decision_model_finds_that_it_matters() {
    let (model, _) = Replying::new(&reply(&[question("Which permit do you mean?", &["At home", "At work"])]));
    for (sure, asked) in [(0.6, true), (0.59, false)] {
        let unclear = unclear(model.as_ref(), Sure::of(&[(ASK_MATTERS, sure)]).as_ref(), &seen("Renew my permit")).unwrap();
        assert_eq!(unclear.is_some(), asked, "{sure}");
    }
    let (decider, questions, states) = Asked::recording(&[(ASK_MATTERS, 0.9)]);
    let unclear = unclear(model.as_ref(), decider.as_ref(), &seen("Renew my permit")).unwrap().unwrap();
    assert_eq!(questions.lock().unwrap().len(), 1);
    let states = states.lock().unwrap();
    let shown = states.iter().map(|(_, text)| text.as_str()).collect::<Vec<_>>().join("\n");
    assert!(shown.contains("Renew my permit") && shown.contains("Which permit do you mean? Two end soon.\n- At home: detail 0\n- At work: detail 1"), "{shown}");
    assert_eq!(unclear.line, "Asked which permit");
    let first = &unclear.questions[0];
    assert_eq!((first.text.as_str(), first.why.as_str(), first.several), ("Which permit do you mean?", "Two end soon.", false));
    assert_eq!(first.recommended().map(|choice| choice.label.as_str()), Some("At home"));
    assert!(!first.needs_decision() && !first.private && first.about.is_empty(), "it asks for no leave and no detail");
}

#[test]
fn with_no_decision_model_the_list_decides_alone_and_asks_one_thing() {
    let two = reply(&[question("Which permit?", &["At home", "At work"]), question("For how long?", &["A month", "A year"])]);
    let (model, _) = Replying::new(&two);
    // It cannot be asked, or does not answer this.
    for reached in [false, true] {
        let unclear = unclear(model.as_ref(), &NoJudge { reached }, &seen("Renew my permit")).unwrap().unwrap();
        assert_eq!(unclear.questions.iter().map(|question| question.text.as_str()).collect::<Vec<_>>(), ["Which permit?"]);
    }
    let both = unclear(model.as_ref(), Sure::of(&[(ASK_MATTERS, 0.9)]).as_ref(), &seen("Renew my permit")).unwrap().unwrap();
    assert_eq!(both.questions.len(), 2);
}

/// A profile without a decision model, or with one that says nothing to the point.
struct NoJudge {
    reached: bool,
}

impl Decider for NoJudge {
    fn name(&self) -> &str {
        "none"
    }
    fn decide(&self, _: Decision) -> Result<Verdicts, Error> {
        if self.reached { Ok(Verdicts::default()) } else { Err(Error::new(ErrorKind::Other, "no decision model")) }
    }
}

#[test]
fn the_questions_are_made_fit_to_show() {
    let long = "x".repeat(400);
    let raw = json!({"line": format!(" Asked \n which {long}"), "questions": [
        {"text": " ", "why": "", "several": false, "options": ["a", "b"]},
        {"text": "Which\none?", "why": " It\nmatters ", "several": true, "options": [
            {"label": " Red ", "detail": " the first ", "recommended": false}, {"label": "RED"}, {"label": long}, {"label": "Blue"}, {"label": "Green"}, {"label": "Black"}]},
        {"text": "which one?", "why": "", "several": false, "options": ["a", "b"]},
        {"text": "And two?", "options": ["a", "b"]}, {"text": "And three?", "options": ["a", "b"]}, {"text": "And four?", "options": ["a", "b"]},
    ]});
    let made = cleaned(serde_json::from_value(raw).unwrap());
    assert_eq!(made.line.chars().count(), MAX_LINE_CHARS);
    assert_eq!(made.questions.iter().map(|question| question.text.as_str()).collect::<Vec<_>>(), ["Which one?", "And two?", "And three?"]);
    let first = &made.questions[0];
    assert!(first.several);
    assert_eq!(first.why, "It matters");
    let labels: Vec<(usize, bool)> = first.options.iter().map(|choice| (choice.label.chars().count(), choice.recommended)).collect();
    assert_eq!(labels, [(3, true), (60, false), (4, false), (5, false)], "none was recommended, so the first is");
}

#[test]
fn a_question_with_nothing_to_choose_from_is_not_asked_before_the_start() {
    let (model, _) = Replying::new(&reply(&[question("Which permit?", &["At home"]), question("For whom?", &[])]));
    assert_eq!(unclear(model.as_ref(), &Never, &seen("Renew my permit")).unwrap(), None);
}

#[test]
fn a_small_call_that_fails_asks_nobody() {
    let (model, _) = Replying::new("I cannot say.");
    assert!(unclear(model.as_ref(), &Never, &seen("Renew my permit")).is_err());
}

#[test]
fn the_answers_for_a_stop_are_written_from_its_words() {
    let two = reply(&[question("Which of the two?", &["The first", "The second"]), question("And then?", &["a", "b"])]);
    let (model, asked) = Replying::new(&two);
    let made = choices(model.as_ref(), &seen("Renew my permit"), "There are two permits.", "Say which one.");
    assert_eq!(made.questions.len(), 1, "a stop asks one thing");
    assert_eq!(made.questions[0].options.len(), 2);
    let asked = asked.lock().unwrap();
    assert!(asked[0].contains("# Where the agent stopped\n\nThere are two permits.\nSay which one."), "{}", asked[0]);
    assert!(!asked[0].contains("all four") && !asked[0].contains("{{"), "{}", asked[0]);
}

#[test]
fn a_stop_whose_answers_cannot_be_written_is_a_question_for_the_persons_own_words() {
    for (reply, action, text, line) in [
        ("no", "Say which one.", "Say which one.", "Say which one."),
        ("no", "", "There are two permits.", "There are two permits."),
        (r#"{"line": "", "questions": []}"#, "Say which one.", "Say which one.", "Say which one."),
        (r#"{"line": "Asked", "questions": [{"text": "Which?", "options": ["One"]}]}"#, "Say which one.", "Which?", "Asked"),
    ] {
        let (model, _) = Replying::new(reply);
        let made = choices(model.as_ref(), &seen("Renew my permit"), "There are two permits.", action);
        assert_eq!((made.questions.len(), made.questions[0].text.as_str(), made.line.as_str()), (1, text, line));
        assert!(made.questions[0].options.is_empty());
    }
}

#[test]
fn a_card_written_down_reads_back_the_same() {
    let (model, _) = Replying::new(&reply(&[question("Which permit?", &["At home", "At work"])]));
    let made = choices(model.as_ref(), &seen("Renew my permit"), "Two.", "Pick.");
    let read: Unclear = serde_json::from_value(serde_json::to_value(&made).unwrap()).unwrap();
    assert_eq!(read, made);
}
