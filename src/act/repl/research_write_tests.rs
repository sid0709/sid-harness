//! Exercise the real JS runtime, permission gate, Sheets writer, comparison
//! and research checkpoint. Only the remote editor and CSV endpoint are fake.
use super::*;
use crate::browse::{ResearchWrite, SkillRequest};
use serde_json::json;

#[derive(Default)]
struct Sheets {
    csv: String,
    created: usize,
    writes: usize,
    reads: usize,
    write: Option<ResearchWrite>,
    events: Vec<Value>,
}
impl SessionPort for Sheets {
    fn native(&mut self, call: &SkillRequest) -> Result<Value, String> {
        match call {
            SkillRequest::Sheets(_) => return Ok(json!(false)),
            SkillRequest::Research(r) => self.write = Some(r.clone()),
            SkillRequest::Diagnostic(d) => self.events.push(d.clone()),
        }
        Ok(Value::Null)
    }
    fn fetch(&mut self, call: &FetchCall) -> Reply {
        assert!(call.url.contains("export?format=csv"));
        self.reads += 1;
        if self.reads == 1 {
            return Ok(FetchReply {
                status: 429,
                text: String::new(),
                cut: false,
            });
        }
        Ok(FetchReply {
            status: 200,
            text: self.csv.clone(),
            cut: false,
        })
    }
    fn site_page(&mut self, call: &SitePage) -> Result<Value, String> {
        assert!(call.path.starts_with("/spreadsheets/u/0/create?"));
        if call.argument["create"] == true {
            self.created += 1;
            return Ok(
                json!({"url":"https://docs.google.com/spreadsheets/d/Abcdefghijklmnopqrstuvwxyz0123456789/edit#gid=0"}),
            );
        }
        self.writes += 1;
        self.csv = call.argument["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| {
                row.as_array()
                    .unwrap()
                    .iter()
                    .map(|cell| format!("\"{}\"", cell.as_str().unwrap().replace('"', "\"\"")))
                    .collect::<Vec<_>>()
                    .join(",")
            })
            .collect::<Vec<_>>()
            .join("\r\n");
        Err("Timed out after dispatch".into())
    }
}

fn replay(batch: Value, source: String) {
    let runtime = Runtime::start().unwrap();
    let mut port = Sheets::default();
    let mut research = crate::conduct::checkpoint::Research::default();
    let columns: Vec<String> = serde_json::from_value(batch["columns"].clone()).unwrap();
    for page in batch["pages"].as_array().unwrap() {
        research.observe(&columns, page["url"].as_str().unwrap().into(), page);
    }
    let script = Script {
        source,
        skills: vec!["google-sheets".into()],
        allowed: vec!["google-sheets".into()],
        ..Default::default()
    };
    let output = runtime.run(&script, &mut port, vec![batch]).unwrap();
    assert!(output.contains("\"verified\":true"), "{output}");
    assert_eq!((port.created, port.writes, port.reads), (1, 1, 3));
    let event = port
        .events
        .iter()
        .find(|e| e["phase"] == "sheets.verified")
        .unwrap();
    assert_eq!(event["rows"], 31);
    assert_eq!(event["missingCells"], json!(["B26", "C30"]));
    research.record(port.write.take().unwrap());
    assert!(research.has_gaps());
    assert!(research.names_gap("회사 24", "B26"));
    assert!(!research.names_gap("Permissions", "Access denied"));
    let summary = research.summary(true).unwrap();
    assert!(summary.contains("30행") && summary.contains("B26") && summary.contains("C30"));
    research.record(ResearchWrite::Started);
    assert!(research.summary(true).is_none());
    assert!(
        research
            .fallback(true)
            .unwrap()
            .contains("확인하지 못했습니다")
    );
}

#[test]
fn thirty_rows_with_two_gaps_rate_limit_and_lost_ack_use_one_paste() {
    let pages: Vec<_> = (0..30)
        .map(|i| {
            json!({"url":format!("https://example.org/{i}"),
        "values":[format!("회사 {i}"),if i==24{""}else{"2024"},if i==28{""}else{"Kim"},
            "Data tools",format!("https://example.org/{i}"),"AI"]})
        })
        .collect();
    replay(json!({"columns":["회사명","설립연도","창업자","제품 설명","공식 웹사이트","~제품 카테고리"],"pages":pages}),
        r#"return await googleSheets.create("Companies",sid.report({uniqueBy:"회사명",groupBy:"제품 카테고리"}),0)"#.into());
}

#[test]
fn failed_retry_and_other_schema_do_not_erase_evidence() {
    let rt = Runtime::start().unwrap();
    let mut port = Sheets::default();
    let mut script = Script {
        source: "return sid.report({count:2,uniqueBy:'name'})".into(),
        ..Default::default()
    };
    let batches = vec![
        json!({"columns":["name","year","site"],"pages":[{"url":"a","asked":"a","values":["A","","a.org"]}]}),
        json!({"columns":["name","year","site"],"pages":[{"url":"a","asked":"a","error":"timeout"},{"url":"b","asked":"b","error":"404"}]}),
        json!({"columns":["notes"],"pages":[{"url":"c","values":["note"]}]}),
        json!({"columns":["name","year","site"],"pages":[{"url":"a","asked":"a","values":["A","",""]}]}),
    ];
    assert_eq!(
        rt.run(&script, &mut port, batches).unwrap(),
        r#"[["name","year","site"],["A","","a.org"]]"#
    );
    script.source = "return sid.report({strict:true})".into();
    assert!(
        rt.run(&script, &mut port, vec![])
            .unwrap_err()
            .contains("Missing year")
    );
}
