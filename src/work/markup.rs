//! The tags and the words of a marked-up text: the XML of office documents and e-books, and the HTML of a page kept as a
//! file. It reads what is there and never refuses: a tag that is not closed, or a sign written plainly, is taken as it is.

use std::borrow::Cow;

use crate::browse::markdown::escape;

#[derive(Debug, PartialEq)]
pub(crate) enum Piece<'a> {
    /// A tag opened, by its name without its prefix; `closed` when it holds nothing (`<br/>`).
    Open { name: &'a str, attributes: &'a str, closed: bool },
    Close(&'a str),
    Words(Cow<'a, str>),
}

/// The elements of HTML whose words are not for a reader.
const UNREAD: &[&str] = &["script", "style", "template", "noscript"];

pub(crate) struct Pieces<'a> {
    rest: &'a str,
    /// The words of these elements are left out.
    unread: &'static [&'static str],
    /// The words come as they are written, their escaped signs with them.
    as_written: bool,
}

/// The pieces of an XML document, in order.
pub(crate) fn xml(text: &str) -> Pieces<'_> {
    Pieces { rest: text, unread: &[], as_written: false }
}

/// The pieces of a page's HTML, in order, without its scripts and styles.
pub(crate) fn html(text: &str) -> Pieces<'_> {
    Pieces { rest: text, unread: UNREAD, as_written: false }
}

/// The pieces of a page's HTML with its style sheets among them, for whoever looks at how the page is laid out. Its words
/// come as they are written: a space that no line breaks at is told from one that it may.
pub(crate) fn whole(text: &str) -> Pieces<'_> {
    Pieces { rest: text, unread: &["script", "template", "noscript"], as_written: true }
}

impl<'a> Pieces<'a> {
    /// What stands from here to the end of the element `name`, as it is written. The pieces go on after it.
    pub(crate) fn inside(&mut self, name: &str) -> &'a str {
        let from = self.rest;
        self.rest = after_close(from, name);
        let inside = &from[..from.len() - self.rest.len()];
        inside.rfind("</").map_or(inside, |at| &inside[..at])
    }

    fn words(&self, words: &'a str) -> Piece<'a> {
        Piece::Words(if self.as_written { Cow::Borrowed(words) } else { decode(words) })
    }
}

impl<'a> Iterator for Pieces<'a> {
    type Item = Piece<'a>;

    fn next(&mut self) -> Option<Piece<'a>> {
        loop {
            if self.rest.is_empty() {
                return None;
            }
            let Some(at) = self.rest.find('<') else {
                let words = std::mem::take(&mut self.rest);
                return Some(self.words(words));
            };
            if at > 0 {
                let (words, rest) = self.rest.split_at(at);
                self.rest = rest;
                return Some(self.words(words));
            }
            if let Some(after) = self.rest.strip_prefix("<!--") {
                self.rest = after.split_once("-->").map_or("", |(_, rest)| rest);
                continue;
            }
            if let Some(after) = self.rest.strip_prefix("<![CDATA[") {
                let (words, rest) = after.split_once("]]>").unwrap_or((after, ""));
                self.rest = rest;
                return Some(Piece::Words(Cow::Borrowed(words)));
            }
            if self.rest.starts_with("<!") || self.rest.starts_with("<?") {
                self.rest = self.rest.split_once('>').map_or("", |(_, rest)| rest);
                continue;
            }
            let named = self.rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/' || c == '_');
            let Some(end) = named.then(|| tag_end(self.rest)).flatten() else {
                // A sign written plainly ("a < b"), or a tag cut off by the end of the text.
                self.rest = &self.rest[1..];
                return Some(Piece::Words(Cow::Borrowed("<")));
            };
            let inside = &self.rest[1..end];
            self.rest = &self.rest[end + 1..];
            if let Some(name) = inside.strip_prefix('/') {
                return Some(Piece::Close(local(name.trim())));
            }
            let closed = inside.ends_with('/');
            let inside = inside.trim_end_matches('/');
            let (name, attributes) = inside.split_once(char::is_whitespace).unwrap_or((inside, ""));
            let name = local(name);
            if !closed && let Some(skipped) = self.unread.iter().find(|unread| name.eq_ignore_ascii_case(unread)) {
                self.rest = after_close(self.rest, skipped);
                continue;
            }
            return Some(Piece::Open { name, attributes, closed });
        }
    }
}

/// Where the tag that starts the text ends, a `>` within the quotes of an attribute aside.
fn tag_end(text: &str) -> Option<usize> {
    let mut quote: Option<char> = None;
    for (at, sign) in text.char_indices().skip(1) {
        match (quote, sign) {
            (Some(open), sign) if sign == open => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(sign),
            (None, '>') => return Some(at),
            (None, _) => {}
        }
    }
    // A quote never closed: the first `>` ends the tag, as a browser takes it.
    text.find('>')
}

/// The text after the element `name` that it is inside of is closed.
fn after_close<'a>(text: &'a str, name: &str) -> &'a str {
    let mut from = 0;
    while let Some(at) = text[from..].find("</") {
        let start = from + at + 2;
        if text.get(start..start + name.len()).is_some_and(|found| found.eq_ignore_ascii_case(name)) {
            return text[start..].split_once('>').map_or("", |(_, rest)| rest);
        }
        from = start;
    }
    ""
}

/// A name without its prefix: `w:p` is a `p`.
fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// The value of an attribute, by its name without its prefix.
pub(crate) fn attribute<'a>(attributes: &'a str, name: &str) -> Option<Cow<'a, str>> {
    let mut rest = attributes;
    loop {
        let (key, after) = rest.split_once('=')?;
        let after = after.trim_start();
        let quote = after.chars().next()?;
        let (value, next) = if quote == '"' || quote == '\'' {
            after[1..].split_once(quote)?
        } else {
            after.split_once(char::is_whitespace).unwrap_or((after, ""))
        };
        // An attribute with no value may stand before this one (`hidden id="a"`): the name is the last word.
        if local(key.trim().rsplit(char::is_whitespace).next().unwrap_or("")).eq_ignore_ascii_case(name) {
            return Some(decode(value));
        }
        rest = next;
    }
}

/// The signs written by name that a document is likely to hold.
const NAMED: &[(&str, &str)] = &[
    ("amp", "&"), ("lt", "<"), ("gt", ">"), ("quot", "\""), ("apos", "'"), ("nbsp", " "), ("ensp", " "), ("emsp", " "),
    ("thinsp", " "), ("shy", ""), ("ndash", "–"), ("mdash", "—"), ("hellip", "…"), ("bull", "•"), ("middot", "·"),
    ("lsquo", "‘"), ("rsquo", "’"), ("ldquo", "“"), ("rdquo", "”"), ("laquo", "«"), ("raquo", "»"), ("copy", "©"),
    ("reg", "®"), ("trade", "™"), ("deg", "°"), ("times", "×"), ("divide", "÷"), ("plusmn", "±"), ("euro", "€"),
    ("pound", "£"), ("yen", "¥"), ("cent", "¢"), ("sect", "§"), ("para", "¶"), ("rarr", "→"), ("larr", "←"),
    ("eacute", "é"), ("egrave", "è"), ("agrave", "à"), ("aacute", "á"), ("iacute", "í"), ("oacute", "ó"), ("uacute", "ú"),
    ("ntilde", "ñ"), ("ouml", "ö"), ("uuml", "ü"), ("auml", "ä"), ("szlig", "ß"), ("ccedil", "ç"), ("oslash", "ø"),
];

/// The words as a part of an office file holds them: a sign that XML has no place for would make all of the file unreadable, and
/// is left out.
pub(super) fn in_xml(words: &str) -> String {
    let fits = |sign: &char| matches!(sign, '\t' | '\n' | '\r') || !sign.is_control() && !matches!(sign, '\u{FFFE}' | '\u{FFFF}');
    escape(&words.chars().filter(fits).collect::<String>())
}

/// The words with their escaped signs as they are read; an escape that is none stays as it was written.
pub(crate) fn decode(text: &str) -> Cow<'_, str> {
    if !text.contains('&') {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let named = after.find(';').filter(|end| *end <= 10).and_then(|end| Some((escaped(&after[..end])?, end)));
        match named {
            Some((sign, end)) => {
                out.push_str(&sign);
                rest = &after[end + 1..];
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

fn escaped(name: &str) -> Option<Cow<'static, str>> {
    if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => number.parse().ok()?,
        };
        // A no-break space is a space to a reader.
        return Some(if code == 0xA0 { Cow::Borrowed(" ") } else { Cow::Owned(char::from_u32(code)?.to_string()) });
    }
    NAMED.iter().find(|(known, _)| *known == name).map(|(_, sign)| Cow::Borrowed(*sign))
}

/// The elements of HTML that a line ends at.
const LINES: &[&str] = &[
    "p", "div", "section", "article", "header", "footer", "main", "aside", "nav", "ul", "ol", "dl", "dt", "dd", "tr", "table", "thead", "tbody",
    "blockquote", "pre", "form", "fieldset", "figure", "figcaption", "address", "title", "body", "head", "h1", "h2", "h3", "h4", "h5", "h6", "li",
];

/// The words of a page's HTML as a person reads them down the page: a line a block, headings marked with `#`, items of a
/// list with `-`, and the cells of a row apart.
pub fn words_of_html(text: &str) -> String {
    down(text, false)
}

/// The words of a document that was opened as a page, with the addresses its links lead to: nobody can point at them here, and
/// a document has few.
pub fn words_of_document(text: &str) -> String {
    down(text, true)
}

fn down(text: &str, with_links: bool) -> String {
    let mut out = String::new();
    // The links that are open: where each leads, and where its words begin.
    let mut leads: Vec<(Option<String>, usize)> = Vec::new();
    let mut kept = 0;
    for piece in html(text) {
        match piece {
            Piece::Words(words) if kept > 0 => out.push_str(&words),
            Piece::Words(words) => {
                for word in words.split_inclusive(char::is_whitespace) {
                    let trimmed = word.trim();
                    if trimmed.is_empty() || out.is_empty() || out.ends_with(['\n', ' ']) {
                        if trimmed.is_empty() && !out.is_empty() && !out.ends_with(['\n', ' ']) {
                            out.push(' ');
                        }
                    }
                    out.push_str(trimmed);
                    if !trimmed.is_empty() && word.ends_with(char::is_whitespace) {
                        out.push(' ');
                    }
                }
            }
            Piece::Open { name, attributes, .. } => {
                let name = name.to_ascii_lowercase();
                match name.as_str() {
                    "a" if with_links => {
                        let address = attribute(attributes, "href").filter(|to| ["http:", "https:", "mailto:", "tel:"].iter().any(|start| to.starts_with(start)));
                        leads.push((address.map(Cow::into_owned), out.len()));
                    }
                    "br" | "hr" => new_line(&mut out),
                    "td" | "th" if !out.ends_with('\n') && !out.is_empty() => out.push_str(" | "),
                    "img" => {
                        if let Some(shown) = attribute(attributes, "alt").filter(|alt| !alt.trim().is_empty()) {
                            out.push_str(&format!("[picture: {}]", shown.trim()));
                        }
                    }
                    name if LINES.contains(&name) => {
                        new_line(&mut out);
                        match name {
                            "li" => out.push_str("- "),
                            "pre" => kept += 1,
                            _ => {
                                if let Some(level) = name.strip_prefix('h').and_then(|level| level.parse::<usize>().ok()) {
                                    out.push_str(&format!("{} ", "#".repeat(level)));
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
            Piece::Close(name) => {
                let name = name.to_ascii_lowercase();
                if name == "pre" {
                    kept -= 1i32.min(kept);
                }
                if let Some((Some(address), from)) = (name == "a").then(|| leads.pop()).flatten() {
                    tell_address(&mut out, from, &address);
                }
                if LINES.contains(&name.as_str()) {
                    new_line(&mut out);
                }
            }
        }
    }
    tidy(&out)
}

/// Says where a link leads behind its words, which begin at `from`, unless they are the address.
pub(crate) fn tell_address(out: &mut String, from: usize, address: &str) {
    let said = out.get(from..).unwrap_or("").trim();
    if said.is_empty() || is_same_address(said, address) {
        return;
    }
    let end = out.trim_end_matches(' ').len();
    out.insert_str(end, &format!(" ({address})"));
}

/// Whether words say an address themselves, as people write one: `www.example.com` for `https://example.com/`.
pub fn is_same_address(words: &str, address: &str) -> bool {
    let bare = |text: &str| {
        let text = text.trim().to_lowercase();
        let text = ["https://", "http://", "mailto:", "tel:"].iter().find_map(|start| text.strip_prefix(start)).unwrap_or(&text).to_owned();
        text.trim_start_matches("www.").trim_end_matches('/').chars().filter(|sign| !sign.is_whitespace()).collect::<String>()
    };
    let (words, address) = (bare(words), bare(address));
    words == address || !address.is_empty() && words.contains(&address)
}

/// Begins a new line, when one is not begun already.
pub(crate) fn new_line(out: &mut String) {
    while out.ends_with(' ') {
        out.pop();
    }
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
}

/// The text without spaces at the ends of its lines, and with one empty line at most between two others.
pub(crate) fn tidy(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut empty = 0;
    for line in text.lines().map(str::trim_end) {
        empty = if line.trim().is_empty() { empty + 1 } else { 0 };
        if empty < 2 {
            out.push_str(line);
            out.push('\n');
        }
    }
    out.trim_matches('\n').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_attributes_and_words_are_read_with_their_prefixes_gone() {
        let pieces: Vec<Piece> = xml(r#"<?xml version="1.0"?><!-- none --><w:p w:id='a > b'><w:t>Fish &amp; chips &#x2014; 3&nbsp;&lt; 4</w:t><w:br/><![CDATA[<raw>]]></w:p>"#).collect();
        assert_eq!(
            pieces,
            [
                Piece::Open { name: "p", attributes: "w:id='a > b'", closed: false },
                Piece::Open { name: "t", attributes: "", closed: false },
                Piece::Words("Fish & chips — 3 < 4".into()),
                Piece::Close("t"),
                Piece::Open { name: "br", attributes: "", closed: true },
                Piece::Words("<raw>".into()),
                Piece::Close("p"),
            ]
        );
        assert_eq!(attribute(r#"hidden w:val="Heading1" x=3 y='it&apos;s'"#, "val").unwrap(), "Heading1");
        assert_eq!(attribute(r#"hidden w:val="Heading1" x=3 y='it&apos;s'"#, "x").unwrap(), "3");
        assert_eq!(attribute(r#"hidden w:val="Heading1" x=3 y='it&apos;s'"#, "y").unwrap(), "it's");
        assert_eq!(attribute(r#"w:val="Heading1""#, "id"), None);
    }

    #[test]
    fn what_is_no_tag_stays_words_and_nothing_makes_it_fail() {
        assert_eq!(decode("AT&T; a &unknown; b & c &#xZZ;"), "AT&T; a &unknown; b & c &#xZZ;");
        assert_eq!(words_of_html("1 < 2 and 3 > 2"), "1 < 2 and 3 > 2");
        assert_eq!(words_of_html("a<!-- x > <b>no</b> -->b"), "ab");
        assert_eq!(words_of_html("<p title=\"open>its words</p>"), "its words", "a quote never closed ends with the tag");
        assert_eq!(decode("3&#160;&lt;&#xA0;4"), "3 < 4");
        for text in ["<", "<p", "</", "<!--", "<![CDATA[", "<p a=\"", "&", "&#;", "<script>never closed", "<é>", "<p é='>'>x"] {
            let _ = words_of_html(text);
            let _ = xml(text).count();
        }
    }

    #[test]
    fn a_document_says_where_its_links_lead_out_of_it() {
        let page = "<p>See <a href=\"https://example.com/a\">her page </a>, <a href=\"#top\">up</a>, <a href=\"javascript:x()\">run</a> or <a href='mailto:ada@example.com'>write to ada@example.com</a>.</p>";
        assert_eq!(words_of_document(page), "See her page (https://example.com/a) , up, run or write to ada@example.com.");
        assert_eq!(words_of_html(page), "See her page , up, run or write to ada@example.com.");
        for (words, address) in [("www.Example.com", "https://example.com/"), ("example.com", "http://www.example.com"), ("555 0142", "tel:5550142")] {
            assert!(is_same_address(words, address), "{words} {address}");
        }
        assert!(!is_same_address("her page", "https://example.com") && !is_same_address("her page", "https://"));
    }

    #[test]
    fn lines_end_without_spaces_and_one_empty_line_stands_between_two() {
        let mut out = String::from("a  ");
        new_line(&mut out);
        new_line(&mut out);
        assert_eq!(out, "a\n");
        assert_eq!(tidy("\na \n\n \n\nb\n\nc\n"), "a\n\nb\n\nc");
    }

    #[test]
    fn a_page_reads_down_as_a_person_reads_it() {
        let page = "<html><head><title>Notice</title><style>p{color:red}</style></head><body><h1>Opening   hours</h1>\
            <p>We are <b>open</b> every day,\n except <i>holidays</i>.</p><ul><li>Monday</li><li>Tuesday</li></ul>\
            <table><tr><th>Day</th><th>From</th></tr><tr><td>Monday</td><td>9:00</td></tr></table>\
            <script>alert(1)</script><pre>a\n  b</pre><img alt=\"A map\" src=x></body></html>";
        assert_eq!(
            words_of_html(page),
            "Notice\n# Opening hours\nWe are open every day, except holidays.\n- Monday\n- Tuesday\nDay | From\nMonday | 9:00\na\n  b\n[picture: A map]"
        );
    }
}
