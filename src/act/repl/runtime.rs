//! One Boa context per running task. Boa objects never leave their owner thread.
//! The browser services each evaluation's requests and never lends the JS thread a borrowed pointer.
use super::{FetchCall, FetchReply, Script, SessionPort, SitePage, Value, checked, js};
use std::sync::mpsc::{Sender, channel};

type Answer = Result<String, String>;
type Reply = Result<FetchReply, String>;
type Command = (Script, Vec<Value>, Sender<Request>);
pub(crate) struct Runtime(Sender<Command>);

enum Request {
    Native(crate::browse::SkillRequest, Sender<Result<Value, String>>),
    Fetch(FetchCall, Sender<Reply>),
    Batch(Vec<FetchCall>, Sender<Vec<Reply>>),
    Page(SitePage, Sender<Result<Value, String>>),
    Done(Answer),
}

const STOPPED: &str = "The task's JavaScript context closed.";
struct Bridge(Sender<Request>);

impl SessionPort for Bridge {
    fn fetch(&mut self, call: &FetchCall) -> Reply {
        let (tx, rx) = channel();
        self.0.send(Request::Fetch(call.clone(), tx)).map_err(|_| STOPPED)?;
        rx.recv().map_err(|_| STOPPED)?
    }
    fn fetch_all(&mut self, calls: &[FetchCall]) -> Vec<Reply> {
        let (tx, rx) = channel();
        let _ = self.0.send(Request::Batch(calls.to_owned(), tx));
        rx.recv().unwrap_or_else(|_| vec![Err(STOPPED.into()); calls.len()])
    }
    fn native(&mut self, call: &crate::browse::SkillRequest) -> Result<Value, String> {
        let (tx, rx) = channel();
        self.0.send(Request::Native(call.clone(), tx)).map_err(|_| STOPPED)?;
        rx.recv().map_err(|_| STOPPED)?
    }

    fn site_page(&mut self, call: &SitePage) -> Result<Value, String> {
        let (tx, rx) = channel();
        self.0.send(Request::Page(call.clone(), tx)).map_err(|_| STOPPED)?;
        rx.recv().map_err(|_| STOPPED)?
    }
}

impl Runtime {
    pub(crate) fn start() -> Result<Self, String> {
        let (tx, rx) = channel::<Command>();
        std::thread::Builder::new()
            .name("sid-js".into())
            .stack_size(8 << 20)
            .spawn(move || {
                let mut context = boa_engine::Context::default();
                for (script, research, sender) in rx {
                    let mut port = Bridge(sender);
                    let answer = js::execute(&script, &mut port, &mut context, &research);
                    let _ = port.0.send(Request::Done(answer));
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self(tx))
    }

    pub(crate) fn run(&self, script: &Script, port: &mut dyn SessionPort, research: Vec<Value>) -> Answer {
        let (tx, rx) = channel();
        self.0.send((checked(script)?, research, tx)).map_err(|_| STOPPED)?;
        for request in rx {
            match request {
                Request::Fetch(call, tx) => {
                    let _ = tx.send(port.fetch(&call));
                }
                Request::Batch(calls, tx) => {
                    let _ = tx.send(port.fetch_all(&calls));
                }
                Request::Native(call, tx) => {
                    let _ = tx.send(port.native(&call));
                }
                Request::Page(call, tx) => {
                    let _ = tx.send(port.site_page(&call));
                }
                Request::Done(answer) => return answer,
            }
        }
        Err(STOPPED.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn state_and_helpers_live_only_in_one_run_and_permissions_do_not_persist() {
        let rt = Runtime::start().unwrap();
        let mut count = 0;
        let mut send = |_: &FetchCall| {
            count += 1;
            Ok(FetchReply {
                status: 200,
                ..Default::default()
            })
        };
        let mut port = super::super::FetchOnly(&mut send);
        let mut script = Script {
            origin: Some("https://example.com".into()),
            write: true,
            source: "sid.double = n => n*2; sid.x=21; sid.f = sessionFetch; return sid.double(sid.x)".into(),
            ..Default::default()
        };
        assert_eq!(rt.run(&script, &mut port, vec![]).unwrap(), "42");
        script.source = "return sid.double(sid.x)+1".into();
        script.origin = None;
        assert_eq!(rt.run(&script, &mut port, vec![]).unwrap(), "43");
        script.source = "return typeof sid.x".into();
        assert_eq!(
            Runtime::start().unwrap().run(&script, &mut port, vec![]).unwrap(),
            "undefined"
        );
        script.origin = Some("https://example.com".into());
        script.write = false;
        script.source = "sid.f('https://example.com/x',{method:'POST'})".into();
        assert_eq!(rt.run(&script, &mut port, vec![]).unwrap_err(), crate::repl::NEEDS_LEAVE);
        script.source = "return sessionFetchAll(['https://example.com/a','https://other.org/b'])".into();
        assert!(rt.run(&script, &mut port, vec![]).unwrap_err().contains("origin"));
        script.source = "return sid.table()".into();
        let batch = json!({"columns":["country"],"pages":[{"url":"https://a","values":["France"]}]});
        assert_eq!(
            rt.run(&script, &mut port, vec![batch.clone(), batch]).unwrap(),
            r#"[["country"],["France"]]"#
        );
        assert_eq!(count, 0);
    }

    #[test]
    fn ordered_session_reads_keep_large_results_and_individual_errors() {
        let rt = Runtime::start().unwrap();
        let large = "안녕🙂".repeat(25_000);
        let mut send = |call: &FetchCall| {
            assert_eq!(call.method, "GET");
            if call.url.ends_with("/7") {
                return Err("offline".into());
            }
            let text = if call.url.ends_with("/0") {
                large.clone()
            } else {
                call.url.clone()
            };
            Ok(FetchReply {
                status: 200,
                text,
                cut: false,
            })
        };
        let mut port = super::super::FetchOnly(&mut send);
        let mut script = Script {
            origin:Some("https://example.com".into()),
            source:r#"sid.read = sessionFetchAll(Array.from({length:40}, (_,i) => "https://example.com/"+i)); return sid.read[0].text"#.into(),
            ..Default::default()
        };
        assert_eq!(rt.run(&script, &mut port, vec![]).unwrap(), large);
        script.source = "return [sid.read.length, sid.read[7].error, sid.read[39].text]".into();
        assert_eq!(
            rt.run(&script, &mut port, vec![]).unwrap(),
            r#"[40,"offline","https://example.com/39"]"#
        );
    }
}

#[test]
fn prepared_table_survives_approval_and_is_grouped_in_output_order() {
    use serde_json::json;
    let rt = Runtime::start().unwrap();
    let mut send = |_: &FetchCall| panic!("no network expected");
    let mut port = super::FetchOnly(&mut send);
    let batch = json!({"columns":["company","site","product","~category"],"pages":[
        {"url":"a","values":["A","one","tools","B"]},
        {"url":"b","values":["B","two","games","A"]},
        {"url":"c","asked":"c","error":"not_found"}
    ]});
    let mut script = Script {
        skills: vec!["google-sheets".into()],
        source: r#"
        const t = sid.prepare({"기업":"company","설명":"product","URL":"site","분류":"category"},
            {count:2,groupBy:"분류",uniqueBy:"기업"});
        return googleSheets.create("Title",t)
    "#
        .into(),
        ..Default::default()
    };
    assert!(rt.run(&script, &mut port, vec![batch]).is_err());
    script.source = "return [sid.finalTable[1],sid.check().failed]".into();
    assert_eq!(
        rt.run(&script, &mut port, vec![]).unwrap(),
        r#"[["B","games","two","A"],["c"]]"#
    );
    script.source = "return sid.prepare({name:'company'},{count:3,strict:true})".into();
    assert!(rt.run(&script, &mut port, vec![]).unwrap_err().contains("got 2"));
}

#[cfg(test)]
#[path = "research_write_tests.rs"]
mod research_write;
