//! The computer's clock, read in one place: `get_current_time`.
//!
//! Two things in the agent panel depend on knowing what time it is. The timer of a task reads it
//! when the task begins and when it ends, so that the panel can say how long it took; and the
//! agent has it as a tool of its own (`get-current-time`, the `getCurrentTime` of a tool list), so
//! that a request that depends on today's date or on the hour, a deadline, "tomorrow", "in two
//! hours", "how long did that take", is answered from the clock and not from a guess. Both read the
//! same clock the same way, so that what the panel shows and what the agent says agree.

use std::time::{Duration, Instant};

use serde_json::{Value, json};
use time::OffsetDateTime;

/// The id of the agent's tool that gives the time (its title is "Current time").
pub const TOOL_ID: &str = "get-current-time";

/// What the model is told of the tool, which is what makes it call it when it should and leave it
/// alone when it should not.
pub const TOOL_DESCRIPTION: &str = "getCurrentTime: reads the computer's clock and returns the current date, the time of day, the weekday, the UTC offset and time zone, the Unix time, and when this task began and how long it has been running. Takes no arguments (use {}). Call it before answering whenever the request depends on the present moment: today's date or the day of the week, what time it is, \"tomorrow\", \"next Friday\", \"in two hours\", a deadline or an age that must be worked out, a form that needs today's date, or how long something has taken. Do not guess the date or the time and do not take them from a page. Do not call it when the request does not depend on the present moment.";

/// One reading of the clock.
#[derive(Clone, Copy, Debug)]
pub struct CurrentTime {
    /// The date and time on the person's clock, with their UTC offset.
    pub local: OffsetDateTime,
    /// The same moment on the monotonic clock. Lengths of time are measured with it: it does not
    /// jump when the person, or the network, sets the clock.
    tick: Instant,
}

/// The offset of local time, read at startup before any thread starts: later it cannot be
/// read soundly, and `now_local` gives up.
static LOCAL_OFFSET: std::sync::OnceLock<time::UtcOffset> = std::sync::OnceLock::new();

pub fn set_local_offset(offset: time::UtcOffset) {
    let _ = LOCAL_OFFSET.set(offset);
}

pub fn local_now() -> time::OffsetDateTime {
    match LOCAL_OFFSET.get() {
        Some(offset) => time::OffsetDateTime::now_utc().to_offset(*offset),
        None => {
            time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc())
        }
    }
}

/// Reads the clock now.
pub fn get_current_time() -> CurrentTime {
    CurrentTime {
        local: local_now(),
        tick: Instant::now(),
    }
}

impl CurrentTime {
    /// How long after `earlier` this reading is; nothing when it is not after it.
    pub fn since(&self, earlier: &Self) -> Duration {
        self.tick.saturating_duration_since(earlier.tick)
    }

    /// The date and time as ISO 8601 with the offset, to the second: `2026-12-08T03:41:22+09:00`.
    pub fn iso8601(&self) -> String {
        format!("{}T{}{}", self.date(), self.clock(), self.offset())
    }

    /// `2026-12-08`.
    pub fn date(&self) -> String {
        let at = self.local;
        format!(
            "{:04}-{:02}-{:02}",
            at.year(),
            u8::from(at.month()),
            at.day()
        )
    }

    /// `03:41:22`.
    pub fn clock(&self) -> String {
        let at = self.local;
        format!("{:02}:{:02}:{:02}", at.hour(), at.minute(), at.second())
    }

    /// The offset from UTC as `+09:00`.
    pub fn offset(&self) -> String {
        let seconds = self.local.offset().whole_seconds();
        let sign = if seconds < 0 { '-' } else { '+' };
        let minutes = seconds.unsigned_abs() / 60;
        format!("{sign}{:02}:{:02}", minutes / 60, minutes % 60)
    }

    /// What the tool answers: the clock now, and the task's own length when its start is known.
    pub fn report(&self, task_began: Option<&Self>) -> Value {
        let mut report = json!({
            "iso8601": self.iso8601(),
            "date": self.date(),
            "time": self.clock(),
            "weekday": self.local.weekday().to_string(),
            "utcOffset": self.offset(),
            "unixSeconds": self.local.unix_timestamp(),
        });
        if let Some(zone) = time_zone() {
            report["timeZone"] = Value::String(zone);
        }
        if let Some(began) = task_began {
            report["taskStartedAt"] = Value::String(began.iso8601());
            report["taskElapsedSeconds"] = json!(self.since(began).as_secs());
        }
        report
    }
}

/// The answer of the `get-current-time` tool, as the text the model reads.
pub fn tool_answer(task_began: Option<&CurrentTime>) -> String {
    let report = get_current_time().report(task_began);
    serde_json::to_string_pretty(&report).unwrap_or_else(|_| report.to_string())
}

/// The name of the computer's time zone (`Asia/Seoul`), when it can be told: the zone files the
/// system points `/etc/localtime` to are named for it.
fn time_zone() -> Option<String> {
    #[cfg(unix)]
    {
        let target = std::fs::read_link("/etc/localtime").ok()?;
        let target = target.to_string_lossy();
        let (_, zone) = target.rsplit_once("zoneinfo/")?;
        (!zone.is_empty()).then(|| zone.to_owned())
    }
    #[cfg(not(unix))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::UtcOffset;

    /// The moment `unix` seconds after 1970, on a clock `hours` and `minutes` from UTC.
    fn local(unix: i64, hours: i8, minutes: i8) -> OffsetDateTime {
        OffsetDateTime::from_unix_timestamp(unix)
            .unwrap()
            .to_offset(UtcOffset::from_hms(hours, minutes, 0).unwrap())
    }

    fn at(local: OffsetDateTime) -> CurrentTime {
        CurrentTime {
            local,
            tick: Instant::now(),
        }
    }

    /// 2026-12-08 03:41:22 in Seoul, which is 2026-12-07 18:41:22 UTC.
    const SEOUL: i64 = 1_796_668_882;

    #[test]
    fn the_time_is_written_in_iso_8601_with_the_persons_offset() {
        let seoul = at(local(SEOUL, 9, 0));
        assert_eq!(seoul.iso8601(), "2026-12-08T03:41:22+09:00");
        assert_eq!(seoul.date(), "2026-12-08");
        assert_eq!(seoul.clock(), "03:41:22");
        // The same moment is the evening before, west of UTC, and an offset need not be whole hours.
        let west = at(local(SEOUL, -8, 0));
        assert_eq!(west.iso8601(), "2026-12-07T10:41:22-08:00");
        assert_eq!(west.offset(), "-08:00");
        assert_eq!(at(local(SEOUL, 5, 30)).offset(), "+05:30");
        assert_eq!(at(local(SEOUL, 0, 0)).offset(), "+00:00");
    }

    #[test]
    fn the_report_names_the_day_and_the_length_of_the_task() {
        let began = at(local(SEOUL - 82, 9, 0));
        let mut now = at(local(SEOUL, 9, 0));
        now.tick = began.tick + Duration::from_secs(82);
        let report = now.report(Some(&began));
        assert_eq!(report["weekday"], "Tuesday");
        assert_eq!(report["date"], "2026-12-08");
        assert_eq!(report["time"], "03:41:22");
        assert_eq!(report["unixSeconds"], SEOUL);
        assert_eq!(report["taskStartedAt"], "2026-12-08T03:40:00+09:00");
        assert_eq!(report["taskElapsedSeconds"], 82);
        // With no start known, the report says nothing of the task.
        let alone = now.report(None);
        assert!(alone.get("taskStartedAt").is_none());
        assert!(alone.get("taskElapsedSeconds").is_none());
    }

    #[test]
    fn a_length_of_time_never_runs_backwards() {
        let first = get_current_time();
        let second = get_current_time();
        // The later reading is not before the earlier one, and asking the other way gives nothing.
        assert_eq!(first.since(&second), Duration::ZERO);
        assert!(second.since(&first) < Duration::from_secs(5));
    }

    #[test]
    fn the_tool_answers_with_json_the_model_can_read() {
        let answer = tool_answer(None);
        let parsed: Value = serde_json::from_str(&answer).expect("the answer is JSON");
        assert!(
            parsed["iso8601"]
                .as_str()
                .is_some_and(|text| text.contains('T'))
        );
        assert!(
            parsed["unixSeconds"]
                .as_i64()
                .is_some_and(|seconds| seconds > 1_700_000_000)
        );
    }

    #[test]
    fn the_tool_tells_the_model_when_to_call_it() {
        assert!(TOOL_DESCRIPTION.starts_with("getCurrentTime"));
        assert!(TOOL_DESCRIPTION.contains("Do not guess the date"));
        assert!(TOOL_DESCRIPTION.contains("Do not call it when"));
    }
}
