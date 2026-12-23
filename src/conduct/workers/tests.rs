//! Whoever gives parts out: what the run has that its parts are to have, what is kept of them, and how the calls of the tool
//! are taken.

use std::sync::{Arc, mpsc};

use super::*;
use crate::{
    conduct::{
        browser_run::agent,
        end_to_end::{Scripted, begin},
        watch::Watch,
    },
    mission::RunCommand,
    profile::Profile,
    tools::ToolGrant,
};

/// Tools that are asked about, that write, that change nothing else and that cannot be called now.
struct Strict;

impl ToolPort for Strict {
    fn writes(&self, _tool: &Tool) -> bool {
        true
    }
    fn refusal(&self, _tool: &Tool, _arguments: &Value) -> Option<String> {
        Some("Not from this page.".into())
    }
    fn call(&self, tool: &Tool, _arguments: Value) -> Result<String, String> {
        Ok(format!("{} was called", tool.id))
    }
}

/// Has `test` do with the crews of a run that has begun, and with the line the person says things on.
fn with(name: &str, test: impl FnOnce(Crews<'_>, &Agent, &str, &Inbox<'_>, &mpsc::Sender<RunCommand>)) {
    let (job, lines, _seen, person, runs) = begin(name, "Ask each shop", Scripted::new("act", "{}", &Arc::default()));
    std::fs::create_dir_all(&runs).unwrap();
    let watch = Watch { teller: lines.teller.clone(), cancelled: lines.cancelled.clone(), on_call: None };
    let agent = agent(&job.options, "driving", &runs, &watch);
    let bench = Bench::new(&job.options, &job.chat, None, &runs, &lines.cancelled);
    let id = agent.start(Task::new("Ask each shop"), Profile::new("The person is Jane."));
    let inbox = Inbox::new(&lines.commands);
    test(Crews::new(&agent, &id, "driving", &job.options, &bench, &runs, &lines, &inbox), &agent, &id, &inbox, &person);
    let _ = std::fs::remove_dir_all(&runs);
}

#[test]
fn what_the_person_gave_the_run_is_handed_to_its_parts() {
    with("crews-given", |crews, agent, id, inbox, person| {
        let private = RunCommand::Private { id: "q1".into(), key: "card".into(), label: "Card".into(), value: "41".into() };
        person.send(private.clone()).unwrap();
        assert_eq!(inbox.try_recv(), Ok(private));
        {
            let session = agent.session(id).unwrap();
            let mut session = session.lock().unwrap();
            session.vault_leave.insert("phone".into(), true);
            session.tool_grants.insert("mail.send".into(), ToolGrant::Allowed);
            session.task.language = "Korean".into();
        }
        let (task, given) = crews.lead().unwrap();
        assert_eq!((task.goal.as_str(), task.language.as_str()), ("Ask each shop", "Korean"), "the task as it is by now");
        assert_eq!(given.profile.facts, "The person is Jane.");
        assert_eq!((given.kept.get("phone"), given.tools.get("mail.send")), (Some(&true), Some(&ToolGrant::Allowed)));
        assert_eq!(given.private, [("card".to_owned(), "41".to_owned())]);
    });
}

#[test]
fn the_runs_of_every_crew_are_kept() {
    with("crews-kept", |crews, _, _, _, _| {
        crews.keep_runs(vec![json!({"crew": 1, "run": "a"}), json!({"crew": 1, "run": "b"})]);
        crews.keep_runs(vec![json!({"crew": 2, "run": "c"})]);
        let kept: Vec<Value> = serde_json::from_slice(&std::fs::read(crews.folder.join("workers.json")).unwrap()).unwrap();
        assert_eq!(kept.iter().map(|run| run["run"].as_str().unwrap()).collect::<Vec<_>>(), ["a", "b", "c"]);
    });
}

#[test]
fn giving_parts_out_is_the_run_s_own_and_every_other_call_is_the_platform_s() {
    with("crews-tool", |crews, _, _, _, _| {
        let tools = WithCrews { tools: &Strict, crews };
        let (own, other) = (tool(3), Tool { id: "mail.send".into(), ..tool(3) });
        let of = |tool: &Tool| (tools.approved_read(tool), tools.writes(tool), tools.changes(tool, &json!({})), tools.refusal(tool, &json!({})).is_some());
        assert_eq!(of(&own), (true, false, true, false), "nobody is asked, and what the parts make is new to the run's other tools");
        assert_eq!(of(&other), (false, true, false, true));
        assert_eq!(tools.call(&other, json!({})), Ok("mail.send was called".into()));
        assert!(tools.call(&own, json!({})).unwrap().starts_with("Not done: "));
    });
}
