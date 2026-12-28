//! What a web search found before a run, and whether a page of it is opened.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use serde_json::json;

use super::{Clients, Decider, Decision, Decisions, Drawer, Model, OpenRouter, Scripted, Verdicts, begin, conduct};
use crate::{
    openrouter::{HttpResponse, Transport},
    ports::{Answer, Error},
    skill::built_in,
};

const FOUND: &str = "https://library.example/sundays";

/// The scripted models, with a web search beside them that drafts the answer from a page it found.
struct Searches(Scripted);

/// The search's answer, streamed; every other call is refused, and none leaves the test.
struct Answered;

impl Transport for Answered {
    fn post(&self, _url: &str, _bearer: &str, _body: &[u8]) -> Result<HttpResponse, Error> {
        Ok(HttpResponse { status: 400, body: "{}".into(), retry_after: None })
    }
    fn post_stream(&self, _url: &str, _bearer: &str, _body: &[u8], on_line: &mut dyn FnMut(&str)) -> Result<HttpResponse, Error> {
        // A line that the page in front does not hold, so that the draft is to be checked on its own page.
        let draft = json!({"found": true, "answer": "On Sundays it opens at noon.", "url": FOUND, "source": ["Sundays from noon"]}).to_string();
        on_line(&format!("data: {}", json!({"choices": [{"delta": {"content": draft}}]})));
        on_line("data: [DONE]");
        Ok(HttpResponse { status: 200, body: String::new(), retry_after: None })
    }
}

/// The router of a request for a fact of the public web, surely not about the person's own accounts: only such a one goes to a search.
struct AFact;

impl Decider for AFact {
    fn decide(&self, decision: Decision) -> Result<Verdicts, Error> {
        let route = Answer { choice: Some("fact".into()), probabilities: BTreeMap::from([("fact".into(), 0.9), ("personal".into(), 0.02)]), ..Default::default() };
        let answers = decision.questions.into_keys().map(|key| {
            let answer = if key == "route" { route.clone() } else { Answer { probability: Some(0.0), ..Default::default() } };
            (key, answer)
        });
        Ok(Verdicts { answers: answers.collect(), ..Default::default() })
    }
    fn name(&self) -> &str {
        "a-fact"
    }
}

impl Clients for Searches {
    fn client(&self, model: &str) -> Box<dyn Model + Send + Sync> {
        self.0.client(model)
    }
    fn driver(&self, model: &str) -> Box<dyn Model + Send + Sync> {
        self.0.driver(model)
    }
    fn summarizer(&self, model: &str, timeout: Duration) -> Box<dyn Model + Send + Sync> {
        self.0.summarizer(model, timeout)
    }
    fn keyed(&self, model: &str, effort: &str) -> OpenRouter {
        OpenRouter::new("key", model, "https://openrouter.test/api/v1", effort, Box::new(Answered))
    }
    fn openrouter(&self) -> bool {
        true
    }
    fn decisions(&self, model: &str) -> Decisions {
        self.0.decisions(model).over(Answered)
    }
    fn decider(&self, model: &str) -> Box<dyn Decider + Send + Sync> {
        self.0.decider(model)
    }
    fn router(&self, _model: &str) -> Box<dyn Decider + Send + Sync> {
        Box::new(AFact)
    }
    fn drawer(&self) -> Result<Drawer, String> {
        self.0.drawer()
    }
}

/// The pages opened by a run whose request is about `site`, with `skill` on and the skills the sheet names.
fn opened(name: &str, site: Option<&str>, skill: &str, named: &[&str]) -> Vec<String> {
    let sheet = json!({"start_url": site, "done_when": "the answer is read", "approach": [], "watch_out": [], "allow": {}, "relentless": false,
        "show_screen": false, "skills": named, "summary": "Say when it opens"});
    let mut clients = Scripted::new("fact", "{}", &Arc::new(Mutex::new(Vec::new())));
    clients.sheet = Box::leak(sheet.to_string().into_boxed_str());
    let (mut job, lines, seen, _commands, runs) = begin(name, "When does it open?", Scripted::new("fact", "{}", &Arc::default()));
    job.options.clients = Arc::new(Searches(clients));
    job.options.skills = vec![built_in(skill).unwrap()];
    conduct(job, &lines).expect("the answer");
    let _ = std::fs::remove_dir_all(runs);
    let opened = seen.opened.lock().unwrap().clone();
    opened
}

/// Runs of 2026-12-28 were asked what a video says, which the skill for its site reads with no page. One began on another site's page
/// about the video, which a web search had found, and the next went to the video's own page, to check the draft of the search on it.
#[test]
fn a_request_a_skill_does_with_no_page_has_none_opened_that_a_search_found() {
    let site = crate::skillset::by_name("notion").unwrap().sites[0];
    assert_eq!(opened("found-by-skill", Some(site), "notion", &[]), [""; 0]);
    assert_eq!(opened("found-skill-off", Some(site), "pdf", &[]), [site], "with the skill off, its site is opened");
}

/// One that needs a skill beside a fact of the web still begins where the fact is.
#[test]
fn a_fact_begins_on_the_page_found_for_it_also_when_a_skill_is_to_send_it() {
    assert_eq!(opened("found-fact", None, "pdf", &[]), [FOUND]);
    assert_eq!(opened("found-fact-to-send", None, "gmail", &["gmail"]), [FOUND]);
}
