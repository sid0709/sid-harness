//! Which way a request goes, decided before the run by the decision model in one question.
//!
//! A run that walks a site step by step is the right way to fill a form and the slow way to
//! learn a fact: close to a minute for a figure a web search returns, with the page that states
//! it, in a few seconds. So the request is routed first. A public fact may be
//! drafted from a web search and confirmed on the page (`lookup.rs`); a question that gathers
//! several public pages is given the search's pages to start from; work on a site's controls,
//! and anything about the person's own accounts, goes to the browser alone. Talk with the agent
//! itself (a greeting, what it knows of the person from their vault) opens no page at all: it is
//! answered from what the agent already holds. And when the person has connected an app (Gmail,
//! Google Calendar) and given it a permission, a request about their mail or calendar may be
//! answered by asking the app directly: the route is offered only then, and no page is opened.
//!
//! The search sees the person's words, so a request that may be about their own mail,
//! documents or accounts never goes to it: the decision model's weight for that route must be
//! low, not merely lower than another's. The route is a probability, not a promise; what it
//! may change is only where the run starts and what it is told, and the page still decides
//! what the answer is.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::Serialize;

use crate::ports::{Decider, Decision, Error, ErrorKind, Part, Question, Usage};
use crate::thread::Prior;

/// The key of the question.
const ASK_ROUTE: &str = "route";
/// The key of the question of whether the message points back to the turns before it.
const ASK_REFERS_BACK: &str = "refers_back";
/// The key of the question of whether an answer in words needs careful thought (`classify_asking`).
const ASK_DEEP: &str = "deep";
/// How much weight on "it needs careful thought" has the deep model answer.
pub const DEEP_AT_LEAST: f64 = 0.5;
/// How much weight on "it points back" makes a message a follow-up.
pub const FOLLOW_UP_AT_LEAST: f64 = 0.5;
/// What the agent can do with the two apps that were connected first, as the router is told (`classify_asking`); the runner offers
/// these lines when a mail or a calendar tool is there (`runner/src/apps.rs`). Any other line is a tool of a server the person
/// added in Plugins & MCPs, and makes the route speak of apps and services in general.
pub const OFFER_MAIL: &str = "search and read the person's email in Gmail";
pub const OFFER_CALENDAR: &str = "list the person's calendars and events in Google Calendar";
/// What the agent can do when the person also let it create events, and the words that end the line of any tool that changes something:
/// every use of it waits for the person's yes. A route text that offers such a tool says so (`classify_asking`).
pub const OFFER_CALENDAR_CREATE: &str = "create events in Google Calendar (the person is asked first)";
pub const ASKS_FIRST: &str = "(the person is asked first)";

/// How close the weight of the apps must be to the weight of the personal route, when the last
/// turn was the apps', for the request to stay with them.
pub const FOLLOW_MARGIN: f64 = 0.15;
/// The most weight the route of the person's own accounts may have for the request to go to a
/// web search.
pub const PERSONAL_AT_MOST: f64 = 0.2;

/// The ways a request can go.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Route {
    /// A fact a public page states: drafted from a web search, confirmed on the page.
    Fact,
    /// Something put together from several public pages: the search's pages are where to start.
    Gather,
    /// Work with a site's own controls on public pages: the browser alone.
    Act,
    /// The person's own accounts or data: the browser alone, and nothing to the search.
    Personal,
    /// Conversation with the agent itself: a greeting, what it knows of the person, how it works.
    /// No search and no page: the answer is written from the person's vault.
    Talk,
    /// The person's mail or calendar, which a connected app can be asked directly: the app's
    /// tools answer, and no page is opened. Offered only when an app is connected.
    Apps,
    /// A picture to make: the image model draws it, and no page is opened. Offered only when the
    /// person chose an image model (`docs/settings-plan.md`, D).
    Image,
}

impl Route {
    fn key(self) -> &'static str {
        match self {
            Route::Fact => "fact",
            Route::Gather => "gather",
            Route::Act => "act",
            Route::Personal => "personal",
            Route::Talk => "talk",
            Route::Apps => "apps",
            Route::Image => "image",
        }
    }

    fn of(key: &str) -> Option<Route> {
        [Route::Fact, Route::Gather, Route::Act, Route::Personal, Route::Talk, Route::Apps, Route::Image].into_iter().find(|route| route.key() == key)
    }
}

/// The route of a request, with the weight of each.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Routing {
    pub route: Route,
    /// The probability of each route, by its key, when the decision model gave them.
    pub weights: BTreeMap<String, f64>,
    #[serde(skip)]
    pub usage: Usage,
    #[serde(skip)]
    pub latency: Duration,
    /// How many requests the decision took.
    #[serde(skip)]
    pub attempts: u32,
    /// The probability that the message points back to the turns before it ("that email", "the
    /// second one"), when the conversation was told to the decision model and it answered.
    pub refers_back: Option<f64>,
    /// Whether the route of the apps was offered.
    #[serde(skip)]
    pub apps_offered: bool,
    /// Whether the route was changed to the apps' because the last turn was theirs.
    #[serde(skip)]
    pub followed: bool,
    /// The probability that an answer in words needs careful thought rather than a quick reply, when it was asked
    /// (`classify_asking`): the talk and apps routes then answer with the deep model.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deep: Option<f64>,
}

impl Routing {
    /// Whether the message is a follow-up: it only means something with the turns before it. The
    /// search, which sees the person's words and nothing else, is not asked for it.
    pub fn follows_up(&self) -> bool {
        self.refers_back.is_some_and(|weight| weight >= FOLLOW_UP_AT_LEAST)
    }

    /// A message that follows the connected apps' last turn stays with them: when the router took
    /// it for the person's own accounts (the browser) and either it points back to that turn or the
    /// apps weigh nearly as much, the route is the apps'. A greeting or a thanks needs no change:
    /// with an app connected the apps answer it too. Nothing changes when the apps were not
    /// offered, or the last turn was long ago (`thread::STICKY_SECS`).
    pub fn follow(&mut self, prior: Option<&Prior>) {
        if !prior.is_some_and(|prior| prior.is_apps() && prior.is_recent()) {
            return;
        }
        if !self.apps_offered || self.route != Route::Personal {
            return;
        }
        let weight = |key: &str| self.weights.get(key).copied().unwrap_or(0.0);
        if self.follows_up() || weight(Route::Apps.key()) + FOLLOW_MARGIN >= weight(Route::Personal.key()) {
            self.route = Route::Apps;
            self.followed = true;
        }
    }

    /// Whether the request may go to a web search: a request about the public web, which the
    /// decision model does not think may be about the person's own accounts.
    pub fn may_search(&self) -> bool {
        let personal = match self.weights.get(Route::Personal.key()) {
            Some(weight) => *weight,
            // Without weights, the pick alone, which was not the personal route.
            None if self.weights.is_empty() => 0.0,
            None => 1.0,
        };
        matches!(self.route, Route::Fact | Route::Gather) && personal < PERSONAL_AT_MOST && !self.follows_up()
    }

    /// Whether an answer may be drafted from the search before the page is read.
    pub fn drafts(&self) -> bool {
        self.route == Route::Fact && self.may_search()
    }

    /// Whether an answer in words wants the deep model: the decision model was asked, and thought so.
    pub fn wants_depth(&self) -> bool {
        self.deep.is_some_and(|weight| weight >= DEEP_AT_LEAST)
    }
}

/// Asks the decision model which way the request goes, when no app is connected.
pub fn classify(decider: &dyn Decider, request: &str) -> Result<Routing, Error> {
    classify_with(decider, request, &[])
}

/// Asks the decision model which way the request goes. `apps` says, one line each, what the
/// connected apps let the agent do ("read the person's email in Gmail"); with none, the route
/// of the apps is not offered.
pub fn classify_with(decider: &dyn Decider, request: &str, apps: &[String]) -> Result<Routing, Error> {
    classify_in(decider, request, apps, "")
}

/// `classify_with`, told what was said earlier in the chat: `brief` is `Rendered::brief`, the
/// person's words and the names of the routes and tools, never what an answer or a mail said (the
/// router is not shown what others wrote). A message that points back to those turns is read with
/// them, and the decision model is asked, in the same call, whether it does.
pub fn classify_in(decider: &dyn Decider, request: &str, apps: &[String], brief: &str) -> Result<Routing, Error> {
    classify_asking(decider, request, apps, brief, false, false)
}

/// `classify_in`, asking in the same call, with `depth`, whether an answer in words needs careful thought (a comparison, a
/// plan, a long piece of writing) rather than a quick reply: the choice between the quick model and the deep one costs no
/// call of its own. A decision model that refuses more than one question is asked the route alone. With `images`, a picture
/// to make is one of the routes.
pub fn classify_asking(decider: &dyn Decider, request: &str, apps: &[String], brief: &str, depth: bool, images: bool) -> Result<Routing, Error> {
    let mut options = BTreeMap::new();
    options.insert(
        Route::Fact.key().to_string(),
        "It asks for a fact, a figure, a rule or a short answer that a public web page states (a price, an allowance, a limit, a date, opening hours, a requirement, a definition), to be read from one page.".to_string(),
    );
    options.insert(
        Route::Gather.key().to_string(),
        "It asks for something put together from several public pages: a list, a comparison, the best or the most of several, what different sources say, or one page among many that meets conditions.".to_string(),
    );
    options.insert(
        Route::Act.key().to_string(),
        "It asks for something to be done with a website's own controls on public pages: a form filled in, a site's own search, sorting or filters used, a checker or calculator run, a booking or a purchase, something posted.".to_string(),
    );
    options.insert(
        Route::Personal.key().to_string(),
        "It is about the person's own accounts or data, or needs them signed in: their email, documents, files, calendar, messages, contacts, orders, bookings, bank, social media or work tools, or the page they have open.".to_string(),
    );
    options.insert(
        Route::Talk.key().to_string(),
        "It is conversation with the agent itself, with no page to open and nothing to look up or do: a greeting, thanks, a question about what the agent knows or remembers of the person (their details, notes, files, résumés, what they saved), or about how the agent works. A request to read, find or fill something in on a site or in an account is not this.".to_string(),
    );
    if !apps.is_empty() {
        // Mail and calendar keep the words they have always had. A tool of any other kind (a server the person added) makes the
        // route speak of the apps and services they connected, so that a request for what such a tool reaches is not taken for the
        // person's own accounts, which the browser would open.
        let text = if apps.iter().all(|line| line == OFFER_MAIL || line == OFFER_CALENDAR) {
            format!(
                "It asks about the person's own email or calendar, which are connected, so the agent can read them directly without opening a page. The agent can: {}. A follow-up about a message or event the agent has just read for them is this too. A request to send, delete or change something is not this, nor one that also asks for something to be done on a website (a booking, a purchase, a form), even when it asks to look in the mail afterwards.",
                apps.join("; ")
            )
        } else if apps.iter().any(|line| line.ends_with(ASKS_FIRST)) {
            // A tool that changes something is among them: a request for exactly that is this route's, and the person is asked first.
            format!(
                "It asks about something in the apps and services the person connected: their email or calendar, or what the tools listed here reach (a folder of files, a notes app, a service of their own), which the agent can ask directly without opening a page. The agent can: {}. A follow-up about something the agent has just read for them is this too. A request to send, create, change or delete something is this only when one of the tools listed here does exactly that (the person is asked first); for anything else it is not this, nor is one that also asks for something to be done on a website (a booking, a purchase, a form), even when it asks to look in the apps afterwards.",
                apps.join("; ")
            )
        } else {
            format!(
                "It asks about something in the apps and services the person connected: their email or calendar, or what the tools listed here reach (a folder of files, a notes app, a service of their own), which the agent can ask directly without opening a page. The agent can: {}. A follow-up about something the agent has just read for them is this too. A request to send, delete, create or change something is not this, nor one that also asks for something to be done on a website (a booking, a purchase, a form), even when it asks to look in the apps afterwards.",
                apps.join("; ")
            )
        };
        options.insert(Route::Apps.key().to_string(), text);
    }
    if images {
        options.insert(
            Route::Image.key().to_string(),
            "It asks for a picture to be made: drawn, painted, generated or designed as an image (a drawing of an animal, a logo, an illustration, a poster), with no page to open. A request to find a picture on the web, or to describe one, is not this.".to_string(),
        );
    }
    let mut questions = BTreeMap::new();
    questions.insert(ASK_ROUTE.to_string(), Question::choice("Which kind of request is this?", options));
    let told = !brief.trim().is_empty();
    let mut text = String::new();
    if told {
        text.push_str(brief.trim());
        text.push_str("\n\nA short message that points back to those turns (\"that email\", \"the second one\", \"what about the weekend?\") is about what they were about.\n\n");
    }
    text.push_str(&format!("A person typed this request to an agent that uses a web browser for them:\n\n{}", request.trim()));
    let state = vec![Part::Text(text)];
    let mut asked = questions.clone();
    if told {
        asked.insert(
            ASK_REFERS_BACK.to_string(),
            Question::yes_no("Does this request only make sense with the earlier turns above, because it points back to something said or done in them (\"that email\", \"the second one\", \"and for children?\", \"what about the weekend?\")? A request that stands on its own, even on the same subject, is not this."),
        );
    }
    if depth {
        asked.insert(
            ASK_DEEP.to_string(),
            Question::yes_no("If this is answered in words, with no page to open, does a good answer need careful thought (several steps of reasoning, a comparison, a plan, a long piece of writing, a careful reading of several messages) rather than a quick reply (a greeting, a fact the agent holds, a short look at one message)?"),
        );
    }
    let verdicts = if asked.len() > 1 {
        match decider.decide(Decision { state: state.clone(), questions: asked, rule: "route" }) {
            Ok(verdicts) => verdicts,
            // A decision model that refuses two questions at once is asked the one that matters.
            Err(refused) if refused.kind == ErrorKind::BadRequest => decider.decide(Decision { state, questions, rule: "route" })?,
            Err(other) => return Err(other),
        }
    } else {
        decider.decide(Decision { state, questions, rule: "route" })?
    };
    let answer = verdicts.answers.get(ASK_ROUTE).ok_or_else(|| Error::new(ErrorKind::Server, "the decision model did not route the request"))?;
    let route = answer
        .choice
        .as_deref()
        .and_then(Route::of)
        .or_else(|| answer.probabilities.iter().max_by(|a, b| a.1.total_cmp(b.1)).and_then(|(key, _)| Route::of(key)))
        .ok_or_else(|| Error::new(ErrorKind::Server, "the decision model routed the request nowhere known"))?;
    // A route that was not offered is not one the model may take: the request is about the
    // person's own accounts, and the browser does it.
    let route = if route == Route::Apps && apps.is_empty() { Route::Personal } else { route };
    // Nor a picture to make, with no model to draw it: the browser looks for a way.
    let route = if route == Route::Image && !images { Route::Act } else { route };
    Ok(Routing {
        route,
        weights: answer.probabilities.clone(),
        usage: verdicts.usage,
        latency: verdicts.latency,
        attempts: verdicts.attempts,
        refers_back: verdicts.yes(ASK_REFERS_BACK),
        apps_offered: !apps.is_empty(),
        followed: false,
        deep: verdicts.yes(ASK_DEEP),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::{Answer, Verdicts};

    /// Picks one route with the weights given.
    struct Picks(&'static str, &'static [(&'static str, f64)]);

    impl Decider for Picks {
        fn decide(&self, decision: Decision) -> Result<Verdicts, Error> {
            let question = &decision.questions[ASK_ROUTE];
            assert_eq!(question.options.len(), 5);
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
        let routing = classify_asking(&decider, "compare these two plans for me", &[], "", true, false).unwrap();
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
}
