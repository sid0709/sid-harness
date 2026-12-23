//! The program in a call, as it was meant: a model puts it under another name, in a fence as in an answer, as a list of lines,
//! or with the ends of its lines escaped once too often.

use serde_json::Value;

/// The names a program is found under, the asked one first.
const NAMES: [&str; 6] = ["code", "source", "script", "program", "python", "text"];

/// The program the arguments hold; none when they hold none.
pub(super) fn of(arguments: &Value) -> Option<String> {
    let found = NAMES.iter().find_map(|name| match arguments.get(name)? {
        Value::String(program) => Some(program.clone()),
        Value::Array(lines) => lines.iter().map(|line| line.as_str().map(|line| line.trim_end_matches('\n'))).collect::<Option<Vec<_>>>().map(|lines| lines.join("\n")),
        _ => None,
    });
    found.map(|program| with_its_lines(unfenced(&program))).filter(|program| !program.trim().is_empty())
}

/// The program without the fence around it.
fn unfenced(program: &str) -> &str {
    let Some(fenced) = program.trim().strip_prefix("```") else { return program };
    // The rest of the first line names the language.
    let body = fenced.split_once('\n').map_or("", |(_, body)| body);
    body.strip_suffix("```").unwrap_or(body)
}

/// The program with its lines apart. On one line of a program a backslash stands only in strings; one outside them says that the
/// program was escaped once too often.
fn with_its_lines(program: &str) -> String {
    let program = program.trim_end();
    if program.contains('\n') {
        return program.to_owned();
    }
    let (mut out, mut quote, mut outside) = (String::new(), None, false);
    let mut signs = program.chars();
    while let Some(sign) = signs.next() {
        match (sign, quote) {
            ('\\', None) => {
                outside = true;
                match signs.next() {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('r') | None => {}
                    Some(next) => out.push(next),
                }
                continue;
            }
            ('\\', Some(_)) => {
                out.push(sign);
                out.extend(signs.next());
                continue;
            }
            ('"' | '\'', None) => quote = Some(sign),
            (sign, Some(open)) if sign == open => quote = None,
            _ => {}
        }
        out.push(sign);
    }
    if !outside {
        return program.to_owned();
    }
    // With its quotes escaped too, all of it was: it is what stands in a string of JSON.
    let all = program.contains("\\\"").then(|| serde_json::from_str(&format!("\"{program}\"")).ok()).flatten();
    all.unwrap_or(out)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_program_is_found_however_the_call_holds_it() {
        let program = "import csv\nprint(1)";
        for call in [
            json!({"code": program}),
            json!({"script": program}),
            json!({"code": null, "source": program}),
            json!({"code": ["import csv", "print(1)"]}),
            json!({"code": ["import csv\n", "print(1)\n"]}),
            json!({"code": "```python\nimport csv\nprint(1)\n```"}),
            json!({"code": "\n```\nimport csv\nprint(1)```\n"}),
            json!({"code": "```py\nimport csv\nprint(1)"}),
        ] {
            assert_eq!(of(&call).as_deref(), Some(program), "{call}");
        }
        for none in [json!({}), json!({"code": "  \n"}), json!({"code": 5}), json!({"code": "```python\n```"}), json!({"code": [1, 2]})] {
            assert_eq!(of(&none), None, "{none}");
        }
        // A fence within a program is its own.
        let writes = "open('a.md', 'w').write('''```\ncode\n```''')";
        assert_eq!(of(&json!({"code": writes})).as_deref(), Some(writes));
    }

    #[test]
    fn lines_escaped_once_too_often_are_set_apart() {
        let read = |program: &str| of(&json!({"code": program})).unwrap();
        assert_eq!(read(r"import csv\nif True:\n\tprint(1)\n"), "import csv\nif True:\n\tprint(1)\n");
        assert_eq!(read(r#"import csv\nprint("a\nb")"#), "import csv\nprint(\"a\\nb\")", "what a string holds is its own");
        assert_eq!(read(r#"import csv\nprint(\"a\\nb\", 'c')"#), "import csv\nprint(\"a\\nb\", 'c')", "all of it was escaped");
        assert_eq!(read(r#"say = \"it's\\n\"\nprint(say)"#), "say = \"it's\\n\"\nprint(say)", "all of it, a quote alone in it as well");
        // One line is one line, whatever its strings hold.
        for one in [r#"print("a\nb")"#, r#"print('say \"hi\"\n')"#, r#"print('it\'s\n', "\"x\"")"#, r"print('\\'.join(['a', 'b']))"] {
            assert_eq!(read(one), one);
        }
        // A program with lines of its own is as it was meant.
        let own = "a = 'x' + \\\n    'y'";
        assert_eq!(read(own), own);
    }
}
