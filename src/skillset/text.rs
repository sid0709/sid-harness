//! Reading what a site's pages hold as text: the JSON a page sets in its scripts, HTML entities, tags taken out, and the
//! parts of an address.

use serde_json::Value;

/// The JSON value that follows the first `marker` in `text` (`var ytInitialData = {…};`): an object or an array, read to the
/// bracket that closes it, outside its strings.
pub fn json_after(text: &str, marker: &str) -> Option<Value> {
    let start = text.find(marker)? + marker.len();
    let rest = text[start..].trim_start();
    let end = closing(rest)?;
    serde_json::from_str(&rest[..end]).ok()
}

/// The length of the object or array `text` begins with, to its closing bracket.
pub fn closing(text: &str) -> Option<usize> {
    let open = text.chars().next()?;
    if open != '{' && open != '[' {
        return None;
    }
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (at, c) in text.char_indices() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' => quote = Some(c),
            '{' | '[' => depth += 1,
            '}' | ']' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(at + c.len_utf8());
                }
            }
            _ => {}
        }
    }
    None
}

/// A JavaScript text in quotes of the kind `quote`, from just after the opening one: its escapes (`\x5b`, `\/`, `\'`) read, up to the
/// closing one.
pub fn js_text(rest: &str, quote: char) -> Option<String> {
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            c if c == quote => return Some(out),
            '\\' => {
                let escaped = chars.next()?;
                match escaped {
                    'x' | 'u' => {
                        let digits: String = chars.by_ref().take(if escaped == 'x' { 2 } else { 4 }).collect();
                        out.push(char::from_u32(u32::from_str_radix(&digits, 16).ok()?)?);
                    }
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    'r' => out.push('\r'),
                    'b' => out.push('\u{8}'),
                    'f' => out.push('\u{c}'),
                    other => out.push(other),
                }
            }
            other => out.push(other),
        }
    }
    None
}

/// HTML's character references as the characters they stand for: the named ones a page's text uses, and every number.
pub fn decode_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest[1..].find(';').map(|end| end + 1).filter(|end| *end <= 12);
        let decoded = end.and_then(|end| entity(&rest[1..end]).map(|c| (c, end)));
        match decoded {
            Some((c, end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn entity(name: &str) -> Option<char> {
    if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => number.parse().ok()?,
        };
        return char::from_u32(code);
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "ndash" => '–',
        "mdash" => '—',
        "hellip" => '…',
        "rsquo" => '’',
        "lsquo" => '‘',
        "rdquo" => '”',
        "ldquo" => '“',
        "middot" => '·',
        "copy" => '©',
        "reg" => '®',
        "trade" => '™',
        _ => return None,
    })
}

/// The text of an HTML fragment: its tags taken out (a line break for `<br>` and the end of a block), its references
/// decoded, and its spaces brought together.
pub fn html_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        let Some(end) = rest[at..].find('>') else {
            rest = &rest[at..];
            break;
        };
        let tag = rest[at + 1..at + end].trim_start_matches('/').to_ascii_lowercase();
        let name: String = tag.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
        if matches!(name.as_str(), "br" | "p" | "div" | "li" | "tr" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6") {
            out.push('\n');
        }
        rest = &rest[at + end + 1..];
    }
    out.push_str(rest);
    let decoded = decode_entities(&out);
    decoded
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// A value for an address's query, every character but the unreserved ones written as `%XX`.
pub fn encode(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes()).collect::<String>().replace('+', "%20")
}

/// The value of `name` in an address's query or fragment (`gid=0`, `#gid=0`).
pub fn query_value(url: &str, name: &str) -> Option<String> {
    let parsed = url::Url::parse(url).ok()?;
    let from_query = parsed.query_pairs().find(|(key, _)| key == name).map(|(_, value)| value.into_owned());
    from_query.or_else(|| {
        let fragment = parsed.fragment()?;
        url::form_urlencoded::parse(fragment.as_bytes()).find(|(key, _)| key == name).map(|(_, value)| value.into_owned())
    })
}

/// Every object under `value` that holds `key`, depth first, with what `key` holds.
pub fn every<'v>(value: &'v Value, key: &str, out: &mut Vec<&'v Value>) {
    match value {
        Value::Object(map) => {
            for (name, inner) in map {
                if name == key {
                    out.push(inner);
                } else {
                    every(inner, key, out);
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|item| every(item, key, out)),
        _ => {}
    }
}

/// A number a script passed, or `default` when it passed none; an error for anything else.
pub fn number_arg(value: Option<&Value>, name: &str, default: u64) -> Result<u64, String> {
    match value {
        None | Some(Value::Null) => Ok(default),
        Some(value) => value.as_u64().or_else(|| value.as_f64().filter(|n| *n >= 0.0).map(|n| n as u64)).ok_or_else(|| format!("{name} must be a number")),
    }
}

/// A string a script passed; an error naming `name` when there is none.
pub fn text_arg<'v>(value: Option<&'v Value>, name: &str) -> Result<&'v str, String> {
    value.and_then(Value::as_str).map(str::trim).filter(|text| !text.is_empty()).ok_or_else(|| format!("{name} is missing: pass it as text"))
}

/// The addresses of a field: one, several with commas, or a list.
pub fn addresses(value: Option<&Value>, field: &str) -> Result<Vec<String>, String> {
    let given: Vec<&str> = match value {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::String(text)) => text.split(',').collect(),
        Some(Value::Array(items)) => items.iter().map(|item| item.as_str().ok_or(format!("{field} must hold addresses"))).collect::<Result<_, _>>()?,
        Some(_) => return Err(format!("{field} must be an address or a list of them")),
    };
    given
        .into_iter()
        .map(str::trim)
        .filter(|one| !one.is_empty())
        .map(|one| {
            let plain = one.split_once('@').is_some_and(|(name, host)| !name.is_empty() && host.contains('.') && !host.contains('@'));
            if plain && !one.contains(|c: char| c.is_whitespace() || "<>\",;".contains(c)) {
                Ok(one.to_string())
            } else {
                Err(format!("{one:?} is not an address: give name@example.com alone"))
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_json_a_page_sets_is_read_to_its_closing_bracket_outside_its_strings() {
        let page = r#"<script>var ytInitialData = {"a":"}{","b":[1,{"c":"\"]"}]};var other = 1;</script>"#;
        assert_eq!(json_after(page, "var ytInitialData = ").unwrap(), serde_json::json!({"a": "}{", "b": [1, {"c": "\"]"}]}));
        assert!(json_after(page, "var missing = ").is_none());
    }

    #[test]
    fn html_is_read_as_its_text() {
        assert_eq!(decode_entities("Tom &amp; Jerry &lt;3 &#39;x&#x27; &unknown; &"), "Tom & Jerry <3 'x' &unknown; &");
        assert_eq!(html_text("<p>Hello <b>you</b></p><p>Second&nbsp;line<br>third</p>"), "Hello you\nSecond line\nthird");
    }

    #[test]
    fn a_text_of_a_script_is_read_with_its_escapes_to_its_closing_quote() {
        assert_eq!(js_text(r#"Q1 \x26 \x22Q2\x22 \u00e9t\u00e9", gid: "0""#, '"').as_deref(), Some("Q1 & \"Q2\" été"));
        assert_eq!(js_text(r"it\'s'", '\'').as_deref(), Some("it's"));
        assert!(js_text("no end", '"').is_none());
    }

    #[test]
    fn an_address_gives_its_query_and_fragment_values() {
        assert_eq!(query_value("https://docs.google.com/spreadsheets/d/x/edit#gid=42", "gid").as_deref(), Some("42"));
        assert_eq!(query_value("https://docs.google.com/spreadsheets/d/x/edit?gid=7#gid=42", "gid").as_deref(), Some("7"));
        assert_eq!(encode("a b/c?d=é"), "a%20b%2Fc%3Fd%3D%C3%A9");
    }
}
