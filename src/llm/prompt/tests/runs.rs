//! What one run is told and another is not: its tabs, its part of a larger task, its files and its tools.

use super::*;

/// A provider's cache is read up to the first word that differs. What two runs of one person are told differently stands after all they
/// are told alike, and so does what a run comes to know of its task, or is allowed, while it goes on.
#[test]
fn what_is_one_runs_alone_stands_after_everything_two_runs_are_told_alike() {
    for dom in [true, false] {
        let mut one = golden_task(dom);
        one.tools.push(crate::tools::Tool { id: "notes".into(), title: "Notes".into(), description: "Reads the notes.".into(), kind: crate::resource::ResourceKind::App, reaches: Vec::new() });
        one.resources = vec![file("f1", "Letters/River Lane 4.pdf", "")];
        let mut other = Task { goal: "Find the opening hours.".into(), done_when: String::new(), approach: Vec::new(), watch_out: Vec::new(), site_notes: Vec::new(), web_results: Vec::new(), ..one.clone() };
        let told = |task: &Task| system_prompt(task, &Profile::new("Name: B."), &Config::default(), true);
        let before_the_task = |prompt: &str| prompt[..prompt.find("\n# The task\n").unwrap()].to_string();
        assert_eq!(before_the_task(&told(&one)), before_the_task(&told(&other)));
        for alike in ["Report \"done\"", "# Actions", "Name: B.", "River Lane 4.pdf", "Connected tools available", "- notes: Notes"] {
            assert!(before_the_task(&told(&one)).contains(alike), "{alike}");
        }
        // What becomes known of the task, and what the person allows, change nothing before it.
        other = Task { requirements: vec!["the hours of a Sunday".into()], ..one.clone() }.allow(Irreversible::Send, Allowance::Auto);
        assert_eq!(before_the_task(&told(&one)), before_the_task(&told(&other)));
        assert_ne!(told(&one), told(&other));
    }
}

#[test]
fn a_run_that_may_have_tabs_is_told_of_them_for_the_whole_run_and_a_run_in_one_tab_is_told_nothing() {
    for dom in [false, true] {
        let mut task = golden_task(dom);
        let plain = system_prompt(&task, &Profile::new("Name: B."), &Config::default(), true);
        task.tabs = true;
        let with = system_prompt(&task, &Profile::new("Name: B."), &Config::default(), true);
        for text in ["- switch_tab:", "- new_tab:", "- close_tab:", "- park_tab:", "- About tabs:"] {
            assert!(with.contains(text) && !plain.contains(text), "{text}");
        }
        // Once, and short: the rest of the prompt is the same words.
        assert!(with.len() > plain.len() && with.len() - plain.len() < 1500, "the tab rules take {} characters", with.len() - plain.len());
    }
    // The look names the tabs only once there are two.
    let tab = |number: u32, title: &str, state: TabState, from: Option<u32>| TabInfo { number, title: title.into(), url: format!("https://shop.example/{number}"), state, from };
    let mut obs = Observation::default();
    assert_eq!(tabs_text(&obs.tabs), "");
    obs.tabs = vec![tab(1, "Results", TabState::Here, None)];
    assert_eq!(tabs_text(&obs.tabs), "");
    obs.tabs = vec![tab(1, "Results", TabState::Waiting, None), tab(2, "Kettle", TabState::Here, Some(1)), tab(3, "Reviews", TabState::Loading, Some(1))];
    let text = tabs_text(&obs.tabs);
    assert_eq!(
        text,
        "TABS (you are in tab 2):\n- 1 \"Results\" https://shop.example/1 — waiting\n- 2 \"Kettle\" https://shop.example/2 — here, from 1\n- 3 \"Reviews\" https://shop.example/3 — loading, from 1\n"
    );
    assert!(text.lines().skip(1).all(|line| line.chars().count() <= 120), "{text}");
    let look = observation_text(4, 50, &obs, &[], &[], &[], "", 0, None, "");
    assert!(look.contains("TABS (you are in tab 2):") && look.find("TABS").unwrap() > look.find("Page:").unwrap());
}

#[test]
fn the_parts_of_one_task_are_told_the_same_words_up_to_their_own_part() {
    for dom in [false, true] {
        let part = |goal: &str| {
            let mut task = golden_task(dom);
            task.goal = goal.into();
            task.whole = Some(crate::task::Whole { request: "Ask three shops for a price.".into(), shared: "The kettle is 1.7 l.".into(), tell: vec!["price".into(), "open until".into()] });
            (system_prompt(&task, &Profile::new("Name: B."), &Config::default(), true), own_part(&task))
        };
        let ((one, own), (other, others)) = (part("Ask the first shop."), part("Ask the second shop."));
        assert_eq!(one, other);
        assert!(one.contains("Ask three shops for a price.") && one.contains("The kettle is 1.7 l.") && !one.contains("first shop"));
        assert!(own.contains("# Your part\n\nAsk the first shop.") && own.ends_with("\nprice: ...\nopen until: ...\n") && others.contains("second"));
        assert!(own.contains("End the answer with these lines, whatever became of the part"));
        let mut task = golden_task(dom);
        task.whole = Some(crate::task::Whole { request: String::new(), shared: String::new(), tell: Vec::new() });
        assert!(!own_part(&task).contains("program") && !own_part(&task).contains("End the answer with these lines"));
        assert!(one.contains("What every helper is to know") && !system_prompt(&task, &Profile::default(), &Config::default(), true).contains("What every helper is to know"));
        task.tools.push(crate::work::code::tool("Python 3"));
        assert!(own_part(&task).contains("without that folder's name"), "how its programs find its files");
        // A task of its own has none, and says nothing of helpers.
        assert_eq!(own_part(&golden_task(dom)), "");
        // Told of the way to have parts worked on side by side only when the run has it.
        let mut task = golden_task(dom);
        let without = system_prompt(&task, &Profile::new("Name: B."), &Config::default(), true);
        task.tools = vec![crate::tools::Tool { id: crate::work::WORKERS.into(), title: "Side by side".into(), description: String::new(), kind: crate::resource::ResourceKind::Skill, reaches: Vec::new() }];
        let with = system_prompt(&task, &Profile::new("Name: B."), &Config::default(), true);
        assert!(with.contains("the workers tool") && !without.contains("workers"));
    }
}

#[test]
fn a_run_with_a_folder_of_files_is_told_how_to_keep_a_picture_and_a_file_and_no_other() {
    for dom in [true, false] {
        let mut task = golden_task(dom);
        let told = |task: &Task| {
            let prompt = system_prompt(task, &Profile::default(), &Config::default(), true);
            [prompt.contains("- capture: keeps a picture of this page"), prompt.contains("- download: ")]
        };
        assert_eq!(told(&task), [false; 2]);
        task.browser.files = true;
        assert_eq!(told(&task), [true; 2]);
    }
}

#[test]
fn a_run_with_tools_is_told_that_what_they_gave_is_quoted_too() {
    let mut task = golden_task(true);
    let told = |task: &Task| system_prompt(task, &Profile::default(), &Config::default(), true).contains("What a tool or a file gave you is quoted the same way");
    assert!(!told(&task));
    task.tools.push(crate::tools::Tool { id: "files".into(), title: "Files".into(), description: "Reads".into(), kind: crate::resource::ResourceKind::Skill, reaches: Vec::new() });
    assert!(told(&task));
}

/// A run that can have parts worked on side by side is told to open no tabs for them itself: told both, one opened six tabs and worked
/// through them one after the other.
#[test]
fn a_run_with_helpers_is_told_one_way_to_do_the_same_work_for_several_things() {
    let told = |helpers: bool| {
        let mut task = Task::new("ask each garden");
        task.mode = crate::task::Mode::Dom;
        task.tabs = true;
        if helpers {
            task.tools.push(crate::tools::Tool { id: crate::work::WORKERS.into(), title: "Side by side".into(), description: "gives parts out".into(), kind: crate::resource::ResourceKind::Skill, reaches: Vec::new() });
        }
        system_prompt(&task, &Profile::default(), &Config::default(), true)
    };
    let (alone, with) = (told(false), told(true));
    let (tabs, workers) = ("each go in a tab of their own, opened together with new_tab", "in one call of the workers tool");
    assert!(alone.contains(tabs) && !alone.contains(workers));
    assert!(with.contains(workers) && !with.contains(tabs));
}
