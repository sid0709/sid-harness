//! What came of the parts: what each reported, all of it as a table among the chat's files, and what the run's model is told.

use std::time::Duration;

use super::order::Order;
use crate::{mission::PieceState, model::clip_text, work::Workspace};

/// How one part ended.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Came {
    pub(super) state: PieceState,
    /// Its last words, or what stopped it.
    pub(super) said: String,
    /// What the check of a part that says it is done could not confirm.
    pub(super) unsure: Vec<String>,
    /// The address it ended on.
    pub(super) page: String,
    /// The files it kept.
    pub(super) files: Vec<String>,
}

/// The most rows, and the most letters of a cell and of a reason, that the answer shows: the file has everything.
const ROWS: usize = 200;
const CELL: usize = 160;
const WHY: usize = 500;

/// What came of the parts, for the model that gave them out, and the name of the file that has it all.
pub(super) fn told(order: &Order, came: &[Came], took: Duration, files: &Workspace) -> String {
    let all: Vec<Vec<String>> = came.iter().map(|came| fields(&came.said, &order.tell)).collect();
    let kept = files.add_table(&format!("{}.csv", named(&order.title)), &whole(order, came, &all), "what came of each part, with all it said");
    let mut said = format!("{} It took {}.\n\n", counted(came), lasted(took));
    said.push_str(&shown(order, came, &all));
    said.push_str(&reasons(order, came));
    match kept {
        Ok(file) => said.push_str(&format!("\nAll that each said, with the page it ended on and its files, is in {:?}.", file.name)),
        Err(why) => said.push_str(&format!("\nThe table of all this could not be kept as a file: {why}")),
    }
    if came.iter().any(|came| came.state == PieceState::NeedsPerson) {
        said.push_str(" The tabs of those that need the person are left open for them.");
    }
    said
}

/// How the parts stand, in numbers.
fn counted(came: &[Came]) -> String {
    let count = |state: PieceState| came.iter().filter(|came| came.state == state).count();
    let done = count(PieceState::Done);
    let mut said = vec![format!("Of {} parts, {done} {} done", came.len(), if done == 1 { "is" } else { "are" })];
    let unsure = came.iter().filter(|came| came.state == PieceState::Done && !came.unsure.is_empty()).count();
    if unsure > 0 {
        said.push(format!("{unsure} of these with something that could not be confirmed"));
    }
    let others = [
        (PieceState::NeedsPerson, "needs the person", "need the person"),
        (PieceState::Failed, "was not done", "were not done"),
        (PieceState::Left, "was left, not begun or not finished", "were left, not begun or not finished"),
    ];
    for (state, one, more) in others {
        match count(state) {
            0 => {}
            1 => said.push(format!("1 {one}")),
            count => said.push(format!("{count} {more}")),
        }
    }
    format!("{}.", said.join(", "))
}

fn lasted(took: Duration) -> String {
    match took.as_secs() {
        seconds @ 0..100 => format!("{seconds} seconds"),
        seconds => format!("{} minutes", (seconds + 30) / 60),
    }
}

/// The result of a part, in a word or two.
fn result(came: &Came) -> &'static str {
    match came.state {
        PieceState::Done if came.unsure.is_empty() => "done",
        PieceState::Done => "done, not all of it confirmed",
        PieceState::NeedsPerson => "needs the person",
        PieceState::Failed => "not done",
        PieceState::Waiting | PieceState::Working | PieceState::Left => "left",
    }
}

/// The table of the answer: short, since the model reads it again at every step that follows.
fn shown(order: &Order, came: &[Came], all: &[Vec<String>]) -> String {
    let plain = |cell: &str| {
        let line = cell.split_whitespace().collect::<Vec<_>>().join(" ").replace('|', "/");
        let clipped = clip_text(&line, CELL);
        if clipped.len() < line.len() { format!("{}…", clipped.trim_end()) } else { clipped }
    };
    let line = |cells: Vec<String>| format!("| {} |\n", cells.join(" | "));
    let mut names = vec!["part".to_owned(), "result".to_owned()];
    names.extend(order.tell.iter().cloned());
    if order.tell.is_empty() {
        names.push("said".to_owned());
    }
    names.push("files".to_owned());
    let mut table = line(names);
    for ((part, came), fields) in order.parts.iter().zip(came).zip(all).take(ROWS) {
        let mut cells = vec![plain(&part.title), result(came).to_owned()];
        cells.extend(fields.iter().map(|field| plain(field)));
        if order.tell.is_empty() {
            cells.push(plain(&came.said));
        }
        cells.push(plain(&came.files.join(", ")));
        table.push_str(&line(cells));
    }
    if came.len() > ROWS {
        table.push_str(&format!("({} more are in the file.)\n", came.len() - ROWS));
    }
    table
}

/// Why those that were not done were not, and what could not be confirmed of those that were.
fn reasons(order: &Order, came: &[Came]) -> String {
    let mut said = String::new();
    let mut more = 0;
    for (part, came) in order.parts.iter().zip(came) {
        let why = match came.state {
            PieceState::Done if came.unsure.is_empty() => continue,
            PieceState::Done => format!("done, and this could not be confirmed: {}", came.unsure.join("; ")),
            PieceState::Left => continue,
            // Without fields of its own, the table shows how a part ended already.
            _ => came.said.trim().to_owned(),
        };
        if said.matches('\n').count() >= ROWS {
            more += 1;
            continue;
        }
        said.push_str(&format!("- {}: {}\n", part.title, clip_text(&why.split_whitespace().collect::<Vec<_>>().join(" "), WHY)));
    }
    if more > 0 {
        said.push_str(&format!("({more} more are in the file.)\n"));
    }
    if said.is_empty() { said } else { format!("\nWhat stood in the way, or stays open:\n{said}") }
}

/// Everything, as the file has it.
fn whole(order: &Order, came: &[Came], all: &[Vec<String>]) -> Vec<Vec<String>> {
    let mut names = vec!["part".to_owned(), "result".to_owned()];
    names.extend(order.tell.iter().cloned());
    names.extend(["page", "files", "not confirmed", "said"].map(str::to_owned));
    let mut rows = vec![names];
    for ((part, came), fields) in order.parts.iter().zip(came).zip(all) {
        let mut row = vec![part.title.clone(), result(came).to_owned()];
        row.extend(fields.iter().cloned());
        row.extend([came.page.clone(), came.files.join("\n"), came.unsure.join("\n"), came.said.trim().to_owned()]);
        rows.push(row);
    }
    rows
}

/// The name of the file: the title of the whole, without what a name of a file may not hold.
fn named(title: &str) -> String {
    let name: String = title.replace(['/', '\\', ':', '\n'], "-").chars().take(60).collect();
    let name = name.trim().trim_start_matches('.').trim_end_matches(['.', ' ']);
    if name.is_empty() { "What came of the parts".to_owned() } else { name.to_owned() }
}

/// What an answer says under each of `names`: the rest of the last line that begins with the name and a colon, or the lines
/// that follow it up to the next name when that line says no more. "-" says that there is nothing.
fn fields(said: &str, names: &[String]) -> Vec<String> {
    let lines: Vec<(Option<usize>, &str)> = said.lines().map(|line| begins(line, names)).collect();
    (0..names.len())
        .map(|name| {
            let Some(at) = lines.iter().rposition(|(begins, _)| *begins == Some(name)) else { return String::new() };
            let mut value = lines[at].1.to_owned();
            if value.is_empty() {
                let more: Vec<&str> = lines[at + 1..].iter().take_while(|(begins, line)| begins.is_none() && !line.trim().is_empty()).map(|(_, line)| line.trim()).collect();
                value = more.join("\n");
            }
            if matches!(value.as_str(), "-" | "–" | "—" | "...") { String::new() } else { value }
        })
        .collect()
}

/// Which of `names` a line begins with, and what it says under it. A name may stand in a list, or be written bold.
fn begins<'a>(line: &'a str, names: &[String]) -> (Option<usize>, &'a str) {
    let marks: &[char] = &['*', '_', '`', '"', ' '];
    let bare = line.trim().trim_start_matches(['-', '•', '#', '>']).trim_start_matches(marks);
    if let Some((before, after)) = bare.split_once([':', '：'])
        && let Some(name) = names.iter().position(|name| name.to_lowercase() == before.trim_end_matches(marks).to_lowercase())
    {
        return (Some(name), after.trim_start_matches(marks).trim_end_matches(marks));
    }
    (None, line)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{conduct::workers::order::Part, testing::Folder};

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn what_a_part_reports_is_read_by_its_names() {
        let told = "I asked them. Price: they would not say at first.\n\n- **Price:** 29 € \nOpen until： 18:00\nNOTE:\nClosed on Mondays\nand holidays\n\nphone: -\nPrice list: on paper";
        assert_eq!(fields(told, &names(&["price", "open until", "note", "phone", "email"])), ["29 €", "18:00", "Closed on Mondays\nand holidays", "", ""]);
        // The last line of a name is the one that counts: the first may be of the tale before it.
        assert_eq!(fields("price: ask\nprice: 31", &names(&["price"])), ["31"]);
        // The lines of one name end where the next begins, and a name is the same in any letters.
        assert_eq!(fields("Note:\nClosed on Mondays\nPRICE: 31\nand no more", &names(&["note", "Price"])), ["Closed on Mondays", "31"]);
    }

    fn part(title: &str) -> Part {
        Part { title: title.into(), ..Part::default() }
    }

    #[test]
    fn the_answer_counts_what_came_and_the_file_has_all_of_it() {
        let folder = Folder::new("table");
        let files = Workspace::open(folder.path());
        let order = Order { title: "Kettle prices: May/June".into(), tell: names(&["price"]), parts: vec![part("North"), part("East"), part("South"), part("West"), part("Old"), part("New")], ..Order::default() };
        let came = [
            Came { state: PieceState::Done, said: "It is there.\nprice: 29 | 31".into(), page: "https://north.example/".into(), files: vec!["North/price.png".into()], ..Came::default() },
            Came { state: PieceState::Done, said: "price: 30".into(), unsure: vec!["the price is of today".into()], ..Came::default() },
            Came { state: PieceState::NeedsPerson, said: "The site asks for\na code sent to a phone.\nprice: -".into(), ..Came::default() },
            Came { state: PieceState::Failed, said: "The shop is closed.".into(), ..Came::default() },
            Came { state: PieceState::Left, ..Came::default() },
            Came { state: PieceState::Left, ..Came::default() },
        ];
        let told = told(&order, &came, Duration::from_secs(400), &files);
        assert!(told.starts_with("Of 6 parts, 2 are done, 1 of these with something that could not be confirmed, 1 needs the person, 1 was not done, 2 were left, not begun or not finished. It took 7 minutes."), "{told}");
        assert!(told.contains("| part | result | price | files |\n| North | done | 29 / 31 | North/price.png |\n| East | done, not all of it confirmed | 30 |  |\n| South | needs the person |  |  |"), "{told}");
        assert!(told.contains("- East: done, and this could not be confirmed: the price is of today\n- South: The site asks for a code sent to a phone. price: -\n- West: The shop is closed.\n"), "{told}");
        assert!(!told.contains("- Old:") && !told.contains("- North:"), "one left has no reason of its own, nor has one that is done: {told}");
        assert!(told.ends_with("is in \"Kettle prices- May-June.csv\". The tabs of those that need the person are left open for them."), "{told}");
        let rows = files.rows(&files.find("Kettle prices- May-June.csv").unwrap()).unwrap();
        assert_eq!(rows[0], ["part", "result", "price", "page", "files", "not confirmed", "said"]);
        assert_eq!(rows[1], ["North", "done", "29 | 31", "https://north.example/", "North/price.png", "", "It is there.\nprice: 29 | 31"]);
        assert_eq!(rows.len(), 7);
        // A second table of the same title is another file.
        assert!(super::told(&order, &came, Duration::from_secs(5), &files).contains("It took 5 seconds.") && files.files().len() == 2);
    }

    #[test]
    fn parts_that_report_under_no_names_are_told_in_their_own_words() {
        let folder = Folder::new("table-words");
        let files = Workspace::open(folder.path());
        let order = Order { parts: vec![part("North"), part("East")], ..Order::default() };
        let long = "word ".repeat(100);
        let came = [Came { state: PieceState::Done, said: long.clone(), ..Came::default() }, Came { state: PieceState::Done, said: "Short.".into(), ..Came::default() }];
        let told = told(&order, &came, Duration::ZERO, &files);
        assert!(told.contains("| part | result | said | files |") && told.contains("| East | done | Short. |  |") && told.contains("word word…"), "{told}");
        assert!(told.len() < 900 && !told.contains("stood in the way"), "{told}");
        let rows = files.rows(&files.find("What came of the parts.csv").unwrap()).unwrap();
        assert_eq!(rows[1].last().unwrap(), long.trim(), "the file has every word");
    }

    #[test]
    fn a_long_list_is_shown_in_part_and_kept_whole() {
        let folder = Folder::new("table-long");
        let files = Workspace::open(folder.path());
        let order = Order { title: "All".into(), parts: (0..450).map(|number| part(&format!("Shop {number}"))).collect(), ..Order::default() };
        let came = vec![Came { state: PieceState::Failed, said: "Closed.".into(), ..Came::default() }; 450];
        let told = told(&order, &came, Duration::ZERO, &files);
        assert!(told.contains("Of 450 parts, 0 are done, 450 were not done."));
        assert_eq!(told.matches("(250 more are in the file.)\n").count(), 2, "of the table, and of the reasons");
        assert!(told.contains("| Shop 199 |") && !told.contains("| Shop 200 |") && !told.contains("- Shop 200:"));
        assert_eq!(files.rows(&files.find("All.csv").unwrap()).unwrap().len(), 451);
    }
}
