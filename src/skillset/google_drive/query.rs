//! A search in the words Drive's own search box takes (`type:pdf owner:me "an exact phrase"`), as the query Drive's service
//! takes (`mimeType = 'application/pdf' and 'me' in owners and …`): the box is read by Drive's page alone.

/// What is asked of Drive's service: the query, and whether it looks for words, whose results come by how well they fit and
/// take no other order.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Asked {
    pub(super) query: String,
    pub(super) words: bool,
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

/// The query for what `box_words` says.
pub(super) fn asked(box_words: &str) -> Result<Asked, String> {
    let mut parts = Vec::new();
    let mut words = false;
    let mut bin = false;
    for word in split(box_words) {
        let value = word.value.as_str();
        let part = match word.operator.as_deref() {
            Some("type") => kind(value)?,
            Some("owner" | "from" | "creator") => format!("{} in owners", person(value)?),
            Some("to") => {
                let to = person(value)?;
                format!("({to} in writers or {to} in readers)")
            }
            Some("title" | "name") => format!("title contains {}", text(value)),
            Some("before") => format!("modifiedDate < {}", text(&day(value)?)),
            Some("after") => format!("modifiedDate >= {}", text(&day(value)?)),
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
    Ok(Asked { query: parts.join(" and "), words })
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
fn text(value: &str) -> String {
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

/// A day (`2026-12-01`, `2026/12/1`), as the time it begins.
fn day(value: &str) -> Result<String, String> {
    let numbers: Vec<u32> = value.split(['-', '/']).filter_map(|part| part.parse().ok()).collect();
    match numbers[..] {
        [year @ 1900..=2200, month @ 1..=12, day @ 1..=31] if value.split(['-', '/']).count() == 3 => Ok(format!("{year}-{month:02}-{day:02}T00:00:00")),
        _ => Err(format!("{value:?} is not a day: write it as 2026-12-01")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(words: &str) -> String {
        asked(words).unwrap().query
    }

    #[test]
    fn the_words_of_drives_search_box_become_its_services_query() {
        assert_eq!(asked("budget 2026").unwrap(), Asked { query: "fullText contains 'budget' and fullText contains '2026' and trashed = false".into(), words: true });
        assert_eq!(query("\"an exact phrase\" -draft"), "fullText contains '\"an exact phrase\"' and not fullText contains 'draft' and trashed = false");
        assert_eq!(asked("type:pdf owner:me").unwrap(), Asked { query: "mimeType = 'application/pdf' and 'me' in owners and trashed = false".into(), words: false });
        assert!(query("type:spreadsheet").starts_with("(mimeType = 'application/vnd.google-apps.spreadsheet' or mimeType = 'application/vnd.openxmlformats"));
        assert_eq!(query("type:image after:2026/12/1 before:2026-12-24"), "mimeType contains 'image/' and modifiedDate >= '2026-12-01T00:00:00' and modifiedDate < '2026-12-24T00:00:00' and trashed = false");
        assert_eq!(query("title:\"Bo's plan\" is:starred to:Bo@Example.com"), "title contains 'Bo\\'s plan' and starred = true and ('bo@example.com' in writers or 'bo@example.com' in readers) and trashed = false");
        assert_eq!(query("is:trashed 회의록"), "fullText contains '회의록' and trashed = true");
        // What is no operator is looked for as it stands.
        assert_eq!(query("meeting:notes https://example.com/a"), "fullText contains 'meeting:notes' and fullText contains 'https://example.com/a' and trashed = false");
        assert_eq!(query("C:\\temp"), "fullText contains 'c:\\\\temp' and trashed = false");
    }

    #[test]
    fn what_drive_could_not_look_for_is_said_with_what_it_takes() {
        assert!(asked("type:recipe").unwrap_err().contains("use document, spreadsheet, presentation"));
        assert!(asked("owner:Bo").unwrap_err().contains("an email address"));
        assert!(asked("after:yesterday").unwrap_err().contains("write it as 2026-12-01"));
        assert!(asked("is:mine").is_err());
    }
}
