//! The person's own browser data as tools of a run: the pages they visited (the history, with the
//! day and time of each visit), their bookmarks, and a bookmark to add. The window answers from the
//! profile (`sidebar/browser_data.rs`). A window that keeps nothing (private, guest) has none.

use serde_json::Value;

use crate::{resource::ResourceKind, tools::Tool};

/// What a run's tool asks of the browser's own data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DataAsk {
    /// The visits whose title or address hold all these words (the latest when there are none),
    /// the newest first.
    History(String),
    /// The bookmarks whose title, address or folder hold all these words (all when none).
    Bookmarks(String),
    /// Bookmarks a web page.
    AddBookmark { title: String, url: String },
    /// The person's reminders (`reminders.rs`): what each says, when it comes next, and those that came.
    Reminders,
    /// Adds a reminder, which is told to the person at its time and runs nothing.
    AddReminder(super::reminders::ReminderAsk),
}

pub(super) const HISTORY: &str = "browser-history";
pub(super) const BOOKMARKS: &str = "browser-bookmarks";
pub(super) const ADD_BOOKMARK: &str = "browser-bookmark-add";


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
            HISTORY,
            "Browser · history",
            "The pages the person visited in this browser, the newest first, up to 60, each with its title, its address and when: \
             {\"words\": \"words of the title or the address\"}. Empty words give the latest.",
        ),
        tool(
            BOOKMARKS,
            "Browser · bookmarks",
            "The person's bookmarks, each with its title, its address and its folder: {\"words\": \"words of any of them\"}. Empty words \
             list them all (up to 200).",
        ),
        tool(
            ADD_BOOKMARK,
            "Browser · add a bookmark",
            "Bookmark a page for the person, who is asked first: {\"url\": \"its https:// address\", \"title\": \"its name\"}.",
        ),
    ]
}

/// What the tool `id` asks, from the model's arguments.
pub(super) fn request(id: &str, arguments: &Value) -> Result<DataAsk, String> {
    let text = |key: &str| {
        arguments[key]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_owned()
    };
    match id {
        HISTORY => Ok(DataAsk::History(text("words"))),
        BOOKMARKS => Ok(DataAsk::Bookmarks(text("words"))),
        ADD_BOOKMARK => {
            let url = text("url");
            if url.is_empty() {
                return Err("Give the page's address as {\"url\": \"https://...\"}.".into());
            }
            Ok(DataAsk::AddBookmark {
                title: text("title"),
                url,
            })
        }
        _ => Err("The tool is unavailable in this run.".into()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_arguments_say_what_is_asked_and_an_address_is_needed_to_bookmark() {
        assert_eq!(
            request(HISTORY, &json!({"words": " kettle  "})),
            Ok(DataAsk::History("kettle".into()))
        );
        assert_eq!(
            request(BOOKMARKS, &json!({})),
            Ok(DataAsk::Bookmarks(String::new()))
        );
        assert_eq!(
            request(
                ADD_BOOKMARK,
                &json!({"url": "https://example.com/", "title": "Example"})
            ),
            Ok(DataAsk::AddBookmark {
                title: "Example".into(),
                url: "https://example.com/".into()
            })
        );
        assert!(request(ADD_BOOKMARK, &json!({"title": "No address"})).is_err());
        assert!(request("other", &json!({})).is_err());
        assert_eq!(catalog().len(), 3);
    }
}
