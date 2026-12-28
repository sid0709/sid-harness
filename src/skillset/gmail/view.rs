//! Gmail's print view of a thread: a plain page that holds every message whole, fetched with the person's login and no page. The
//! mails `gmail.read` gives come from it, and so does the proof that an answer stands in its thread.

use super::{ORIGIN, mailbox};
use crate::skillset::text::encode;
use crate::skillset::{Ctx, google_accounts};
use crate::work::words_of_html;

/// What Gmail's print view begins each message's table with, the line of who a message goes to, what it says, and its files.
const MESSAGE: &str = "class=\"message\"";
const RECIPIENT: &str = "class=\"recipient\"";
const WORDS: &str = "overflow: hidden;";
const FILES: &str = "class=\"att\"";
/// An address longer than this in a message is told as one, not written out: a mail made by a program is half of them.
const LONG_ADDRESS: usize = 60;

/// An account's print views: where they are, and the key they ask for.
pub(super) struct Views {
    home: String,
    key: String,
}

#[derive(Debug, Default)]
pub(super) struct Printed {
    pub(super) subject: String,
    /// The oldest first; none when Gmail gave no such thread.
    pub(super) messages: Vec<Message>,
}

#[derive(Debug, Default)]
pub(super) struct Message {
    /// Who sent it and when, to whom, and what it says, as lines to read.
    pub(super) text: String,
    /// Gmail's word before those it goes to ("To", and "Draft To" for a draft), in the person's language.
    pub(super) label: String,
    /// What it says alone.
    pub(super) words: String,
    pub(super) files: Vec<Attached>,
}

/// A file that hangs on a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Attached {
    pub(super) name: String,
    pub(super) size: String,
    /// Where Gmail gives it, behind the account's address and without the account's key.
    pub(super) path: String,
}

impl Views {
    pub(super) fn of(ctx: &mut Ctx<'_>, uid: u64) -> Result<Self, String> {
        let home = format!("{ORIGIN}{}", mailbox(uid));
        let page = ctx.get(&home)?.expect_ok("Gmail")?;
        let Some(key) = key(&page.text).map(str::to_owned) else {
            return Err(match google_accounts::signed_out(ctx, Some(uid)) {
                Some(signed_out) => ctx.signed_out(&format!("Gmail did not open: {signed_out}")),
                None => format!("Gmail's page for uid {uid} did not hold what its print view asks for ({} characters came)", page.text.len()),
            });
        };
        Ok(Self { home, key })
    }

    /// The threads of these ids, several at once, each with an outcome of its own.
    pub(super) fn threads(&self, ctx: &mut Ctx<'_>, ids: &[String]) -> Result<Vec<Result<Printed, String>>, String> {
        let addresses: Vec<String> = ids.iter().map(|id| format!("{}?ik={}&view=pt&search=all&permthid={}", self.home, self.key, encode(id))).collect();
        let printed = ctx.get_all(&addresses)?;
        Ok(printed
            .into_iter()
            .map(|reply| match reply {
                Ok(reply) if reply.ok() && reply.text.contains(MESSAGE) => Ok(Printed { subject: subject(&reply.text), messages: messages(&reply.text) }),
                Ok(reply) => Err(format!("Gmail answered HTTP {}", reply.status)),
                // The address holds the key, which is the account's and no word of a mail.
                Err(why) => Err(why.replace(&self.key, "…")),
            })
            .collect())
    }

    pub(super) fn thread(&self, ctx: &mut Ctx<'_>, id: &str) -> Result<Printed, String> {
        self.threads(ctx, &[id.to_owned()])?.pop().unwrap_or_else(|| Err("Gmail gave no answer".into()))
    }
}

/// The account's key as Gmail's page holds it, which the print view asks for: beside the account's path in what the page sets
/// (`"/mail/u/0",2,"0a1b2c"`), else in one of its links.
fn key(page: &str) -> Option<&str> {
    fn hex(text: &str) -> Option<&str> {
        let end = text.find(|c: char| !c.is_ascii_hexdigit()).unwrap_or(text.len());
        (6..=16).contains(&end).then(|| &text[..end])
    }
    let set = page.match_indices("\"/mail/u/").find_map(|(at, mark)| {
        let rest = page[at + mark.len()..].trim_start_matches(|c: char| c.is_ascii_digit()).strip_prefix("\",")?;
        hex(rest.trim_start_matches(|c: char| c.is_ascii_digit()).strip_prefix(",\"")?)
    });
    set.or_else(|| ["?ik=", "&ik="].iter().find_map(|mark| page.match_indices(mark).find_map(|(at, _)| hex(&page[at + mark.len()..]))))
}

/// The subject a print view has in its title, after the mail's name (`Gmail - Lunch plans`, `Acme Mail - Lunch plans`).
fn subject(html: &str) -> String {
    let title = html.split_once("<title").and_then(|(_, rest)| rest.split_once('>')).and_then(|(_, rest)| rest.split_once('<')).map_or("", |(title, _)| title);
    let title = words_of_html(title);
    title.split_once(" - ").map_or(title.as_str(), |(_, subject)| subject).trim().to_string()
}

/// The messages of a print view, the oldest first.
fn messages(html: &str) -> Vec<Message> {
    let starts: Vec<usize> = html.match_indices(MESSAGE).map(|(at, _)| at).collect();
    (0..starts.len())
        .map(|n| {
            // Up to the tag the next message begins with, and from the end of its own.
            let end = starts.get(n + 1).and_then(|next| html[..*next].rfind('<')).unwrap_or(html.len());
            let own = html[starts[n]..end.max(starts[n])].split_once('>').map_or("", |(_, rest)| rest);
            // Its files stand in a table of their own, below a line that ends what it says.
            let (said, hanging) = match own.find(FILES) {
                Some(at) => own.split_at(own[..at].rfind('<').unwrap_or(at)),
                None => (own, ""),
            };
            let behind = |mark: &str| said.split_once(mark).and_then(|(_, rest)| rest.split_once('>')).map_or("", |(_, rest)| rest);
            let to = words_of_html(behind(RECIPIENT).split("</div>").next().unwrap_or_default());
            Message {
                text: readable(&words_of_html(said)),
                label: to.split_once(':').map_or("", |(label, _)| label).trim().to_owned(),
                words: words_of_html(behind(WORDS)),
                files: files(hanging),
            }
        })
        .collect()
}

/// The files of a message, from the table that holds them: a link to each, then its name in bold and its size.
fn files(table: &str) -> Vec<Attached> {
    let mut files: Vec<Attached> = Vec::new();
    for link in table.split("href=\"").skip(1) {
        let Some((address, rest)) = link.split_once('"') else { continue };
        let address = address.replace("&amp;", "&");
        let field = |name: &str| address.split(['?', '&']).find_map(|part| part.strip_prefix(name)?.strip_prefix('=')).map(str::to_owned);
        let (Some("att"), Some(message), Some(number)) = (field("view").as_deref(), field("th"), field("attid")) else { continue };
        let Some((name, rest)) = rest.split_once("<b>").and_then(|(_, rest)| rest.split_once("</b>")) else { continue };
        let size = rest.split_once('>').and_then(|(_, rest)| rest.split_once('<')).map_or("", |(size, _)| size);
        let file = Attached { name: words_of_html(name).trim().to_owned(), size: size.trim().to_owned(), path: format!("?view=att&th={message}&attid={number}&disp=attd&safe=1&zw") };
        if !files.contains(&file) {
            files.push(file);
        }
    }
    files
}

/// A message's words as lines to read: without the signs nobody sees, the cells that only lay a page out, and long addresses.
fn readable(words: &str) -> String {
    let unseen = |c: char| matches!(c, '\u{ad}' | '\u{34f}' | '\u{200b}'..='\u{200f}' | '\u{2060}' | '\u{feff}');
    let mut lines: Vec<String> = Vec::new();
    for line in words.lines() {
        let seen: String = line.chars().filter(|c| !unseen(*c)).collect();
        let cells: Vec<String> = seen.split('|').map(|cell| cell.split_whitespace().map(short).collect::<Vec<_>>().join(" ")).filter(|cell| !cell.is_empty()).collect();
        if !cells.is_empty() {
            lines.push(cells.join(" | "));
        }
    }
    lines.join("\n")
}

/// A word, with a long web address in it told as one.
fn short(word: &str) -> String {
    match ["https://", "http://"].iter().filter_map(|start| word.find(start)).min() {
        Some(at) if word[at..].chars().count() > LONG_ADDRESS => format!("{}[link]", &word[..at]),
        _ => word.to_string(),
    }
}
