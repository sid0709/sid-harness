use super::*;
use crate::ports::{Answer, Verdicts};

/// Picks one route with the weights given.
struct Picks(&'static str, &'static [(&'static str, f64)]);

impl Decider for Picks {
    fn decide(&self, decision: Decision) -> Result<Verdicts, Error> {
        let question = &decision.questions[ASK_ROUTE];
        assert_eq!(question.options.len(), 6);
        assert!(matches!(&decision.state[0], Part::Text(text) if text.contains("opening hours")));
        let mut answers = BTreeMap::new();
        answers.insert(
            ASK_ROUTE.to_string(),
            Answer { choice: (!self.0.is_empty()).then(|| self.0.to_string()), probabilities: self.1.iter().map(|(k, p)| (k.to_string(), *p)).collect(), ..Default::default() },
        );
        Ok(Verdicts { answers, ..Default::default() })
    }
    fn name(&self) -> &str {
        "picks"
    }
}

const REQUEST: &str = "Find the opening hours of the town library";

#[test]
fn a_public_fact_is_searched_and_drafted() {
    let routing = classify(&Picks("fact", &[("fact", 0.86), ("gather", 0.08), ("act", 0.05), ("personal", 0.01)]), REQUEST).unwrap();
    assert_eq!(routing.route, Route::Fact);
    assert!(routing.may_search() && routing.drafts());
    // A gathering is searched, not drafted.
    let routing = classify(&Picks("gather", &[("fact", 0.3), ("gather", 0.6), ("act", 0.05), ("personal", 0.05)]), REQUEST).unwrap();
    assert!(routing.may_search() && !routing.drafts());
}

#[test]
fn a_request_that_may_be_about_the_persons_accounts_never_goes_to_the_search() {
    // Picked as a fact, but with a real weight on the person's own accounts.
    let routing = classify(&Picks("fact", &[("fact", 0.55), ("gather", 0.05), ("act", 0.1), ("personal", 0.3)]), REQUEST).unwrap();
    assert!(!routing.may_search() && !routing.drafts());
    let routing = classify(&Picks("personal", &[("personal", 0.9), ("fact", 0.1)]), REQUEST).unwrap();
    assert_eq!(routing.route, Route::Personal);
    assert!(!routing.may_search());
    // Work on a site's own controls goes to the browser alone.
    assert!(!classify(&Picks("act", &[("act", 0.9), ("personal", 0.0)]), REQUEST).unwrap().may_search());
    // Weights without the personal route's: not trusted.
    assert!(!classify(&Picks("fact", &[("fact", 0.9)]), REQUEST).unwrap().may_search());
}

#[test]
fn talk_with_the_agent_opens_no_page_and_asks_no_search() {
    let routing = classify(&Picks("talk", &[("talk", 0.9), ("personal", 0.07), ("fact", 0.03)]), REQUEST).unwrap();
    assert_eq!(routing.route, Route::Talk);
    assert!(!routing.may_search() && !routing.drafts());
    // The key round-trips, and the weights alone can pick it.
    assert_eq!(classify(&Picks("", &[("talk", 0.6), ("personal", 0.4)]), REQUEST).unwrap().route, Route::Talk);
    // A pick of the person's accounts stays the browser's, whatever weight talk has.
    assert_eq!(classify(&Picks("personal", &[("personal", 0.5), ("talk", 0.4)]), REQUEST).unwrap().route, Route::Personal);
}

#[test]
fn the_pick_alone_or_the_weights_alone_route_the_request() {
    let routing = classify(&Picks("fact", &[]), REQUEST).unwrap();
    assert!(routing.drafts());
    let routing = classify(&Picks("", &[("act", 0.7), ("fact", 0.3)]), REQUEST).unwrap();
    assert_eq!(routing.route, Route::Act);
    assert!(classify(&Picks("elsewhere", &[]), REQUEST).is_err());
}

/// Answers `apps` and says what it was offered.
struct Offered(std::sync::Mutex<Vec<String>>);

impl Decider for Offered {
    fn decide(&self, decision: Decision) -> Result<Verdicts, Error> {
        let question = &decision.questions[ASK_ROUTE];
        *self.0.lock().unwrap() = question.options.keys().cloned().collect();
        let mut answers = BTreeMap::new();
        answers.insert(ASK_ROUTE.to_string(), Answer { choice: Some("apps".into()), probabilities: [("apps".to_string(), 0.9), ("personal".to_string(), 0.1)].into(), ..Default::default() });
        Ok(Verdicts { answers, ..Default::default() })
    }
    fn name(&self) -> &str {
        "offered"
    }
}

/// Keeps the text the router was given for the route of the apps.
struct Described(std::sync::Mutex<String>);

impl Decider for Described {
    fn decide(&self, decision: Decision) -> Result<Verdicts, Error> {
        *self.0.lock().unwrap() = decision.questions[ASK_ROUTE].options.get("apps").cloned().unwrap_or_default();
        let mut answers = BTreeMap::new();
        answers.insert(ASK_ROUTE.to_string(), Answer { choice: Some("apps".into()), probabilities: [("apps".to_string(), 0.9)].into(), ..Default::default() });
        Ok(Verdicts { answers, ..Default::default() })
    }
    fn name(&self) -> &str {
        "described"
    }
}

#[test]
fn a_tool_that_is_neither_mail_nor_calendar_makes_the_route_speak_of_apps_in_general_and_mail_alone_reads_as_before() {
    let decider = Described(Default::default());
    classify_with(&decider, "any unread mail from Bob?", &[OFFER_MAIL.to_string(), OFFER_CALENDAR.to_string()]).unwrap();
    let before = decider.0.lock().unwrap().clone();
    assert!(before.starts_with("It asks about the person's own email or calendar, which are connected,") && before.contains(OFFER_MAIL) && before.contains(OFFER_CALENDAR), "{before}");
    classify_with(&decider, "what is in my notes folder?", &[OFFER_MAIL.to_string(), "files.read_file (Reads a file. (from Files))".to_string()]).unwrap();
    let after = decider.0.lock().unwrap().clone();
    assert!(after.starts_with("It asks about something in the apps and services the person connected") && after.contains("files.read_file") && after.contains(OFFER_MAIL), "{after}");
    assert!(after.contains("is not this, nor one that also asks"), "{after}");
    // A tool that changes something is offered: a request for exactly that is this route's, with the person asked first.
    classify_with(&decider, "put lunch on my calendar on Tuesday", &[OFFER_CALENDAR.to_string(), OFFER_CALENDAR_CREATE.to_string()]).unwrap();
    let writes = decider.0.lock().unwrap().clone();
    assert!(writes.contains(OFFER_CALENDAR_CREATE) && writes.contains("is this only when one of the tools listed here does exactly that"), "{writes}");
}

#[test]
fn the_route_of_the_apps_is_offered_only_when_an_app_is_connected_and_never_goes_to_the_search() {
    let decider = Offered(Default::default());
    // Not offered: a model that picks it anyway is not believed.
    let routing = classify_with(&decider, "any unread mail from Bob?", &[]).unwrap();
    assert!(!decider.0.lock().unwrap().contains(&"apps".to_string()));
    assert_eq!(routing.route, Route::Personal);
    let routing = classify_with(&decider, "any unread mail from Bob?", &["read the person's email in Gmail".to_string()]).unwrap();
    assert!(decider.0.lock().unwrap().contains(&"apps".to_string()));
    assert_eq!(routing.route, Route::Apps);
    assert!(!routing.may_search() && !routing.drafts());
}

/// How a scripted decider answers a decision.
type Reply = Box<dyn Fn(&Decision) -> Result<Verdicts, Error> + Send + Sync>;

/// Answers each decision with `reply`, and keeps what it was asked.
struct Scripted {
    reply: Reply,
    seen: std::sync::Mutex<Vec<Decision>>,
}

impl Decider for Scripted {
    fn decide(&self, decision: Decision) -> Result<Verdicts, Error> {
        let reply = (self.reply)(&decision);
        self.seen.lock().unwrap().push(decision);
        reply
    }
    fn name(&self) -> &str {
        "scripted"
    }
}

fn scripted(reply: impl Fn(&Decision) -> Result<Verdicts, Error> + Send + Sync + 'static) -> Scripted {
    Scripted { reply: Box::new(reply), seen: Default::default() }
}

fn verdicts(route: &str, weights: &[(&str, f64)], refers_back: Option<f64>) -> Verdicts {
    let mut answers = BTreeMap::new();
    answers.insert(ASK_ROUTE.to_string(), Answer { choice: Some(route.to_string()), probabilities: weights.iter().map(|(k, w)| (k.to_string(), *w)).collect(), ..Default::default() });
    if let Some(weight) = refers_back {
        answers.insert(ASK_REFERS_BACK.to_string(), Answer { probability: Some(weight), ..Default::default() });
    }
    Verdicts { answers, ..Default::default() }
}

const BRIEF: &str = "Earlier turns of this conversation, oldest first:\n- Person said: \"read my latest mail\" -> handled by the apps route, used gmail.search";
const MAIL: &[&str] = &["search and read the person's email in Gmail"];

fn apps() -> Vec<String> {
    MAIL.iter().map(|line| line.to_string()).collect()
}

#[test]
fn the_earlier_turns_are_told_to_the_router_with_the_question_of_whether_the_message_points_back() {
    let decider = scripted(|_| Ok(verdicts("fact", &[("fact", 0.8), ("personal", 0.05)], Some(0.9))));
    let routing = classify_in(&decider, "what about the weekend?", &[], BRIEF).unwrap();
    let seen = decider.seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    let Part::Text(state) = &seen[0].state[0] else { panic!() };
    assert!(state.starts_with(BRIEF) && state.contains("points back to those turns") && state.ends_with("what about the weekend?"), "{state}");
    assert_eq!(seen[0].questions.keys().map(String::as_str).collect::<Vec<_>>(), vec![ASK_REFERS_BACK, ASK_ROUTE]);
    // A follow-up is not searched, whatever the route: the search sees only the person's words.
    assert!(routing.follows_up() && !routing.may_search() && !routing.drafts());
    assert_eq!(routing.refers_back, Some(0.9));
}

#[test]
fn a_request_with_no_earlier_turn_is_asked_as_it_always_was() {
    let decider = scripted(|_| Ok(verdicts("fact", &[("fact", 0.8), ("personal", 0.05)], None)));
    let routing = classify_in(&decider, "opening hours of the library", &[], "  ").unwrap();
    let seen = decider.seen.lock().unwrap();
    let Part::Text(state) = &seen[0].state[0] else { panic!() };
    assert_eq!(state, "A person typed this request to an agent that uses a web browser for them:\n\nopening hours of the library");
    assert_eq!(seen[0].questions.len(), 1);
    assert!(!routing.follows_up() && routing.may_search());
}

#[test]
fn whether_an_answer_needs_depth_is_asked_in_the_same_call_only_when_wanted() {
    let decider = scripted(|_| {
        let mut answered = verdicts("talk", &[("talk", 0.9)], None);
        answered.answers.insert(ASK_DEEP.to_string(), Answer { probability: Some(0.8), ..Default::default() });
        Ok(answered)
    });
    let routing = classify_asking(&decider, "compare these two plans for me", &[], "", &[], true, false).unwrap();
    assert!(routing.wants_depth());
    assert_eq!(decider.seen.lock().unwrap()[0].questions.keys().map(String::as_str).collect::<Vec<_>>(), vec![ASK_DEEP, ASK_ROUTE]);
    let plain = classify_in(&decider, "hi", &[], "").unwrap();
    assert_eq!(decider.seen.lock().unwrap()[1].questions.len(), 1);
    assert!(plain.deep.is_some(), "the scripted answer carries it; a real one asked nothing of it has none");
}

#[test]
fn a_decision_model_that_refuses_two_questions_is_asked_the_one_that_matters() {
    let decider = scripted(|decision| {
        if decision.questions.len() > 1 { Err(Error::new(ErrorKind::BadRequest, "one question at a time")) } else { Ok(verdicts("act", &[("act", 0.9)], None)) }
    });
    let routing = classify_in(&decider, "and for business?", &[], BRIEF).unwrap();
    assert_eq!((routing.route, routing.refers_back), (Route::Act, None));
    assert_eq!(decider.seen.lock().unwrap().len(), 2);
    // Any other failure is the caller's to see.
    let down = scripted(|_| Err(Error::new(ErrorKind::Server, "down")));
    assert_eq!(classify_in(&down, "x", &[], BRIEF).unwrap_err().kind, ErrorKind::Server);
    assert_eq!(down.seen.lock().unwrap().len(), 1);
}

fn personal(weights: &[(&str, f64)], refers_back: Option<f64>, offered: bool) -> Routing {
    let decider = scripted({
        let weights: Vec<(String, f64)> = weights.iter().map(|(k, w)| (k.to_string(), *w)).collect();
        move |_| {
            let pairs: Vec<(&str, f64)> = weights.iter().map(|(k, w)| (k.as_str(), *w)).collect();
            Ok(verdicts("personal", &pairs, refers_back))
        }
    });
    classify_in(&decider, "that invitation. looks good?", &if offered { apps() } else { Vec::new() }, BRIEF).unwrap()
}

fn prior(route: &str, by: &str, age_secs: u64) -> Prior {
    Prior { route: route.to_string(), by: by.to_string(), age_secs }
}

#[test]
fn a_message_after_the_apps_turn_stays_with_the_apps_when_the_router_took_it_for_the_browser() {
    // The apps weigh nearly as much as the personal route: it stays with them.
    let mut routing = personal(&[("personal", 0.41), ("apps", 0.30), ("talk", 0.29)], None, true);
    routing.follow(Some(&prior("apps", "apps", 60)));
    assert_eq!((routing.route, routing.followed), (Route::Apps, true));
    // It points back to that turn, whatever the weights are.
    let mut routing = personal(&[("personal", 0.9), ("apps", 0.02)], Some(0.8), true);
    routing.follow(Some(&prior("talk", "apps", 60)));
    assert_eq!(routing.route, Route::Apps);
    // Not when the apps are far behind and it does not point back, when the turn was long ago,
    // when it was not the apps', when there was none, or when the apps were not offered.
    for (weights, refers, prior_turn, offered) in [
        (&[("personal", 0.9), ("apps", 0.02)][..], Some(0.1), Some(prior("apps", "apps", 60)), true),
        (&[("personal", 0.5), ("apps", 0.5)][..], Some(0.9), Some(prior("apps", "apps", 60 * 60)), true),
        (&[("personal", 0.5), ("apps", 0.5)][..], Some(0.9), Some(prior("act", "browser", 60)), true),
        (&[("personal", 0.5), ("apps", 0.5)][..], Some(0.9), None, true),
        (&[("personal", 0.5)][..], Some(0.9), Some(prior("apps", "apps", 60)), false),
    ] {
        let mut routing = personal(weights, refers, offered);
        routing.follow(prior_turn.as_ref());
        assert_eq!((routing.route, routing.followed), (Route::Personal, false), "{weights:?} {refers:?}");
    }
    // Only the personal route is moved: a fact stays a fact.
    let decider = scripted(|_| Ok(verdicts("fact", &[("fact", 0.9), ("apps", 0.05)], Some(0.2))));
    let mut routing = classify_in(&decider, "x", &apps(), BRIEF).unwrap();
    routing.follow(Some(&prior("apps", "apps", 10)));
    assert_eq!(routing.route, Route::Fact);
}

/// Says which service it is, with the weights given; it refuses more than one question when `one` is set.
struct Serves {
    weights: &'static [(&'static str, f64)],
    one: bool,
}

impl Decider for Serves {
    fn decide(&self, decision: Decision) -> Result<Verdicts, Error> {
        if self.one && decision.questions.len() > 1 {
            return Err(Error::new(ErrorKind::BadRequest, "one question at a time"));
        }
        let mut answers = BTreeMap::from([(ASK_ROUTE.to_string(), Answer { choice: Some("personal".into()), ..Default::default() })]);
        if let Some(question) = decision.questions.get(ASK_SERVICE) {
            assert_eq!(question.options.keys().map(String::as_str).collect::<Vec<_>>(), ["events", "letters", "none"]);
            assert_eq!(question.options["events"], "For the person's events.");
            answers.insert(ASK_SERVICE.to_string(), Answer { probabilities: self.weights.iter().map(|(name, weight)| (name.to_string(), *weight)).collect(), ..Default::default() });
        }
        Ok(Verdicts { answers, ..Default::default() })
    }
    fn name(&self) -> &str {
        "serves"
    }
}

/// "Put the review off by an hour" names no service: which one it needs is asked beside the route, of the skills that are on.
#[test]
fn the_services_a_request_needs_are_asked_beside_its_route() {
    let offered = [("events", "For the person's events."), ("letters", "For the person's mail.")].map(|(name, what)| (name.to_string(), what.to_string()));
    let ask = |weights, one| classify_asking(&Serves { weights, one }, "Put the review off by an hour", &[], "", &offered, false, false).unwrap();
    assert_eq!(ask(&[("events", 0.9), ("letters", 0.02), ("none", 0.08)], false).services, ["events"]);
    assert_eq!(ask(&[("letters", 0.4), ("events", 0.5), ("none", 0.1)], false).services, ["events", "letters"], "one that needs both, the surest first");
    assert!(ask(&[("events", 0.3), ("letters", 0.1), ("none", 0.6)], false).services.is_empty(), "not sure enough");
    assert!(ask(&[("other", 0.9), ("none", 0.1)], false).services.is_empty(), "only what was offered");
    let alone = ask(&[("events", 0.9)], true);
    assert!(alone.services.is_empty() && alone.route == Route::Personal, "a decision model of one question is asked the route");
    assert!(classify(&Serves { weights: &[], one: false }, "Put the review off by an hour").unwrap().services.is_empty(), "with no skill on, it is not asked");
}
