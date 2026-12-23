//! What is to be done side by side, as the run's model gives it out. It is read leniently: what can be put right is put
//! right, and an order that cannot be carried out is answered with why.

use serde_json::Value;

use crate::{browse::web_address, work::Workspace};

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Order {
    /// What the parts are together, in a few words.
    pub(super) title: String,
    /// What every part is to know.
    pub(super) together: String,
    /// What shows that a part is done.
    pub(super) done_when: String,
    /// What each part reports, by its names.
    pub(super) tell: Vec<String>,
    /// How many parts done are enough.
    pub(super) enough: usize,
    pub(super) parts: Vec<Part>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Part {
    /// What it is called: no two are alike.
    pub(super) title: String,
    pub(super) task: String,
    /// The page it starts on.
    pub(super) url: Option<String>,
}

/// The columns of a table of parts that are a part's own, by the names they go by. Any other is told to the part with its name.
const TITLE: &[&str] = &["title", "name", "part"];
const TASK: &[&str] = &["task"];
const URL: &[&str] = &["url", "address", "link"];

pub(super) fn read(arguments: &Value, files: &Workspace) -> Result<Order, String> {
    let mut parts: Vec<Part> = match arguments.get("parts") {
        Some(Value::Array(parts)) => parts.iter().map(part).collect(),
        _ => Vec::new(),
    };
    if let Some(name) = words(arguments, &["table"]) {
        parts.extend(from_table(&name, files)?);
    }
    parts.retain(|part| !(part.title.is_empty() && part.task.is_empty() && part.url.is_none()));
    match parts.len() {
        0 => return Err("the order names no part. Give \"parts\", a list with a title, a task and an url for each, or \"table\", the file that lists them.".into()),
        1 => return Err("one part alone needs no helper: do it yourself, in your own tab.".into()),
        _ => {}
    }
    name(&mut parts);
    let all = parts.len();
    let enough = arguments.get("enough").and_then(number).filter(|enough| *enough > 0).map_or(all, |enough| enough.min(all));
    Ok(Order {
        title: words(arguments, &["title", "name"]).unwrap_or_default(),
        together: words(arguments, &["together"]).unwrap_or_default(),
        done_when: words(arguments, &["done_when", "doneWhen"]).unwrap_or_default(),
        tell: reported(arguments.get("tell")),
        enough,
        parts,
    })
}

/// The first of these fields that says something.
fn words(value: &Value, names: &[&str]) -> Option<String> {
    names.iter().find_map(|name| match value.get(name)? {
        Value::String(words) => Some(words.trim().to_owned()).filter(|words| !words.is_empty()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    })
}

fn number(value: &Value) -> Option<usize> {
    match value {
        Value::Number(number) => number.as_u64().map(|number| number as usize),
        Value::String(words) => words.trim().parse().ok(),
        _ => None,
    }
}

/// One part of the list. One that is only words is its task, or the page it starts on.
fn part(value: &Value) -> Part {
    match value {
        Value::String(words) => match address(words) {
            Some(url) => part_at(String::new(), String::new(), Some(url)),
            None => part_at(String::new(), words.trim().to_owned(), None),
        },
        value => {
            let (title, task) = (words(value, TITLE).unwrap_or_default(), words(value, TASK).unwrap_or_default());
            placed(title, task, words(value, URL))
        }
    }
}

fn part_at(title: String, task: String, url: Option<String>) -> Part {
    Part { title, task, url }
}

/// The part, with its page when that is one. What is no address is left with its task, to find its way from.
fn placed(title: String, mut task: String, url: Option<String>) -> Part {
    let page = url.as_deref().and_then(address);
    if let (Some(url), None) = (&url, &page) {
        task = format!("{task}\nurl: {url}").trim().to_owned();
    }
    part_at(title, task, page)
}

/// A web address, with the start most people leave out put before it.
fn address(words: &str) -> Option<String> {
    let words = words.trim();
    if words.is_empty() || words.contains(char::is_whitespace) || words == crate::browse::BLANK {
        return None;
    }
    let bare = !words.contains("://") && words.split(['/', '?', '#']).next().is_some_and(|host| host.contains('.'));
    web_address(words).or_else(|| bare.then(|| web_address(&format!("https://{words}"))).flatten())
}

/// A part for each row of a file with a table, whose first row names the columns.
fn from_table(name: &str, files: &Workspace) -> Result<Vec<Part>, String> {
    let file = files.find(name).ok_or_else(|| format!("there is no file {name:?} to read the parts from."))?;
    let rows = files.rows(&file)?;
    let Some((names, rows)) = rows.split_first() else {
        return Err(format!("{} has no rows.", file.name));
    };
    let is = |at: usize, known: &[&str]| names.get(at).is_some_and(|name| known.iter().any(|known| name.trim().eq_ignore_ascii_case(known)));
    let column = |known: &[&str]| (0..names.len()).find(|at| is(*at, known));
    let (title, task, url) = (column(TITLE), column(TASK), column(URL));
    Ok(rows
        .iter()
        .map(|row| {
            let cell = |at: Option<usize>| at.and_then(|at| row.get(at)).map(|cell| cell.trim().to_owned()).unwrap_or_default();
            let others = names.iter().enumerate().filter(|(at, _)| ![title, task, url].contains(&Some(*at)));
            let told = others.map(|(at, name)| (name.trim(), cell(Some(at)))).filter(|(_, cell)| !cell.is_empty()).map(|(name, cell)| format!("{name}: {cell}"));
            let task: Vec<String> = std::iter::once(cell(task)).filter(|task| !task.is_empty()).chain(told).collect();
            placed(cell(title), task.join("\n"), Some(cell(url)).filter(|url| !url.is_empty()))
        })
        .collect())
}

/// Gives each part a title of its own: what it was called, else what its task begins with, else its page.
fn name(parts: &mut [Part]) {
    /// The most letters of a title that is made here.
    const MADE: usize = 60;
    let mut taken: Vec<String> = Vec::new();
    for part in parts {
        let given = [part.title.as_str(), part.task.lines().next().unwrap_or_default(), part.url.as_deref().unwrap_or_default()];
        let given = given.into_iter().map(str::trim).find(|words| !words.is_empty()).unwrap_or_default();
        let title = if part.title.is_empty() { crate::model::clip_text(given, MADE) } else { given.to_owned() };
        let free = |title: &String| !taken.contains(&title.to_lowercase());
        part.title = std::iter::once(title.clone()).chain((2..).map(|number| format!("{title} ({number})"))).find(free).expect("a number is always free");
        taken.push(part.title.to_lowercase());
        if part.task.is_empty() {
            part.task.clone_from(&part.title);
        }
    }
}

/// The names the parts report under: each on one line and once, with no colon in it, which ends a name in an answer.
fn reported(tell: Option<&Value>) -> Vec<String> {
    let given: Vec<String> = match tell {
        Some(Value::Array(names)) => names.iter().filter_map(|name| name.as_str().map(str::to_owned)).collect(),
        Some(Value::String(names)) => names.split([',', '\n']).map(str::to_owned).collect(),
        _ => Vec::new(),
    };
    let mut names: Vec<String> = Vec::new();
    for name in given {
        let name = name.split([':', '：', '\n']).next().unwrap_or_default().trim().to_owned();
        if !name.is_empty() && !names.iter().any(|known| known.to_lowercase() == name.to_lowercase()) {
            names.push(name);
        }
    }
    names
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{testing::Folder, work::Origin};

    fn nowhere(name: &str) -> (Folder, Workspace) {
        let folder = Folder::new(name);
        let files = Workspace::open(folder.path());
        (folder, files)
    }

    /// An order that names no file.
    fn order(arguments: Value) -> Result<Order, String> {
        read(&arguments, &Workspace::open("no such folder"))
    }

    #[test]
    fn an_order_is_read_as_it_was_meant() {
        let read = order(json!({
            "title": "Prices", "together": " Ask for the 1.7 l kettle. ", "done_when": "the shop's price is read", "tell": ["price", "open until", "Price", "note: any"], "enough": 2,
            "parts": [
                {"title": "North", "task": "Ask the north shop", "url": "https://north.example/kettles"},
                {"title": "North", "task": "Ask its other branch", "url": "north.example/branch?id=2"},
                {"title": "", "task": "Call the east shop\nand write down who answered", "url": null},
                {"title": "West", "url": "behind the station"},
                {"title": "Post", "url": "ask@shop.example"},
                "https://south.example/",
                "Look in the old catalogue",
                {}
            ]
        }))
        .unwrap();
        assert_eq!((read.title.as_str(), read.together.as_str(), read.done_when.as_str(), read.enough), ("Prices", "Ask for the 1.7 l kettle.", "the shop's price is read", 2));
        assert_eq!(read.tell, ["price", "open until", "note"]);
        let parts: Vec<(&str, &str, Option<&str>)> = read.parts.iter().map(|part| (part.title.as_str(), part.task.as_str(), part.url.as_deref())).collect();
        assert_eq!(
            parts,
            [
                ("North", "Ask the north shop", Some("https://north.example/kettles")),
                ("North (2)", "Ask its other branch", Some("https://north.example/branch?id=2")),
                ("Call the east shop", "Call the east shop\nand write down who answered", None),
                ("West", "url: behind the station", None),
                ("Post", "url: ask@shop.example", None),
                ("https://south.example/", "https://south.example/", Some("https://south.example/")),
                ("Look in the old catalogue", "Look in the old catalogue", None),
            ],
            "every part has a title of its own, a task, and a page only when that is one"
        );
    }

    /// Words with a page's name in them are what to do; a page is one word, and one that can be opened.
    #[test]
    fn only_an_address_is_a_page_to_begin_at() {
        for (words, page) in [
            ("https://north.example/a?b=c", Some("https://north.example/a?b=c")),
            (" north.example ", Some("https://north.example/")),
            ("north.example/rooms and book the first one", None),
            ("https://north.example/rooms and book the first one", None),
            ("ask@north.example", None),
            ("about:blank", None),
            ("ftp://north.example/file", None),
            ("Rooms", None),
            ("", None),
            (" ", None),
        ] {
            assert_eq!(address(words).as_deref(), page, "{words:?}");
        }
    }

    /// A title that is made here is short; one that was given stays as it is. A field that says nothing leaves the next name of it.
    #[test]
    fn a_part_is_called_what_it_was_called_and_else_what_it_begins_with() {
        let long = "Ask the shop at the corner of the long street whether it has the kettle, and what it costs there today";
        let read = order(json!({"parts": [{"title": long, "task": "Ask"}, {"title": " ", "name": "Corner", "task": long}, {"task": long}]})).unwrap();
        assert_eq!((read.parts[0].title.as_str(), read.parts[1].title.as_str()), (long, "Corner"));
        assert!(long.starts_with(read.parts[2].title.trim_end_matches('…')) && read.parts[2].title.chars().count() <= 61, "{:?}", read.parts[2].title);
        assert_eq!(read.parts[2].task, long);
    }

    #[test]
    fn all_parts_are_wanted_unless_fewer_are_enough() {
        let enough = |enough: Value| order(json!({"parts": ["One", "Two", "Three"], "enough": enough})).unwrap().enough;
        assert_eq!([enough(json!(null)), enough(json!(0)), enough(json!(9)), enough(json!("2")), enough(json!(1))], [3, 3, 3, 2, 1]);
        assert_eq!(order(json!({"parts": ["One", "Two"]})).unwrap().enough, 2);
    }

    #[test]
    fn an_order_that_cannot_be_carried_out_is_answered_with_why() {
        assert!(order(json!({})).unwrap_err().contains("names no part"));
        assert!(order(json!({"parts": [{"title": "Only one"}]})).unwrap_err().contains("do it yourself"));
        assert!(order(json!({"table": "shops.csv"})).unwrap_err().contains("no file \"shops.csv\""));
    }

    #[test]
    fn a_table_gives_a_part_for_each_row_with_all_that_the_row_says() {
        let (_folder, files) = nowhere("order-table");
        files.write("shops.csv", "Name,URL,City,Note\nNorth,north.example,Ulm,\"closed, Mondays\"\nEast,,Trier,\n,,,\n".as_bytes(), Origin::Made, "").unwrap();
        let read = read(&json!({"table": "shops", "tell": "price, phone"}), &files).unwrap();
        assert_eq!(read.tell, ["price", "phone"]);
        assert_eq!(
            read.parts,
            [
                Part { title: "North".into(), task: "City: Ulm\nNote: closed, Mondays".into(), url: Some("https://north.example/".into()) },
                Part { title: "East".into(), task: "City: Trier".into(), url: None },
            ],
            "an empty row is no part"
        );
        files.write("empty.csv", b"", Origin::Made, "").unwrap();
        assert!(super::read(&json!({"table": "empty.csv"}), &files).is_err());
    }
}
