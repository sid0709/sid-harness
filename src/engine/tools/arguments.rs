//! The arguments of a call as the model writes them: a JSON object, encoded as a string within its reply. What has several lines
//! or signs of its own (a program, a document) is to be escaped twice there, and now and then it is escaped once: the object then
//! holds bare line breaks and backslashes, which JSON does not take, though nothing in it is in doubt.

use serde_json::Value;

/// The object the words hold; none when they hold no object, however they are read.
pub(super) fn object(words: &str) -> Option<Value> {
    let read = |words: &str| serde_json::from_str::<Value>(words).ok().filter(Value::is_object);
    read(words).or_else(|| read(&escaped(words))).or_else(|| read(&closed(&escaped(words))))
}

/// The same words with the brackets closed that are open at their end: a model counts the quotes of a long program right and leaves the
/// last bracket out. Words that end inside a string stay as they are, for what is missing there is not known.
fn closed(words: &str) -> String {
    let (mut open, mut within, mut signs) = (Vec::new(), false, words.chars());
    while let Some(sign) = signs.next() {
        match sign {
            '"' => within = !within,
            '\\' if within => drop(signs.next()),
            '{' if !within => open.push('}'),
            '[' if !within => open.push(']'),
            '}' | ']' if !within => drop(open.pop()),
            _ => {}
        }
    }
    if within { words.to_owned() } else { words.chars().chain(open.into_iter().rev()).collect() }
}

/// The same words with what stands bare in their strings escaped: a line break or another control sign, and a backslash that
/// begins no escape of JSON (`\d`, or one at the end of a line).
fn escaped(words: &str) -> String {
    let mut out = String::with_capacity(words.len() + 64);
    let mut signs = words.chars().peekable();
    let mut within = false;
    while let Some(sign) = signs.next() {
        match sign {
            '"' => within = !within,
            '\\' if within => {
                let mut ahead = signs.clone();
                let escapes = match ahead.next() {
                    Some('u') => ahead.take(4).filter(char::is_ascii_hexdigit).count() == 4,
                    next => next.is_some_and(|next| "\"\\/bfnrt".contains(next)),
                };
                match signs.next_if(|_| escapes) {
                    Some(next) => out.extend(['\\', next]),
                    None => out.push_str("\\\\"),
                }
                continue;
            }
            sign if within && sign.is_control() => {
                out.push_str(&format!("\\u{:04x}", sign as u32));
                continue;
            }
            _ => {}
        }
        out.push(sign);
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_program_whose_lines_were_escaped_once_is_read_as_it_was_meant() {
        let once = "{\"code\": \"import re\n\tprint(re.findall('\\d+', \\\"a 1\\\"))\n\", \"seconds\": 5}";
        assert!(serde_json::from_str::<Value>(once).is_err(), "it is no JSON as it stands");
        assert_eq!(object(once), Some(json!({"code": "import re\n\tprint(re.findall('\\d+', \"a 1\"))\n", "seconds": 5})));
        // A backslash at the end of a line carries the line on.
        assert_eq!(object("{\"code\":\"a = 1 + \\\n2\"}"), Some(json!({"code": "a = 1 + \\\n2"})));
        assert_eq!(object("{\"code\":\"tex = '\\usual \\u00e9'\n\"}"), Some(json!({"code": "tex = '\\usual é'\n"})));
        // What is no JSON for another reason stays none, and a sign that begins an escape of its own stays one.
        assert_eq!(object("{\"code\": print(1)\n}"), None);
        assert_eq!(object("{\"code\":\"a\\tb \\\\ \\\"c\\\"\n\"}"), Some(json!({"code": "a\tb \\ \"c\"\n"})));
        // Between the strings a line break is JSON's own.
        assert_eq!(object("{\n \"a\":\r\n \"b\nc\"\n}"), Some(json!({"a": "b\nc"})));
    }

    /// A run wrote a program into the call and left out the last bracket, twice, and was told only that it was no object (2026-12-28).
    #[test]
    fn a_call_that_leaves_out_its_last_brackets_is_read_with_them() {
        assert_eq!(object("{\"code\":\"print('{')\\nprint(\\\"}\\\")\""), Some(json!({"code": "print('{')\nprint(\"}\")"})));
        assert_eq!(object("{\"code\":\"a\n[1\",\"files\":[\"b\""), Some(json!({"code": "a\n[1", "files": ["b"]})));
    }

    #[test]
    fn what_is_json_is_taken_as_it_is_and_what_holds_no_object_is_none() {
        assert_eq!(object(r#"{"code":"print(\"a\\nb\")\nprint(2)","path":"C:\\new"}"#), Some(json!({"code": "print(\"a\\nb\")\nprint(2)", "path": "C:\\new"})));
        assert_eq!(object("{}"), Some(json!({})));
        for none in ["", "[1]", "\"code\"", "print(1)", "{\"code\": \"print(\"a\")\"}", "{\"code\": \"never closed", "{\"code\": \"\\"] {
            assert_eq!(object(none), None, "{none}");
        }
    }
}
