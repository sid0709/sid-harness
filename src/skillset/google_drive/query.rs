//! A search in the words Drive's own search box takes (`type:pdf owner:me "an exact phrase"`), as the query Drive's service
//! takes (`mimeType = 'application/pdf' and 'me' in owners and …`): the box is read by Drive's page alone. A script that writes
//! such a query itself, in the words of either version of Drive's documented interface, has it asked as it stands.

use time::{Date, Duration, Month};

/// What is asked of Drive's service: the query; whether it looks for words, whose results come by how well they fit and take no
/// other order; whether it looks into the bin; and whether it goes by `after:` or `before:`, which are about a file's last change.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Asked {
    pub(super) query: String,
    pub(super) words: bool,
    pub(super) bin: bool,
    pub(super) changed: bool,
}

/// The files that count as a kind, by the start or the whole of their type. A kind takes the office files that are the same
/// thing, as Drive's own filter does.
const KINDS: [(&[&str], &[&str]); 12] = [
    (&["document", "documents", "doc", "docs"], &["application/vnd.google-apps.document", "application/vnd.openxmlformats-officedocument.wordprocessingml.document", "application/msword"]),
    (&["spreadsheet", "spreadsheets", "sheet", "sheets"], &["application/vnd.google-apps.spreadsheet", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet", "application/vnd.ms-excel"]),
    (&["presentation", "presentations", "slide", "slides"], &["application/vnd.google-apps.presentation", "application/vnd.openxmlformats-officedocument.presentationml.presentation", "application/vnd.ms-powerpoint"]),
    (&["form", "forms"], &["application/vnd.google-apps.form"]),
    (&["folder", "folders"], &["application/vnd.google-apps.folder"]),
    (&["drawing", "drawings"], &["application/vnd.google-apps.drawing"]),
    (&["pdf", "pdfs"], &["application/pdf"]),
    (&["image", "images", "photo", "photos"], &["image/"]),
    (&["video", "videos"], &["video/"]),
    (&["audio"], &["audio/"]),
    (&["text"], &["text/"]),
    (&["archive", "archives", "zip"], &["application/zip", "application/x-7z-compressed", "application/x-rar-compressed", "application/gzip"]),
];

/// A word of the search box: what stands before its colon, if anything, what it says, whether it is quoted, and whether a
/// minus stands before it.
struct Word {
    operator: Option<String>,
    value: String,
    quoted: bool,
    not: bool,
}

/// The query for what `box_words` says, its days those of the clock `offset` from UTC (`-06:00`).
pub(super) fn asked(box_words: &str, offset: &str) -> Result<Asked, String> {
    if let Some(asked) = written_as_query(box_words) {
        return Ok(asked);
    }
    let mut parts = Vec::new();
    let (mut words, mut bin, mut changed) = (false, false, false);
    let begins = |day: Date| text(&format!("{}-{:02}-{:02}T00:00:00{offset}", day.year(), u8::from(day.month()), day.day()));
    for word in split(box_words) {
        let value = word.value.as_str();
        let part = match word.operator.as_deref() {
            Some("type" | "mimetype" | "kind") => kind(value)?,
            Some("owner" | "from" | "creator") => format!("{} in owners", person(value)?),
            Some("to") => {
                let to = person(value)?;
                format!("({to} in writers or {to} in readers)")
            }
            Some("title" | "name") => format!("title contains {}", text(value)),
            Some(side @ ("before" | "after")) => {
                changed = true;
                let sign = if side == "before" { "<" } else { ">=" };
                format!("modifiedDate {sign} {}", begins(days(value)?.0))
            }
            Some("created" | "createdtime" | "createddate" | "made") => within(MADE, value, &begins)?,
            Some("modified" | "modifiedtime" | "modifieddate" | "changed" | "edited") => within("modifiedDate", value, &begins)?,
            Some("opened" | "viewed" | "viewedbymetime") => within("lastViewedByMeDate", value, &begins)?,
            Some("is") => match value.to_lowercase().as_str() {
                "starred" => "starred = true".into(),
                "shared" => "sharedWithMe = true".into(),
                "trashed" => {
                    bin = true;
                    continue;
                }
                _ => return Err(format!("is:{value} is not known here: use is:starred, is:shared or is:trashed")),
            },
            // An operator of no name here is what the person looks for: "meeting:notes", an address.
            other => {
                words = true;
                let whole = other.map_or_else(|| value.to_string(), |name| format!("{name}:{value}"));
                format!("fullText contains {}", text(&if word.quoted { format!("\"{whole}\"") } else { whole }))
            }
        };
        parts.push(if word.not { format!("not {part}") } else { part });
    }
    parts.push(format!("trashed = {bin}"));
    Ok(Asked { query: parts.join(" and "), words, bin, changed })
}

/// A time of the file's in a day, a month, a year or a range of them (`2026-12`, `2026-12-01..2026-12-24`), or on one side of one
/// (`>=2026-12-01`, `<2026-12`).
fn within(field: &str, value: &str, begins: &impl Fn(Date) -> String) -> Result<String, String> {
    let sided = |rest: &str, sign: &str, after: bool| days(rest).map(|(from, to)| format!("{field} {sign} {}", begins(if after { to } else { from })));
    if let Some(rest) = value.strip_prefix(">=") {
        return sided(rest, ">=", false);
    }
    if let Some(rest) = value.strip_prefix("<=") {
        return sided(rest, "<", true);
    }
    if let Some(rest) = value.strip_prefix('>') {
        // A day that is written after a sign is meant with it, as `after:` takes it.
        return sided(rest, ">=", false);
    }
    if let Some(rest) = value.strip_prefix('<') {
        return sided(rest, "<", false);
    }
    let (first, last) = value.split_once("..").unwrap_or((value, value));
    Ok(format!("{field} >= {} and {field} < {}", begins(days(first)?.0), begins(days(last)?.1)))
}

/// The words of the box, a quoted phrase as one, also after an operator's colon.
fn split(box_words: &str) -> Vec<Word> {
    let mut out = Vec::new();
    let mut chars = box_words.chars().peekable();
    while let Some(first) = chars.peek().copied() {
        if first.is_whitespace() {
            chars.next();
            continue;
        }
        let mut word = Word { operator: None, value: String::new(), quoted: false, not: false };
        if first == '-' {
            chars.next();
            word.not = true;
        }
        while let Some(c) = chars.next_if(|c| !c.is_whitespace()) {
            match c {
                '"' | '“' | '”' => {
                    word.quoted = true;
                    word.value.extend(std::iter::from_fn(|| chars.next_if(|c| !matches!(c, '"' | '“' | '”'))));
                    chars.next();
                    break;
                }
                ':' if word.operator.is_none() && !word.value.is_empty() && word.value.chars().all(|c| c.is_ascii_alphabetic()) => {
                    word.operator = Some(std::mem::take(&mut word.value).to_lowercase());
                }
                c => word.value.push(c),
            }
        }
        if !word.value.trim().is_empty() {
            out.push(word);
        }
    }
    out
}

/// A text of the query, in its quotes.
pub(super) fn text(value: &str) -> String {
    format!("'{}'", value.replace('\\', "\\\\").replace('\'', "\\'"))
}

fn person(value: &str) -> Result<String, String> {
    if value.eq_ignore_ascii_case("me") || value.contains('@') {
        Ok(text(&value.to_lowercase()))
    } else {
        Err(format!("{value:?} names no one Drive knows: give me, or an email address"))
    }
}

fn kind(value: &str) -> Result<String, String> {
    let wanted = value.to_lowercase();
    if wanted.contains('/') {
        return Ok(format!("mimeType = {}", text(&wanted)));
    }
    let Some((_, types)) = KINDS.iter().find(|(names, _)| names.contains(&wanted.as_str())) else {
        let known: Vec<&str> = KINDS.iter().map(|(names, _)| names[0]).collect();
        return Err(format!("type:{value} is not a kind of file known here: use {}, or a MIME type", known.join(", ")));
    };
    let each: Vec<String> = types.iter().map(|one| if one.ends_with('/') { format!("mimeType contains {}", text(one)) } else { format!("mimeType = {}", text(one)) }).collect();
    Ok(if each.len() == 1 { each[0].clone() } else { format!("({})", each.join(" or ")) })
}

/// A day (`2026-12-01`, `2026/12/1`), a month (`2026-12`) or a year, as its first day and the first one after it.
fn days(value: &str) -> Result<(Date, Date), String> {
    let wrong = || format!("{value:?} is not a day: write it as 2026-12-01, a month as 2026-12");
    let parts: Vec<&str> = value.split(['-', '/']).collect();
    let numbers: Vec<i32> = parts.iter().filter_map(|part| part.parse().ok()).collect();
    let year = numbers.first().copied().filter(|year| numbers.len() == parts.len() && (1900..=2200).contains(year)).ok_or_else(wrong)?;
    let first = |year: i32, month: i32| Month::try_from(u8::try_from(month).unwrap_or(0)).ok().and_then(|month| Date::from_calendar_date(year, month, 1).ok());
    let found = match numbers[1..] {
        [] => first(year, 1).zip(first(year + 1, 1)),
        [month] => first(year, month).zip(if month == 12 { first(year + 1, 1) } else { first(year, month + 1) }),
        [month, day] => first(year, month).and_then(|first| first.replace_day(u8::try_from(day).unwrap_or(0)).ok()).map(|day| (day, day + Duration::days(1))),
        _ => None,
    };
    found.ok_or_else(wrong)
}

/// When a file was made, as a query of this interface has to call it: it takes neither of the documented names (2026-12-28).
const MADE: &str = "creationDate";
/// The names a query may use, as Drive's documented interface writes them now and as this one takes them.
const NAMES: [(&str, &str); 18] = [
    ("name", "title"),
    ("title", "title"),
    ("fullText", "fullText"),
    ("mimeType", "mimeType"),
    ("createdTime", MADE),
    ("createdDate", MADE),
    (MADE, MADE),
    ("modifiedTime", "modifiedDate"),
    ("modifiedDate", "modifiedDate"),
    ("viewedByMeTime", "lastViewedByMeDate"),
    ("lastViewedByMeDate", "lastViewedByMeDate"),
    ("trashed", "trashed"),
    ("starred", "starred"),
    ("sharedWithMe", "sharedWithMe"),
    ("parents", "parents"),
    ("owners", "owners"),
    ("writers", "writers"),
    ("readers", "readers"),
];

/// What a script wrote as a query of Drive's interface (`mimeType = 'application/pdf' and name contains 'plan'`), in the names this
/// one takes; none for words of the search box.
fn written_as_query(given: &str) -> Option<Asked> {
    // Its quoted texts stay as they are; the rest is read word by word.
    let mut pieces: Vec<(bool, String)> = Vec::new();
    let mut chars = given.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\'' || c == '"' {
            let mut inside = String::new();
            while let Some(next) = chars.next() {
                match next {
                    '\\' => inside.extend(chars.next()),
                    next if next == c => break,
                    next => inside.push(next),
                }
            }
            pieces.push((true, text(&inside)));
        } else if c.is_alphanumeric() {
            let mut word = String::from(c);
            word.extend(std::iter::from_fn(|| chars.next_if(|c| c.is_alphanumeric())));
            pieces.push((false, word));
        } else if !c.is_whitespace() {
            let mut sign = String::from(c);
            sign.extend(std::iter::from_fn(|| chars.next_if(|next| *next == '=' && matches!(c, '<' | '>' | '!'))));
            pieces.push((false, sign));
        }
    }
    let name = |piece: &(bool, String)| NAMES.iter().find(|(known, _)| !piece.0 && *known == piece.1).map(|(_, name)| *name);
    let is_query = pieces.windows(3).any(|three| {
        let sign = three[1].1.as_str();
        let value = three[2].0 || matches!(three[2].1.as_str(), "true" | "false");
        !three[1].0 && ((name(&three[0]).is_some() && value && matches!(sign, "=" | "!=" | "<" | "<=" | ">" | ">=" | "contains")) || (three[0].0 && sign == "in" && name(&three[2]).is_some()))
    });
    if !is_query {
        return None;
    }
    let has = |wanted: &str| pieces.iter().any(|piece| name(piece) == Some(wanted));
    let (words, bin) = (has("fullText"), has("trashed"));
    let query = pieces.iter().map(|piece| name(piece).unwrap_or(piece.1.as_str())).collect::<Vec<_>>().join(" ");
    Some(Asked { query: if bin { query } else { format!("({query}) and trashed = false") }, words, bin, changed: false })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(words: &str) -> String {
        asked(words, "-06:00").unwrap().query
    }

    fn refused(words: &str) -> String {
        asked(words, "Z").unwrap_err()
    }

    #[test]
    fn the_words_of_drives_search_box_become_its_services_query() {
        assert_eq!(asked("budget 2026", "Z").unwrap(), Asked { query: "fullText contains 'budget' and fullText contains '2026' and trashed = false".into(), words: true, ..Asked::default() });
        assert_eq!(query("\"an exact phrase\" -draft"), "fullText contains '\"an exact phrase\"' and not fullText contains 'draft' and trashed = false");
        assert_eq!(asked("type:pdf owner:me", "Z").unwrap(), Asked { query: "mimeType = 'application/pdf' and 'me' in owners and trashed = false".into(), ..Asked::default() });
        assert!(query("type:spreadsheet").starts_with("(mimeType = 'application/vnd.google-apps.spreadsheet' or mimeType = 'application/vnd.openxmlformats"));
        assert_eq!(query("type:image after:2026/12/1 before:2026-12-24"), "mimeType contains 'image/' and modifiedDate >= '2026-12-01T00:00:00-06:00' and modifiedDate < '2026-12-24T00:00:00-06:00' and trashed = false");
        assert_eq!(query("title:\"Bo's plan\" is:starred to:Bo@Example.com"), "title contains 'Bo\\'s plan' and starred = true and ('bo@example.com' in writers or 'bo@example.com' in readers) and trashed = false");
        assert_eq!(query("is:trashed 회의록"), "fullText contains '회의록' and trashed = true");
        // What is no operator is looked for as it stands.
        assert_eq!(query("meeting:notes https://example.com/a"), "fullText contains 'meeting:notes' and fullText contains 'https://example.com/a' and trashed = false");
        assert_eq!(query("C:\\temp"), "fullText contains 'c:\\\\temp' and trashed = false");
    }

    #[test]
    fn what_drive_could_not_look_for_is_said_with_what_it_takes() {
        assert!(refused("type:recipe").contains("use document, spreadsheet, presentation"));
        assert!(refused("owner:Bo").contains("an email address"));
        for wrong in ["after:yesterday", "created:2026-13", "created:2026-02-30", "modified:12-01", "created:2026-12-01-02"] {
            assert!(refused(wrong).contains("write it as 2026-12-01"), "{wrong}");
        }
        assert!(asked("is:mine", "Z").is_err());
    }

    /// "Made this month" was asked with `after:`, which goes by the last change, and with names of Drive's interface that the box does
    /// not know (2026-12-28).
    #[test]
    fn a_file_is_looked_for_by_when_it_was_made_and_by_when_it_was_changed() {
        let made = |from: &str, to: &str| format!("creationDate >= '{from}T00:00:00-06:00' and creationDate < '{to}T00:00:00-06:00' and trashed = false");
        assert_eq!(query("created:2026-12"), made("2026-12-01", "2027-01-01"));
        assert_eq!(query("createdTime:2026-12-01..2026-12-24"), made("2026-12-01", "2026-12-25"));
        assert_eq!(query("created:2026"), made("2026-01-01", "2027-01-01"));
        assert_eq!(query("created:2028-02-29"), made("2028-02-29", "2028-03-01"));
        assert_eq!(query("modified:>2026-12-01"), "modifiedDate >= '2026-12-01T00:00:00-06:00' and trashed = false");
        assert_eq!(query("modified:<=2026-11"), "modifiedDate < '2026-12-01T00:00:00-06:00' and trashed = false");
        assert!(asked("after:2026-12", "Z").unwrap().changed && !asked("created:2026-12", "Z").unwrap().changed);
    }

    #[test]
    fn a_query_in_the_words_of_drives_interface_is_asked_as_it_stands() {
        assert_eq!(query("mimeType='application/pdf' and name contains \"Bo's plan\""), "(mimeType = 'application/pdf' and title contains 'Bo\\'s plan') and trashed = false");
        assert_eq!(query("createdTime >= '2026-12-01T00:00:00' and 'me' in owners and trashed=true"), "creationDate >= '2026-12-01T00:00:00' and 'me' in owners and trashed = true");
        assert!(asked("fullText contains 'plan'", "Z").unwrap().words);
        // Words of a person's that happen to hold such a name are words.
        assert!(query("the name of the plan").starts_with("fullText contains 'the'"));
        assert!(query("title = budget").starts_with("fullText contains 'title'"));
    }
}
