//! The run's options as the harness reads them, on clients that ask no provider.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use zeroize::Zeroizing;

use super::*;
use crate::{
    openrouter::UreqTransport,
    task::{Autonomy, Mode},
    testing::Replying,
};

/// Clients that make models which reply at once, and ask no provider.
struct Fixed {
    openrouter: bool,
    /// The models asked for by a key, each with the effort it is to think with.
    keyed: Arc<Mutex<Vec<(String, String)>>>,
}

impl Clients for Fixed {
    fn client(&self, model: &str) -> Box<dyn Model + Send + Sync> {
        Replying::new(model).0
    }
    fn driver(&self, model: &str) -> Box<dyn Model + Send + Sync> {
        Replying::new(model).0
    }
    fn summarizer(&self, model: &str, _timeout: Duration) -> Box<dyn Model + Send + Sync> {
        Replying::new(model).0
    }
    fn keyed(&self, model: &str, effort: &str) -> OpenRouter {
        self.keyed.lock().unwrap().push((model.into(), effort.into()));
        OpenRouter::new("key", model, "https://openrouter.ai/api/v1", effort, Box::new(UreqTransport::default()))
    }
    fn openrouter(&self) -> bool {
        self.openrouter
    }
    fn decisions(&self, model: &str) -> Decisions {
        Decisions::new(self.openrouter, Zeroizing::new("key".into()), model)
    }
    fn decider(&self, model: &str) -> Box<dyn Decider + Send + Sync> {
        Box::new(self.decisions(model))
    }
    fn router(&self, model: &str) -> Box<dyn Decider + Send + Sync> {
        Box::new(self.decisions(model).routing())
    }
    fn drawer(&self) -> Result<Drawer, String> {
        Err("no model draws here".into())
    }
}

fn options(openrouter: bool, models: Models) -> RunOptions {
    RunOptions {
        clients: Arc::new(Fixed { openrouter, keyed: Arc::default() }),
        models,
        read_only: false,
        decides: false,
        steps: false,
        mode: Mode::default(),
        language: String::new(),
        download_folder: None,
        profile: Profile::new(DEFAULT_FACTS),
        resources: Vec::new(),
        skills: Vec::new(),
        unattended: None,
        keeping: None,
        key_values: None,
    }
}

fn models(depth: Depth) -> Models {
    Models {
        driving: "driving".into(),
        quick: Some("quick".into()),
        deep: Some("deep".into()),
        depth,
        decider: "decider".into(),
        ..Models::default()
    }
}

#[test]
fn words_are_answered_by_the_model_of_the_depth_chosen_and_the_router_is_asked_only_when_it_may_choose() {
    assert_eq!(options(true, models(Depth::Quick)).answering(None), Some("quick"));
    assert_eq!(options(true, models(Depth::Deep)).answering(None), Some("deep"));
    assert_eq!(options(true, models(Depth::Auto)).answering(None), Some("quick"));
    assert!(options(true, models(Depth::Auto)).asks_depth());
    assert!(!options(true, models(Depth::Quick)).asks_depth());
    let neither = Models { quick: None, deep: None, ..models(Depth::Auto) };
    assert!(!options(true, neither).asks_depth());
    // A reader is the planning model when one is chosen, else the driving one.
    let planned = Models { planning: Some("planning".into()), ..models(Depth::Auto) };
    assert_eq!(options(true, planned).reader(), "planning");
    assert_eq!(options(true, models(Depth::Auto)).reader(), "driving");
}

#[test]
fn the_web_search_is_openrouters_and_a_scheduled_run_starts_on_its_first_site() {
    let searching = options(true, models(Depth::Auto)).search().expect("OpenRouter searches");
    assert_eq!(searching.name(), SEARCH_MODEL);
    let chosen = Models { search: Some("another/search".into()), ..models(Depth::Auto) };
    assert_eq!(options(true, chosen).search().expect("OpenRouter searches").name(), "another/search");
    assert!(options(false, models(Depth::Auto)).search().is_none());
    let unattended = Unattended {
        sites: vec!["example.org".into(), "example.net".into()],
        limits: Limits::default(),
        start_page: None,
    };
    let task = options(true, models(Depth::Auto)).task_unattended("Read the news", &unattended);
    assert_eq!(task.start_url.as_deref(), Some("https://example.org/"));
    assert_eq!(task.persistence.max_steps, Limits::default().max_steps);
    assert!(task.site_notes.iter().any(|note| note == "The task may use only these sites: example.org, example.net."));
}

#[test]
fn a_read_only_run_pastes_nothing_and_says_so_and_a_run_handed_the_decisions_decides() {
    let mut reading = options(true, models(Depth::Auto));
    reading.read_only = true;
    reading.decides = true;
    let task = reading.task("Read this page", Vec::new());
    assert!(!task.browser.paste);
    assert!(task.site_notes.iter().any(|note| note == READ_ONLY_NOTE));
    assert_ne!(task.autonomy, Autonomy::Auto, "read only wins over handing the decisions over");
    let mut deciding = options(true, models(Depth::Auto));
    deciding.decides = true;
    let task = deciding.task("Book a table", Vec::new());
    assert!(task.browser.paste);
    assert_eq!(task.autonomy, Autonomy::Auto);
}

#[test]
fn a_run_followed_step_by_step_checks_in_and_handing_the_decisions_over_wins() {
    let mut following = options(true, models(Depth::Auto));
    following.steps = true;
    assert_eq!(following.task("Book a table", Vec::new()).autonomy, Autonomy::Steps);
    following.decides = true;
    assert_eq!(following.task("Book a table", Vec::new()).autonomy, Autonomy::Auto);
    following.read_only = true;
    assert_ne!(following.task("Read this page", Vec::new()).autonomy, Autonomy::Steps);
}

#[test]
fn a_stuck_step_goes_to_the_driving_model_asked_to_think_and_a_failed_one_to_another_companys() {
    let keyed = Arc::new(Mutex::new(Vec::new()));
    let mut run = options(true, models(Depth::Auto));
    run.clients = Arc::new(Fixed { openrouter: true, keyed: keyed.clone() });
    let deepseek = "~deepseek/deepseek-flash-latest";
    let asked = || keyed.lock().unwrap().drain(..).map(|(model, effort)| format!("{model} {effort}")).collect::<Vec<_>>();
    assert_eq!(run.stronger_named(deepseek, None).expect("it thinks").name(), deepseek);
    assert_eq!(asked(), ["~deepseek/deepseek-flash-latest high"]);
    // A model named for it is asked as any other, unless it is the driving model; and none is none.
    assert_eq!(run.stronger_named(deepseek, Some("another/model")).expect("the one named").name(), "replying");
    assert!(asked().is_empty());
    assert_eq!(run.stronger_named(deepseek, Some(deepseek)).expect("it thinks").name(), deepseek);
    assert!(run.stronger_named(deepseek, Some("None")).is_none());
    // The stand-in is of another company than the driving model: a provider that is down takes all its models with it.
    for (driving, stand_in) in [(deepseek, "openai/gpt-6-luna"), ("openai/gpt-6-luna", deepseek), ("anthropic/claude-sonnet-5.5", deepseek)] {
        assert_eq!(run.stand_in(driving).expect("one stands in").name(), stand_in);
    }
    // A key of one company, a plan and a server of the person's own reach no other: the run is as it was there.
    let run = options(false, models(Depth::Auto));
    assert!(run.stronger_named("driving", None).is_none() && run.stand_in("driving").is_none());
}

#[test]
fn a_task_has_a_cost_limit_unless_it_is_told_to_have_none() {
    assert_eq!(cost_limit_named(None), Some(COST_LIMIT));
    assert_eq!(cost_limit_named(Some(" 2.5 ")), Some(2.5));
    assert_eq!(cost_limit_named(Some("None")), None);
    for nonsense in ["", "much", "0", "-1", "NaN", "inf"] {
        assert_eq!(cost_limit_named(Some(nonsense)), Some(COST_LIMIT), "{nonsense}");
    }
}
