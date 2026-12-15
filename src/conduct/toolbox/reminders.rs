//! The person's reminders as tools of a run (the app's docs/full-agent-harness.md §4.6): the reminders they keep, and
//! one to add, which the person is asked about first. A reminder is told to the person at its time and runs nothing.
//! The window answers from the profile (`sidebar/browser_data.rs` in the app), as it does the browser's own data.

use serde_json::Value;

use super::browser_data::DataAsk;
use crate::{resource::ResourceKind, tools::Tool};

pub(super) const REMINDERS: &str = "browser-reminders";
pub(super) const ADD_REMINDER: &str = "browser-reminder-add";

/// The days a weekly reminder may come on, Monday first.
const DAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];

/// A reminder to add, as the model gives it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReminderAsk {
    /// What the person is reminded of.
    pub text: String,
    /// `once`, `daily`, `weekdays` or `weekly`.
    pub repeat: String,
    /// `15:00`, on the person's clock.
    pub time: String,
    /// `2026-12-18`, for a reminder that comes once.
    pub date: String,
    /// The days of a weekly reminder: `mon` to `sun`.
    pub days: Vec<String>,
}

pub(super) fn catalog() -> Vec<Tool> {
    let tool = |id: &str, title: &str, description: &str| Tool {
        id: id.into(),
        title: title.into(),
        description: description.into(),
        kind: ResourceKind::App,
        reaches: Vec::new(),
    };
    vec![
        tool(
            REMINDERS,
            "Sid · reminders",
            "List the person's reminders: what each says, how often it comes and when next, and those that came and wait for \
             them. Takes no arguments ({}).",
        ),
        tool(
            ADD_REMINDER,
            "Sid · add a reminder",
            "Add a reminder for the person, which Sid tells them at its time (a notification, and on its Today) and which runs \
             nothing: {\"text\": \"what to remind of\", \"repeat\": \"once\" | \"daily\" | \"weekdays\" | \"weekly\", \"time\": \
             \"HH:MM\" on their clock, \"date\": \"YYYY-MM-DD\" for once, \"days\": [\"mon\", …] for weekly}. Read the current \
             time first, and put a day like \"Friday\" as its date. The person is asked first. Use it for \"remind me…\"; to \
             have the agent do something at a time, the person schedules a task in Settings.",
        ),
    ]
}

/// What the tool `id` asks, from the model's arguments; why not, when they do not make a reminder.
pub(super) fn request(id: &str, arguments: &Value) -> Result<DataAsk, String> {
    let text = |key: &str| arguments[key].as_str().unwrap_or_default().trim().to_owned();
    match id {
        REMINDERS => Ok(DataAsk::Reminders),
        ADD_REMINDER => {
            let ask = ReminderAsk {
                text: text("text"),
                repeat: text("repeat").to_lowercase(),
                time: text("time"),
                date: text("date"),
                days: arguments["days"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(|day| day.trim().to_lowercase())
                    .collect(),
            };
            check(&ask)?;
            Ok(DataAsk::AddReminder(ask))
        }
        _ => Err("The tool is unavailable in this run.".into()),
    }
}

/// Whether the arguments make a reminder; the window checks the time itself (one that has gone is refused there).
fn check(ask: &ReminderAsk) -> Result<(), String> {
    if ask.text.is_empty() {
        return Err("Say what to remind the person of, as {\"text\": \"…\"}.".into());
    }
    let (hour, minute) = ask.time.split_once(':').ok_or("Give the time as {\"time\": \"HH:MM\"}.")?;
    if !matches!((hour.parse::<u8>(), minute.parse::<u8>()), (Ok(hour), Ok(minute)) if hour < 24 && minute < 60) {
        return Err("Give the time as {\"time\": \"HH:MM\"}, on a 24-hour clock.".into());
    }
    match ask.repeat.as_str() {
        "once" if ask.date.splitn(3, '-').filter(|part| part.parse::<u32>().is_ok()).count() != 3 => {
            Err("A reminder that comes once needs its date, as {\"date\": \"YYYY-MM-DD\"}.".into())
        }
        "weekly" if ask.days.is_empty() || ask.days.iter().any(|day| !DAYS.contains(&day.as_str())) => {
            Err("A weekly reminder needs its days, as {\"days\": [\"mon\", \"thu\"]}.".into())
        }
        "once" | "daily" | "weekdays" | "weekly" => Ok(()),
        _ => Err("Say how often, as {\"repeat\": \"once\" | \"daily\" | \"weekdays\" | \"weekly\"}.".into()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_reminder_is_asked_with_what_when_and_how_often_and_a_wrong_one_says_why() {
        let once = request(ADD_REMINDER, &json!({"text": " Renew the passport ", "repeat": "Once", "time": "15:00", "date": "2026-12-18"}));
        assert_eq!(
            once,
            Ok(DataAsk::AddReminder(ReminderAsk {
                text: "Renew the passport".into(),
                repeat: "once".into(),
                time: "15:00".into(),
                date: "2026-12-18".into(),
                days: Vec::new(),
            }))
        );
        let weekly = request(ADD_REMINDER, &json!({"text": "Gym", "repeat": "weekly", "time": "7:30", "days": ["Mon", "thu"]}));
        assert!(matches!(&weekly, Ok(DataAsk::AddReminder(ask)) if ask.days == ["mon", "thu"]), "{weekly:?}");
        assert_eq!(request(REMINDERS, &json!({})), Ok(DataAsk::Reminders));
        for (wrong, says) in [
            (json!({"repeat": "daily", "time": "08:00"}), "what to remind"),
            (json!({"text": "Tea", "repeat": "daily", "time": "25:00"}), "24-hour"),
            (json!({"text": "Tea", "repeat": "once", "time": "08:00"}), "its date"),
            (json!({"text": "Tea", "repeat": "weekly", "time": "08:00", "days": ["someday"]}), "its days"),
            (json!({"text": "Tea", "repeat": "hourly", "time": "08:00"}), "how often"),
        ] {
            let error = request(ADD_REMINDER, &wrong).unwrap_err();
            assert!(error.contains(says), "{error}");
        }
        assert_eq!(catalog().len(), 2);
    }
}
