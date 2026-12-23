//! The arguments of a call as the model writes them: a JSON object, encoded as a string within its reply. What has several lines
//! or signs of its own (a program, a document) is to be escaped twice there, and now and then it is escaped once: the object then
//! holds bare line breaks and backslashes, which JSON does not take, though nothing in it is in doubt.

use serde_json::Value;

/// The object the words hold; none when they hold no object, however they are read.
pub(super) fn object(words: &str) -> Option<Value> {
    let read = |words: &str| serde_json::from_str::<Value>(words).ok().filter(Value::is_object);
    read(words).or_else(|| read(&escaped(words)))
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

    #[test]
    fn what_is_json_is_taken_as_it_is_and_what_holds_no_object_is_none() {
        assert_eq!(object(r#"{"code":"print(\"a\\nb\")\nprint(2)","path":"C:\\new"}"#), Some(json!({"code": "print(\"a\\nb\")\nprint(2)", "path": "C:\\new"})));
        assert_eq!(object("{}"), Some(json!({})));
        for none in ["", "[1]", "\"code\"", "print(1)", "{\"code\": \"print(\"a\")\"}", "{\"code\": \"never closed", "{\"code\": \"\\"] {
            assert_eq!(object(none), None, "{none}");
        }
    }
}
