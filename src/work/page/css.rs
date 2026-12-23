//! The style sheets of a page as they hold on paper: the rules, in the order they are written, and what is said of the paper
//! itself. What is not read here is left out, as a browser leaves out what it does not know.

use std::rc::Rc;

use super::select::Selector;

/// How wide a page is taken for the rules that ask, in CSS pixels: a sheet of letter paper within a browser's own margins.
const WIDE: f32 = 740.;

/// One thing said of how an element looks: `color: red`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Set {
    pub(crate) name: String,
    pub(crate) value: String,
    pub(crate) important: bool,
}

#[derive(Debug)]
pub(crate) struct Rule {
    pub(crate) chosen: Selector,
    pub(crate) sets: Rc<[Set]>,
}

#[derive(Debug, Default)]
pub(crate) struct Css {
    pub(crate) rules: Vec<Rule>,
    /// What `@page` says.
    pub(crate) paper: Vec<Set>,
    /// What stands at the paper's edges on every page, by the edge (`bottom-center`).
    pub(crate) edges: Vec<(String, Vec<Set>)>,
}

impl Css {
    /// Reads a style sheet after those read before it. `media` is what it is for, as its element says.
    pub(crate) fn read(&mut self, sheet: &str, media: &str) {
        if is_for_paper(media) {
            self.rules(&without_comments(sheet));
        }
    }

    fn rules(&mut self, text: &str) {
        for (head, body) in statements(text) {
            let Some(body) = body else { continue };
            let Some(at) = head.strip_prefix('@') else {
                let sets: Rc<[Set]> = sets(body).into();
                let chosen = split(head, ',').into_iter().filter_map(Selector::read);
                self.rules.extend(chosen.map(|chosen| Rule { chosen, sets: sets.clone() }));
                continue;
            };
            let (kind, what) = at.split_once(|sign: char| sign.is_whitespace() || sign == '(').map_or((at, ""), |(kind, _)| (kind, at[kind.len()..].trim()));
            match kind.to_ascii_lowercase().as_str() {
                "media" if is_for_paper(what) => self.rules(body),
                // What is for browsers that lack something is not for one that has it.
                "supports" if what.to_ascii_lowercase().starts_with("not") => {}
                "supports" | "layer" | "container" => self.rules(body),
                // `@page :first` and pages by name are for some of the pages, and a document has one paper here.
                "page" if what.is_empty() => self.paper(body),
                _ => {}
            }
        }
    }

    fn paper(&mut self, body: &str) {
        self.paper.extend(sets(body));
        for (head, inner) in statements(body) {
            if let (Some(edge), Some(inner)) = (head.strip_prefix('@'), inner) {
                self.edges.push((edge.trim().to_ascii_lowercase(), sets(inner)));
            }
        }
    }
}

/// What a block, or an element's own `style`, says: `name: value`, one after another.
pub(crate) fn sets(body: &str) -> Vec<Set> {
    let said = statements(body).into_iter().filter(|(_, inner)| inner.is_none());
    said.filter_map(|(said, _)| {
        let (name, value) = said.split_once(':')?;
        let name = name.trim();
        // A property of the page's own is told by its letters, capitals too.
        let name = if name.starts_with("--") { name.to_owned() } else { name.to_ascii_lowercase() };
        let value = value.trim();
        let plain = value.rsplit_once('!').filter(|(_, word)| word.trim().eq_ignore_ascii_case("important")).map(|(value, _)| value.trim());
        Some(Set { name, value: plain.unwrap_or(value).to_owned(), important: plain.is_some() })
    })
    .collect()
}

/// Each part of a sheet or a block: one that ends with `;`, or a head and what is in its braces.
fn statements(text: &str) -> Vec<(&str, Option<&str>)> {
    let mut out = Vec::new();
    let (mut from, mut inside) = (0, None);
    let mut deep = 0;
    scan(text, |at, sign, round| match sign {
        '{' if round == 0 => {
            if deep == 0 {
                inside = Some(at);
            }
            deep += 1;
        }
        '}' if deep > 0 => {
            deep -= 1;
            if deep == 0 && let Some(open) = inside.take() {
                out.push((text[from..open].trim(), Some(&text[open + 1..at])));
                from = at + 1;
            }
        }
        // One closed that was never opened: what comes after it is read on its own.
        '}' => from = at + 1,
        ';' if deep == 0 && round == 0 => {
            out.push((text[from..at].trim(), None));
            from = at + 1;
        }
        _ => {}
    });
    match inside {
        // A block that is not closed goes to the end.
        Some(open) => out.push((text[from..open].trim(), Some(&text[open + 1..]))),
        None => out.push((text[from..].trim(), None)),
    }
    out.retain(|(head, inner)| !head.is_empty() || inner.is_some());
    out
}

/// The parts of a text between these marks, those within brackets and quotes aside.
pub(crate) fn split(text: &str, mark: char) -> Vec<&str> {
    let mut out = Vec::new();
    let mut from = 0;
    scan(text, |at, sign, round| {
        if sign == mark && round == 0 {
            out.push(text[from..at].trim());
            from = at + sign.len_utf8();
        }
    });
    out.push(text[from..].trim());
    out
}

/// The words of a value, those within brackets and quotes together.
pub(crate) fn words(text: &str) -> Vec<&str> {
    let spaced = |sign: char| if sign.is_whitespace() { ' ' } else { sign };
    let mut out = Vec::new();
    let mut from = 0;
    scan(text, |at, sign, round| {
        if spaced(sign) == ' ' && round == 0 {
            out.push(&text[from..at]);
            from = at + sign.len_utf8();
        }
    });
    out.push(&text[from..]);
    out.retain(|word| !word.is_empty());
    out
}

/// The words in quotes that a style sheet puts somewhere: `"Page " "\2014"`. None when it says anything besides words.
pub(crate) fn quoted(content: &str) -> Option<String> {
    let mut out = String::new();
    let mut signs = content.trim().chars().peekable();
    signs.peek().filter(|sign| "\"'".contains(**sign))?;
    while let Some(quote) = signs.find(|sign| !sign.is_whitespace()) {
        if !"\"'".contains(quote) {
            return None;
        }
        loop {
            match signs.next()? {
                sign if sign == quote => break,
                '\\' => {
                    let mut code = String::new();
                    while let Some(digit) = signs.next_if(|sign| sign.is_ascii_hexdigit() && code.len() < 6) {
                        code.push(digit);
                    }
                    if code.is_empty() {
                        out.extend(signs.next());
                    } else {
                        // One space after the number is its end, and no sign of the words.
                        signs.next_if(|sign| *sign == ' ');
                        out.extend(u32::from_str_radix(&code, 16).ok().and_then(char::from_u32));
                    }
                }
                sign => out.push(sign),
            }
        }
    }
    Some(out)
}

/// Goes over the signs that are not in quotes, with how many round and square brackets each is in.
fn scan(text: &str, mut each: impl FnMut(usize, char, usize)) {
    let (mut quote, mut round, mut escaped) = (None, 0usize, false);
    for (at, sign) in text.char_indices() {
        if std::mem::take(&mut escaped) {
            continue;
        }
        match (quote, sign) {
            (_, '\\') => escaped = true,
            (Some(open), sign) if sign == open => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(sign),
            (None, '(' | '[') => round += 1,
            (None, ')' | ']') => round = round.saturating_sub(1),
            // A bracket that is never closed does not take the rest of the sheet with it.
            (None, '{' | '}') => {
                round = 0;
                each(at, sign, 0);
            }
            (None, sign) => each(at, sign, round),
        }
    }
}

fn without_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("/*") {
        out.push_str(before);
        out.push(' ');
        rest = after.split_once("*/").map_or("", |(_, rest)| rest);
    }
    out.push_str(rest);
    // The marks old pages hide their sheets with.
    out.replace("<!--", " ").replace("-->", " ")
}

/// Whether what is for this media holds on paper.
fn is_for_paper(media: &str) -> bool {
    let media = media.to_ascii_lowercase();
    media.trim().is_empty() || split(&media, ',').into_iter().any(holds)
}

fn holds(query: &str) -> bool {
    let query = query.trim();
    let (not, query) = query.strip_prefix("not ").map_or((false, query), |query| (true, query));
    let every = words(query.strip_prefix("only ").unwrap_or(query)).into_iter().filter(|word| *word != "and").all(|word| {
        let Some(asked) = word.strip_prefix('(').and_then(|word| word.strip_suffix(')')) else { return matches!(word, "print" | "all") };
        let (name, value) = asked.split_once(':').map_or((asked.trim(), ""), |(name, value)| (name.trim(), value.trim()));
        let wide = || {
            let number = value.trim_end_matches(|sign: char| sign.is_ascii_alphabetic());
            let times = if value.ends_with("em") { 16. } else { 1. };
            number.parse::<f32>().ok().map(|number| number * times)
        };
        match name {
            "min-width" => wide().is_some_and(|least| WIDE >= least),
            "max-width" => wide().is_some_and(|most| WIDE <= most),
            "prefers-color-scheme" => value == "light",
            _ => false,
        }
    });
    every != not
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(sets: &[Set]) -> String {
        sets.iter().map(|set| format!("{}={}{}", set.name, set.value, if set.important { "!" } else { "" })).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn a_sheet_is_read_with_its_quotes_brackets_comments_and_nested_blocks() {
        let mut css = Css::default();
        css.read(
            "/* a { } */ @import url(x.css); a, .b > i { color : Red !important; background:url(data:image/png;base64,AA==); --Main: #123 }\n\
             li::before{content:\"; } a\"} p{color:blue;&:hover{color:red}font-weight:bold}",
            "",
        );
        assert_eq!(css.rules.iter().map(|rule| said(&rule.sets)).collect::<Vec<_>>(), [
            "color=Red! background=url(data:image/png;base64,AA==) --Main=#123",
            "color=Red! background=url(data:image/png;base64,AA==) --Main=#123",
            "content=\"; } a\"",
            "color=blue font-weight=bold",
        ]);
        assert_eq!(said(&sets("color:red;; font: 10pt/1.4 'A; B', serif ;")), "color=red font=10pt/1.4 'A; B', serif");
        assert_eq!(words("1px solid rgba(0, 0, 0, .5)"), ["1px", "solid", "rgba(0, 0, 0, .5)"]);
        for broken in ["a{", "}", "a{b:c", "@media print{a{b:c}", "{{{", "a{b:url(}", "\"", "a:b"] {
            Css::default().read(broken, "");
        }
    }

    #[test]
    fn only_what_holds_on_paper_is_taken() {
        let rules = |sheet: &str, media: &str| {
            let mut css = Css::default();
            css.read(sheet, media);
            css.rules.len()
        };
        assert_eq!([rules("a{b:c}", "print"), rules("a{b:c}", "screen"), rules("a{b:c}", "screen, print"), rules("a{b:c}", "not screen")], [1, 0, 1, 1]);
        assert_eq!(rules("@media screen{a{b:c}} @media print{a{b:c} @supports (display:grid){a{b:c}}}", ""), 2);
        assert_eq!(rules("@media (max-width:600px){a{b:c}} @media only screen and (min-width:10px){a{b:c}} @media (min-width:40em){a{b:c}}", ""), 1);
        assert_eq!(rules("@supports not (display:grid){a{b:c}} @supports (display:grid) and (not (display:none)){a{b:c}}", ""), 1);
        assert_eq!(rules("@media (prefers-color-scheme:dark){a{b:c}} @keyframes x{from{a:b}} @font-face{src:url(x)}", ""), 0);
    }

    #[test]
    fn what_is_said_of_the_paper_is_kept_apart() {
        let mut css = Css::default();
        css.read("@page{size:A4 landscape;margin:1in; @bottom-center{content:\"Page \" counter(page)} orphans:2} @page :first{margin:0}", "");
        assert_eq!(said(&css.paper), "size=A4 landscape margin=1in orphans=2");
        assert_eq!(css.edges.iter().map(|(edge, sets)| format!("{edge}: {}", said(sets))).collect::<Vec<_>>(), ["bottom-center: content=\"Page \" counter(page)"]);
    }
}
