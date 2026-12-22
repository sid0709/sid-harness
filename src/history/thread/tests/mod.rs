use super::*;

use std::time::{Duration, UNIX_EPOCH};

fn at(secs: u64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(secs)
}

fn user(text: &str) -> Item {
    Item::User { via: Via::Chat, text: text.to_string(), files: Vec::new() }
}

fn say(text: &str) -> Item {
    Item::User { via: Via::Say, text: text.to_string(), files: Vec::new() }
}

fn tool(name: &str, args: Value, what: &str, lines: &[&str]) -> Item {
    Item::Tool { name: name.into(), conn: "google/jane@example.test".into(), args, ok: true, digest: Digest { what: what.into(), lines: lines.iter().map(|l| l.to_string()).collect(), ..Default::default() } }
}

fn agent(route: &str, by: &str, text: &str) -> Item {
    Item::Agent { route: Some(route.into()), by: by.into(), status: "done".into(), text: text.into(), page: Page::default(), quotes: vec![], assumed: vec![], stop: None, seconds: 9.8, cost: 0.0004, carried: None }
}

/// A thread of these items, one a minute from a fixed time.
fn thread(items: Vec<Item>) -> Thread {
    let text: String = items.into_iter().enumerate().map(|(i, item)| Line::new("run-1", item, at(1_793_000_000 + 60 * i as u64)).to_json() + "\n").collect();
    Thread::parse("t1", &text)
}


mod journal;
mod summary;
