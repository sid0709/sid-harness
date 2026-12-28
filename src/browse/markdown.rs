//! Markdown, written for a page's editor (`Kind::Paste`): the HTML a paste carries, the words of each block, and the cells of each
//! table, to read the editor back by. It covers what a written result holds: headings, a paragraph a line, lists nested by indent,
//! quotes, code, dividers and tables, with bold, italic, code and links within a line. HTML in the text stays text, never elements:
//! what the model writes reaches the page as words.
//! Moved from Sid's desktop browser (`browser/markdown.rs`) as it was.

/// What a paste carries, read from its Markdown.
#[derive(Debug, Default, PartialEq)]
pub struct Written {
    /// The HTML the editor is given, beside the Markdown itself as plain text.
    pub html: String,
    /// The words of each block, in order, as the editor shows them.
    pub pieces: Vec<String>,
    /// The cells of each table, header row first.
    pub tables: Vec<Vec<Vec<String>>>,
}

/// How deep bold and italic may sit in each other before the rest is taken as words.
const MAX_DEPTH: usize = 4;

pub fn written(markdown: &str) -> Written {
    let lines: Vec<&str> = markdown.lines().collect();
    let mut out = Written::default();
    let mut at = 0;
    while at < lines.len() {
        at = block(&lines, at, &mut out);
    }
    out
}

/// Writes the block that starts at `at`, and says where the next one starts.
fn block(lines: &[&str], at: usize, out: &mut Written) -> usize {
    let trimmed = lines[at].trim();
    if trimmed.is_empty() {
        return at + 1;
    }
    if trimmed.starts_with("```") {
        return code(lines, at, out);
    }
    if let Some((level, text)) = heading(trimmed) {
        let (html, plain) = inline(text);
        out.html.push_str(&format!("<h{level}>{html}</h{level}>"));
        piece(out, plain);
        return at + 1;
    }
    if is_divider(trimmed) {
        out.html.push_str("<hr>");
        return at + 1;
    }
    if let Some(next) = table(lines, at, out) {
        return next;
    }
    if list_item(lines[at]).is_some() {
        return list(lines, at, out);
    }
    if trimmed.starts_with('>') {
        let mut next = at;
        out.html.push_str("<blockquote>");
        while let Some(line) = lines
            .get(next)
            .map(|line| line.trim())
            .and_then(|line| line.strip_prefix('>'))
        {
            let (html, plain) = inline(line.trim());
            out.html.push_str(&format!("<p>{html}</p>"));
            piece(out, plain);
            next += 1;
        }
        out.html.push_str("</blockquote>");
        return next;
    }
    let (html, plain) = inline(trimmed);
    out.html.push_str(&format!("<p>{html}</p>"));
    piece(out, plain);
    at + 1
}

/// The Markdown with a blank line between its blocks, for a reader that takes lines standing together for one paragraph: here a line
/// is a paragraph of its own (`written`). The lines of a list, a table, a quote or of code stay together.
pub fn spaced(markdown: &str) -> String {
    #[derive(Clone, Copy, PartialEq)]
    enum Of {
        Line,
        List,
        Table,
        Quote,
        Code,
    }
    let mut out = String::with_capacity(markdown.len() + 64);
    let (mut before, mut fenced) = (None, false);
    for line in markdown.lines() {
        let trimmed = line.trim();
        let fence = trimmed.starts_with("```");
        let of = match trimmed {
            _ if fence || fenced => Some(Of::Code),
            "" => None,
            _ if list_item(line).is_some() || (before == Some(Of::List) && line.starts_with([' ', '\t'])) => Some(Of::List),
            _ if trimmed.starts_with('|') => Some(Of::Table),
            _ if trimmed.starts_with('>') => Some(Of::Quote),
            _ => Some(Of::Line),
        };
        if before.is_some() && of.is_some() && (before != of || of == Some(Of::Line)) {
            out.push('\n');
        }
        out.push_str(line);
        out.push('\n');
        if fence {
            fenced = !fenced;
        }
        before = of;
    }
    out
}

fn piece(out: &mut Written, plain: String) {
    let plain = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    if !plain.is_empty() {
        out.pieces.push(plain);
    }
}

fn heading(trimmed: &str) -> Option<(usize, &str)> {
    let level = trimmed.bytes().take_while(|byte| *byte == b'#').count();
    let text = trimmed[level..].strip_prefix(' ')?;
    (1..=6).contains(&level).then_some((level, text.trim()))
}

fn is_divider(trimmed: &str) -> bool {
    let marks: Vec<char> = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    marks.len() >= 3 && matches!(marks[0], '-' | '*' | '_') && marks.iter().all(|c| *c == marks[0])
}

fn code(lines: &[&str], at: usize, out: &mut Written) -> usize {
    let mut next = at + 1;
    let mut body: Vec<&str> = Vec::new();
    while next < lines.len() && !lines[next].trim().starts_with("```") {
        body.push(lines[next]);
        next += 1;
    }
    let text = body.join("\n");
    out.html
        .push_str(&format!("<pre><code>{}</code></pre>", escape(&text)));
    piece(out, text);
    (next + 1).min(lines.len())
}

/// A table: a row of cells between pipes, then a line of dashes, then the rows that go on with a pipe.
fn table(lines: &[&str], at: usize, out: &mut Written) -> Option<usize> {
    let head = lines[at].trim();
    if !head.starts_with('|')
        || !lines
            .get(at + 1)
            .is_some_and(|line| is_separator(line.trim()))
    {
        return None;
    }
    let mut rows = vec![cells(head)];
    let mut next = at + 2;
    while let Some(line) = lines
        .get(next)
        .map(|line| line.trim())
        .filter(|line| line.starts_with('|'))
    {
        rows.push(cells(line));
        next += 1;
    }
    push_table(&rows, out);
    Some(next)
}

/// A table given as rows, header row first, written as one: rows shorter than the longest are filled with empty cells.
pub fn push_table(rows: &[Vec<String>], out: &mut Written) {
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut plain_rows = Vec::new();
    out.html.push_str("<table><tbody>");
    for (index, row) in rows.iter().enumerate() {
        let tag = if index == 0 { "th" } else { "td" };
        let mut plain_row = Vec::new();
        out.html.push_str("<tr>");
        for column in 0..width {
            let (html, plain) = inline(row.get(column).map_or("", String::as_str));
            out.html.push_str(&format!("<{tag}>{html}</{tag}>"));
            plain_row.push(plain.split_whitespace().collect::<Vec<_>>().join(" "));
        }
        out.html.push_str("</tr>");
        plain_rows.push(plain_row);
    }
    out.html.push_str("</tbody></table>");
    out.tables.push(plain_rows);
}

fn is_separator(line: &str) -> bool {
    let inner = line.trim_matches('|');
    !inner.is_empty()
        && inner.split('|').all(|cell| {
            let cell = cell.trim().trim_start_matches(':').trim_end_matches(':');
            !cell.is_empty() && cell.bytes().all(|byte| byte == b'-')
        })
}

/// The cells of a row, a pipe written `\|` kept in its cell.
pub(crate) fn cells(line: &str) -> Vec<String> {
    let inner = line.strip_prefix('|').unwrap_or(line);
    let inner = inner
        .strip_suffix('|')
        .filter(|rest| !rest.ends_with('\\'))
        .unwrap_or(inner);
    let mut out = vec![String::new()];
    let mut chars = inner.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' if chars.peek() == Some(&'|') => {
                chars.next();
                out.last_mut().expect("a row has a cell").push('|');
            }
            '|' => out.push(String::new()),
            c => out.last_mut().expect("a row has a cell").push(c),
        }
    }
    out.into_iter().map(|cell| cell.trim().to_owned()).collect()
}

#[derive(Clone, Copy, PartialEq)]
enum ListKind {
    Bullets,
    Numbers,
}

impl ListKind {
    fn tag(self) -> &'static str {
        match self {
            Self::Bullets => "ul",
            Self::Numbers => "ol",
        }
    }
}

/// An item of a list: how far it is indented, the kind of list, and its words.
fn list_item(line: &str) -> Option<(usize, ListKind, &str)> {
    let indent: usize = line
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .map(|c| if c == '\t' { 4 } else { 1 })
        .sum();
    let rest = line.trim_start();
    for bullet in ["- ", "* ", "+ "] {
        if let Some(text) = rest.strip_prefix(bullet) {
            return Some((indent, ListKind::Bullets, text.trim()));
        }
    }
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let after = &rest[digits..];
    let text = after
        .strip_prefix(". ")
        .or_else(|| after.strip_prefix(") "));
    (digits > 0 && digits <= 9)
        .then_some(())
        .and(text)
        .map(|text| (indent, ListKind::Numbers, text.trim()))
}

/// A run of list items, a deeper indent making a list inside the item before it.
fn list(lines: &[&str], at: usize, out: &mut Written) -> usize {
    let mut open: Vec<(usize, ListKind)> = Vec::new();
    let mut next = at;
    while let Some((indent, kind, text)) = lines.get(next).and_then(|line| list_item(line)) {
        while open.last().is_some_and(|(deeper, _)| indent < *deeper) {
            let (_, done) = open.pop().expect("there is a list to close");
            out.html.push_str(&format!("</li></{}>", done.tag()));
        }
        match open.last().copied() {
            Some((same, open_kind)) if same == indent && open_kind == kind => {
                out.html.push_str("</li>")
            }
            Some((same, open_kind)) if same == indent => {
                open.pop();
                out.html
                    .push_str(&format!("</li></{}><{}>", open_kind.tag(), kind.tag()));
                open.push((indent, kind));
            }
            _ => {
                out.html.push_str(&format!("<{}>", kind.tag()));
                open.push((indent, kind));
            }
        }
        let (html, plain) = inline(text);
        out.html.push_str(&format!("<li>{html}"));
        piece(out, plain);
        next += 1;
    }
    while let Some((_, kind)) = open.pop() {
        out.html.push_str(&format!("</li></{}>", kind.tag()));
    }
    next
}

/// What can stand within a line.
#[derive(Clone, Copy)]
pub(crate) enum Token<'a> {
    /// The words between the marks (`tokens`).
    Plain(&'a str),
    Code(&'a str),
    Strong(&'a str),
    Em(&'a str),
    Link {
        words: &'a str,
        address: &'a str,
    },
    /// A link's words alone.
    Words(&'a str),
    Address(&'a str),
}

/// A line in its pieces, for whoever writes it in a way of their own. `depth`: how many marks it already stands within.
pub(crate) fn tokens(text: &str, depth: usize) -> Vec<Token<'_>> {
    let (mut out, mut run, mut at) = (Vec::new(), 0, 0);
    while at < text.len() {
        let Some((token, used)) = token(text, at, depth) else {
            at += text[at..].chars().next().map_or(1, char::len_utf8);
            continue;
        };
        if run < at {
            out.push(Token::Plain(&text[run..at]));
        }
        out.push(token);
        at += used;
        run = at;
    }
    if run < text.len() {
        out.push(Token::Plain(&text[run..]));
    }
    out
}

/// A line's HTML, and its words as the editor shows them.
fn inline(text: &str) -> (String, String) {
    let mut html = String::new();
    let mut plain = String::new();
    write_inline(text, &mut html, &mut plain, 0);
    (html, plain)
}

fn write_inline(text: &str, html: &mut String, plain: &mut String, depth: usize) {
    let mut run = 0;
    let mut at = 0;
    while at < text.len() {
        if let Some((token, used)) = token(text, at, depth) {
            html.push_str(&escape(&text[run..at]));
            plain.push_str(&text[run..at]);
            match token {
                Token::Plain(words) => {
                    html.push_str(&escape(words));
                    plain.push_str(words);
                }
                Token::Code(code) => {
                    html.push_str(&format!("<code>{}</code>", escape(code)));
                    plain.push_str(code);
                }
                Token::Strong(inner) => {
                    html.push_str("<strong>");
                    write_inline(inner, html, plain, depth + 1);
                    html.push_str("</strong>");
                }
                Token::Em(inner) => {
                    html.push_str("<em>");
                    write_inline(inner, html, plain, depth + 1);
                    html.push_str("</em>");
                }
                Token::Link { words, address } => {
                    html.push_str(&format!("<a href=\"{}\">", escape(address)));
                    write_inline(words, html, plain, depth + 1);
                    html.push_str("</a>");
                }
                Token::Words(words) => write_inline(words, html, plain, depth + 1),
                Token::Address(address) => {
                    html.push_str(&format!("<a href=\"{0}\">{0}</a>", escape(address)));
                    plain.push_str(address);
                }
            }
            at += used;
            run = at;
            continue;
        }
        at += text[at..].chars().next().map_or(1, char::len_utf8);
    }
    html.push_str(&escape(&text[run..]));
    plain.push_str(&text[run..]);
}

/// The token that starts at `at`, with how many bytes it takes.
fn token(text: &str, at: usize, depth: usize) -> Option<(Token<'_>, usize)> {
    let rest = &text[at..];
    let before = text[..at].chars().next_back();
    if let Some(inner) = rest.strip_prefix('`') {
        let end = inner.find('`')?;
        return (end > 0).then(|| (Token::Code(&inner[..end]), end + 2));
    }
    if depth < MAX_DEPTH {
        for mark in ["**", "__"] {
            if let Some(inner) = rest.strip_prefix(mark) {
                let end = inner.find(mark)?;
                let words = &inner[..end];
                if !words.trim().is_empty() && !words.starts_with(' ') && !words.ends_with(' ') {
                    return Some((Token::Strong(words), end + 4));
                }
                return None;
            }
        }
        for mark in ['*', '_'] {
            if let Some(inner) = rest.strip_prefix(mark) {
                // An underscore within a word (`snake_case`) is a letter of it.
                if mark == '_' && before.is_some_and(char::is_alphanumeric) {
                    return None;
                }
                let end = inner.find(mark)?;
                let words = &inner[..end];
                let after = inner[end + 1..].chars().next();
                if words.trim().is_empty()
                    || words.starts_with(' ')
                    || (mark == '_' && after.is_some_and(char::is_alphanumeric))
                {
                    return None;
                }
                return Some((Token::Em(words), end + 2));
            }
        }
    }
    if let Some(inner) = rest.strip_prefix('[') {
        let close = inner.find("](")?;
        let tail = &inner[close + 2..];
        // The address may hold parentheses of its own, in pairs.
        let mut open = 0_usize;
        let end = tail.char_indices().find_map(|(at, c)| match c {
            '(' => {
                open += 1;
                None
            }
            ')' if open == 0 => Some(at),
            ')' => {
                open -= 1;
                None
            }
            _ => None,
        })?;
        let (words, address) = (&inner[..close], tail[..end].trim());
        if words.is_empty() {
            return None;
        }
        // A link to what is not a web page or a mail address is its words alone.
        let token = if safe_address(address) {
            Token::Link { words, address }
        } else {
            Token::Words(words)
        };
        return Some((token, close + end + 4));
    }
    if let Some(inner) = rest.strip_prefix('<') {
        let end = inner.find('>')?;
        let address = &inner[..end];
        return (safe_address(address) && !address.contains(char::is_whitespace))
            .then(|| (Token::Address(address), end + 2));
    }
    if (rest.starts_with("https://") || rest.starts_with("http://"))
        && before.is_none_or(|c| c.is_whitespace() || c == '(')
    {
        let end = rest
            .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"'))
            .unwrap_or(rest.len());
        let address = rest[..end].trim_end_matches(['.', ',', ';', ':', '!', '?', ')']);
        return (address.len() > "https://".len())
            .then_some((Token::Address(address), address.len()));
    }
    None
}

fn safe_address(address: &str) -> bool {
    let lower = address.to_ascii_lowercase();
    ["https://", "http://", "mailto:"]
        .iter()
        .any(|scheme| lower.starts_with(scheme) && lower.len() > scheme.len())
}

pub(crate) fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests;
