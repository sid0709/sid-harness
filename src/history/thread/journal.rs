use super::*;

impl Item {
    /// The item with every text in it capped.
    pub fn capped(self) -> Item {
        match self {
            Item::Meta { thread, title } => Item::Meta { thread, title: cap(&title) },
            Item::User { via, text, files } => Item::User { via, text: cap(&text), files },
            Item::Summary { text, keep_from, covered, model } => Item::Summary { text: cap(&text), keep_from, covered, model },
            Item::Tool { name, conn, args, ok, mut digest } => {
                digest.what = cap(&digest.what);
                digest.lines = digest.lines.iter().map(|line| cap(line)).collect();
                for said in &mut digest.says {
                    said.text = cap(&said.text);
                }
                digest.refs = digest.refs.iter().map(|reference| cap(reference)).collect();
                let args = if args.to_string().len() > MAX_TEXT_BYTES { Value::String(cap(&args.to_string())) } else { args };
                Item::Tool { name, conn, args, ok, digest }
            }
            Item::Agent { route, by, status, text, page, quotes, assumed, stop, seconds, cost, carried } => Item::Agent {
                route,
                by,
                status,
                text: cap(&text),
                page,
                quotes: quotes.iter().map(|quote| cap(quote)).collect(),
                assumed: assumed.iter().map(|line| cap(line)).collect(),
                stop,
                seconds,
                cost,
                carried,
            },
        }
    }
}

impl Line {
    /// A line for an item, stamped `at`.
    pub fn new(run: &str, item: Item, at: SystemTime) -> Line {
        Line { v: VERSION, ts: crate::trace::rfc3339(at), run: run.to_string(), item: item.capped() }
    }

    /// The line as one line of JSON, without its newline.
    pub fn to_json(&self) -> String {
        let mut value = serde_json::to_value(&self.item).unwrap_or(Value::Null);
        if let Value::Object(map) = &mut value {
            map.insert("v".into(), json!(self.v));
            map.insert("ts".into(), json!(self.ts));
            if !self.run.is_empty() {
                map.insert("run".into(), json!(self.run));
            }
        }
        value.to_string()
    }

    /// Reads one line. It says why when it cannot, so that the reader can count what it skipped.
    pub fn from_json(text: &str) -> Result<Line, Skip> {
        let value: Value = serde_json::from_str(text.trim()).map_err(|_| Skip::NotJson)?;
        let object = value.as_object().ok_or(Skip::NotJson)?;
        let v = object.get("v").and_then(Value::as_u64).unwrap_or(0) as u32;
        if v > VERSION {
            return Err(Skip::Newer);
        }
        let item: Item = serde_json::from_value(value.clone()).map_err(|_| Skip::Unknown)?;
        Ok(Line {
            v,
            ts: object.get("ts").and_then(Value::as_str).unwrap_or("").to_string(),
            run: object.get("run").and_then(Value::as_str).unwrap_or("").to_string(),
            item,
        })
    }

    /// When it was written, in seconds since 1970.
    pub fn at(&self) -> Option<u64> {
        parse_rfc3339(&self.ts)
    }
}

/// The seconds since 1970 of an RFC 3339 stamp in UTC (`2026-10-26T14:03:09Z`, with or without a
/// fraction of a second).
pub fn parse_rfc3339(stamp: &str) -> Option<u64> {
    let number = |range: std::ops::Range<usize>| stamp.get(range)?.parse::<i64>().ok();
    if stamp.len() < 20 || stamp.get(4..5)? != "-" || stamp.get(7..8)? != "-" || stamp.get(10..11)? != "T" || !stamp.ends_with('Z') {
        return None;
    }
    let (year, month, day) = (number(0..4)?, number(5..7)?, number(8..10)?);
    let (hour, minute, second) = (number(11..13)?, number(14..16)?, number(17..19)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let days = days_from_civil(year, month as u32, day as u32);
    u64::try_from(days * 86_400 + hour * 3_600 + minute * 60 + second).ok()
}

/// The day count since 1970-01-01 of a date (H. Hinnant's days-from-civil).
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let yoe = year.rem_euclid(400);
    let mp = (month as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}
