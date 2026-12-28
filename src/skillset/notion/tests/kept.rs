//! A Notion that keeps what it is sent: its records by table and id, and each operation of a change done to them as the site
//! does, all of a change or none. It refuses what the site refuses (what a block holds set by its own path, 2026-12-28).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use serde_json::{Map, Value, json};

use super::{ORIGIN, SPACE, USER, record};
use crate::repl::{FetchCall, FetchReply};
use crate::skillset::testing::FakeSite;

pub(super) const VIEW_OF_SPACE: &str = "99999999-9999-4999-8999-999999999991";
pub(super) const OTHER_SPACE: &str = "22222222-2222-4222-8222-222222222223";

/// How the next change is answered.
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) enum Answer {
    #[default]
    Done,
    /// Done, and the answer never came.
    DoneAndLost,
    /// Not done, and no answer came.
    Lost,
}

#[derive(Default)]
pub(super) struct Kept {
    pub(super) records: BTreeMap<(String, String), Value>,
    pub(super) changes: Vec<Vec<Value>>,
    pub(super) answer: Answer,
    /// Whether the person has a second workspace, which holds nothing.
    pub(super) two_spaces: bool,
}

pub(super) type Notion = Arc<Mutex<Kept>>;

pub(super) fn notion() -> Notion {
    let mut kept = Kept::default();
    kept.records.insert(("space_view".into(), VIEW_OF_SPACE.into()), json!({"id": VIEW_OF_SPACE, "space_id": SPACE, "private_pages": []}));
    Arc::new(Mutex::new(kept))
}

pub(super) fn site(notion: &Notion) -> FakeSite {
    let notion = notion.clone();
    FakeSite::new().with(move |call| {
        let path = call.url.strip_prefix(ORIGIN)?.strip_prefix("/api/v3/")?.to_string();
        let mut kept = notion.lock().unwrap();
        let (status, answer) = kept.answered(&path, call);
        (status != 0).then(|| FetchReply { status, text: answer.to_string(), cut: false })
    })
}

impl Kept {
    /// The records of a table that `wanted` takes, as the site sends them.
    fn some(&self, table: &str, wanted: impl Fn(&str, &Value) -> bool) -> Value {
        Value::Object(self.records.iter().filter(|((of, id), value)| of == table && wanted(id, value)).map(|((_, id), value)| (id.clone(), record(value.clone()))).collect())
    }

    fn within(&self, page: &str, id: &str) -> bool {
        let mut at = id.to_string();
        for _ in 0..12 {
            if at == page {
                return true;
            }
            let Some(parent) = self.records.get(&("block".to_string(), at)).and_then(|b| b["parent_id"].as_str()) else { return false };
            at = parent.to_string();
        }
        false
    }

    fn answered(&mut self, path: &str, call: &FetchCall) -> (u16, Value) {
        let body: Value = serde_json::from_str(&call.body).unwrap();
        let answer = match path {
            "getSpaces" => {
                let space = |id: &str, name: &str| json!({"spaceId": id, "value": {"value": {"id": id, "name": name, "plan_type": "team"}, "role": "editor"}});
                let mut spaces = Map::new();
                if self.two_spaces {
                    spaces.insert(OTHER_SPACE.into(), space(OTHER_SPACE, "Another"));
                }
                spaces.insert(SPACE.into(), space(SPACE, "Acme"));
                json!({USER: {
                    "notion_user": {USER: record(json!({"id": USER, "email": "ana@example.com", "name": "Ana"}))},
                    "user_settings": {USER: record(json!({"settings": {"time_zone": "America/Chicago"}}))},
                    "space_view": self.some("space_view", |_, _| true),
                    "space": spaces,
                }})
            }
            "loadPageChunk" => {
                let page = body["pageId"].as_str().unwrap();
                let person = json!({USER: record(json!({"id": USER, "name": "Ana"}))});
                json!({"cursor": {"stack": []}, "recordMap": {"block": self.some("block", |id, _| self.within(page, id)), "discussion": self.some("discussion", |_, _| true), "comment": self.some("comment", |_, _| true), "notion_user": person}})
            }
            "syncRecordValues" => {
                let mut map = Map::new();
                for ask in body["requests"].as_array().unwrap() {
                    let (table, id) = (ask["pointer"]["table"].as_str().unwrap(), ask["pointer"]["id"].as_str().unwrap());
                    if let Some(value) = self.records.get(&(table.to_string(), id.to_string())) {
                        // Asked for in a workspace that does not hold it, a record comes all the same, with no more in it than that (2026-12-28).
                        let shown = if ask["pointer"]["spaceId"] == SPACE { record(value.clone()) } else { json!({"spaceId": ask["pointer"]["spaceId"], "value": {"role": "none"}}) };
                        map.entry(table).or_insert_with(|| json!({}))[id] = shown;
                    }
                }
                json!({"recordMap": map})
            }
            "queryCollection" => {
                let id = body["collection"]["id"].as_str().unwrap();
                let rows = self.some("block", |_, b| b["parent_id"] == id && b["alive"] != false);
                let ids: Vec<&String> = rows.as_object().unwrap().keys().collect();
                json!({"result": {"reducerResults": {"collection_group_results": {"blockIds": ids}}}, "recordMap": {"block": rows, "collection": self.some("collection", |of, _| of == id)}})
            }
            "search" => {
                let words = body["query"].as_str().unwrap();
                let found = self.some("block", |_, b| b["type"] == "page" && body["spaceId"] == SPACE && (b["alive"] == false) == (body["filters"]["isDeletedOnly"] == true) && b["properties"]["title"][0][0].as_str().is_some_and(|title| title.contains(words)));
                let results: Vec<Value> = found.as_object().unwrap().keys().map(|id| json!({"id": id, "score": 1.0})).collect();
                json!({"results": results, "recordMap": {"block": found}})
            }
            "saveTransactions" => {
                let operations = body["transactions"][0]["operations"].as_array().unwrap().clone();
                let answer = std::mem::take(&mut self.answer);
                if answer != Answer::Lost {
                    let before = self.records.clone();
                    if let Some(why) = operations.iter().find_map(|operation| self.done(operation).err()) {
                        self.records = before;
                        return (400, json!({"name": "ValidationError", "clientData": {"rollbackRecordMap": "x".repeat(400)}, "debugMessage": why}));
                    }
                    self.changes.push(operations);
                }
                return if answer == Answer::Done { (200, json!({})) } else { (0, Value::Null) };
            }
            other => panic!("no such call: {other}"),
        };
        (200, answer)
    }

    fn done(&mut self, operation: &Value) -> Result<(), String> {
        let (table, id) = (operation["pointer"]["table"].as_str().unwrap(), operation["pointer"]["id"].as_str().unwrap());
        let path: Vec<&str> = operation["path"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
        let args = &operation["args"];
        let held = self.records.entry((table.to_string(), id.to_string())).or_insert_with(|| json!({}));
        let merge = |into: &mut Value, more: &Value| more.as_object().unwrap().iter().for_each(|(name, value)| into[name] = value.clone());
        match (operation["command"].as_str().unwrap(), path.as_slice()) {
            ("set", []) => *held = args.clone(),
            ("update", []) => merge(held, args),
            ("set", ["name"]) => held["name"] = args.clone(),
            ("updateBlockPropertyValue", ["properties"]) => merge(&mut held["properties"], &args["primitiveOp"]["args"]),
            ("updateCollectionPropertySchema", ["schema", column]) => held["schema"][*column] = args["primitiveOp"]["args"].clone(),
            ("listAfter" | "listBefore" | "listRemove", [list]) => {
                let mut ids: Vec<Value> = held[*list].as_array().cloned().unwrap_or_default();
                ids.retain(|known| *known != args["id"]);
                let place = |beside: &Value| ids.iter().position(|known| known == beside);
                let at = match operation["command"].as_str().unwrap() {
                    "listRemove" => None,
                    "listAfter" => Some(place(&args["after"]).map_or(ids.len(), |at| at + 1)),
                    _ => Some(place(&args["before"]).unwrap_or(0)),
                };
                if let Some(at) = at {
                    ids.insert(at, args["id"].clone());
                }
                held[*list] = json!(ids);
            }
            ("set" | "update", ["properties", ..]) => return Err("Block property value updates must use high-level property operations.".into()),
            ("set", ["schema", ..]) => return Err("Collection schema updates must use high-level schema operations.".into()),
            (command, path) => return Err(format!("no such operation: {command} {path:?}")),
        }
        Ok(())
    }
}
