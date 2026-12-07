//! The checks the model writes on an action in DOM mode in a short form instead of a sentence, and how they reach the
//! decision model. The harness judges none of them: the decision model (Jev) reads each against the screen or the
//! page map and says whether it holds (`verify.rs`). What this module does is read the short form, bind it to the
//! control it names so that it holds on a later map, say it in words (`sentence`), and report what the page map holds
//! of the control it names (`reading`), as evidence to read, never as a verdict. A word the page map holds is not
//! compared with a word the model wrote here: whether "Dubai" is what a box that reads "Dubai, Dubai Emirate" holds, or
//! a checkbox the map gives no state is ticked, is a question for the decision model.
//!
//! As the model writes them, naming a node by its number on the map it was shown:
//!
//! ```text
//! [12] checked          [12] unchecked         [12] focused         [12] gone
//! [12] value="laptop"   url~="/results"        exists "Thank you"
//! ```
//!
//! A number is only good on the map it came from: the next look numbers the page afresh. So
//! before the plan goes out, `bind` turns the number into the node's role and name
//! (`[radio "Work, academic visit or business"] checked`), which the next map is searched for, to be shown to the
//! decision model beside the check. Nodes alike (the eight unnamed boxes of a code, the checkbox of each of three jobs)
//! are told apart by the part of the page they sit in and their place there (`[checkbox "I currently work here" in
//! "Work Experience 2"] checked`, `[textbox "" #3] focused`): searched by role and name alone, the first of them was
//! found whichever the model meant, and a code typed right was reported as not there.
//! A check in other words than these is a sentence of the model's own, and the decision model reads it as it is.

use crate::observe::Focus;
use crate::page::{PageMap, PageNode};

/// What the check asks of the page.
#[derive(Clone, Debug, PartialEq)]
pub enum Test {
    Checked(bool),
    Value(String),
    /// The control holds what was typed into it, in the way the page writes it (`value~="1"` is met by
    /// "01", a phone number by its mask): the check the harness derives for typing that had none.
    Typed(String),
    Focused,
    /// The node is no longer on the page (a dialog closed, a banner dismissed).
    Gone,
    /// The address holds the text.
    Url(String),
    /// Some node's name holds the text.
    Exists(String),
}

/// The node a check names, as the map it was bound on described it.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeRef {
    pub role: String,
    pub name: String,
    /// The labelled part of the page it sat in, when it had twins elsewhere (`PageMap::identity`);
    /// empty when any will do.
    pub section: String,
    /// Its place among the nodes with the same role, name and section, counted from 1, when there
    /// were several there on the map it was bound on. Without one, the first is meant.
    pub nth: Option<usize>,
}

/// One check, in the harness's short form.
#[derive(Clone, Debug, PartialEq)]
pub struct Check {
    /// The node named: by number before `bind`, by role and name after.
    pub node: Option<Node>,
    pub test: Test,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Number(u32),
    Ref(NodeRef),
}

impl Check {
    /// Reads a check in the harness's words; `None` for one in the model's own.
    pub fn parse(text: &str) -> Option<Check> {
        let text = text.trim();
        if let Some(rest) = text.strip_prefix('[') {
            let end = rest.find(']')?;
            let inside = rest[..end].trim();
            let node = if let Ok(n) = inside.parse::<u32>() {
                Node::Number(n)
            } else {
                let (role, name) = inside.split_once(' ')?;
                let (name, section, nth) = name_section_nth(name);
                Node::Ref(NodeRef { role: role.trim().to_string(), name, section, nth })
            };
            let test = rest[end + 1..].trim();
            let test = match test {
                "checked" => Test::Checked(true),
                "unchecked" | "not checked" => Test::Checked(false),
                "focused" => Test::Focused,
                "gone" => Test::Gone,
                other => {
                    let rest = other.strip_prefix("value")?.trim();
                    match rest.strip_prefix("~=") {
                        Some(typed) => Test::Typed(unquote(typed.trim())),
                        None => Test::Value(unquote(rest.strip_prefix('=')?)),
                    }
                }
            };
            return Some(Check { node: Some(node), test });
        }
        let lower = text.to_ascii_lowercase();
        if let Some(rest) = lower.strip_prefix("url") {
            let rest = rest.trim_start();
            let rest = rest.strip_prefix("~=").or_else(|| rest.strip_prefix('='))?;
            return Some(Check { node: None, test: Test::Url(unquote(&text[text.len() - rest.len()..])) });
        }
        if let Some(rest) = lower.strip_prefix("exists") {
            return Some(Check { node: None, test: Test::Exists(unquote(&text[text.len() - rest.len()..])) });
        }
        None
    }

    /// The check with its node number turned into the node's role and name on `page`, so it
    /// can be read against a later map. A check that is not the harness's, or names a node the map
    /// does not have, is returned as it was.
    pub fn bind(text: &str, page: &PageMap) -> String {
        let Some(check) = Check::parse(text) else { return text.to_string() };
        let Some(Node::Number(n)) = check.node else { return text.to_string() };
        let Some((at, identity)) = page.identity(n) else { return text.to_string() };
        let node = &page.nodes[at];
        // A node with twins on the page is named by the part of the page it is in and its place there.
        let (section, nth) = identity.placed();
        let mut place = String::new();
        if !section.is_empty() {
            place.push_str(&format!(" in {section:?}"));
        }
        if nth > 0 {
            place.push_str(&format!(" #{nth}"));
        }
        let test = match &check.test {
            Test::Checked(true) => "checked".to_string(),
            Test::Checked(false) => "unchecked".to_string(),
            Test::Focused => "focused".to_string(),
            Test::Gone => "gone".to_string(),
            Test::Value(v) => format!("value={v:?}"),
            Test::Typed(v) => format!("value~={v:?}"),
            Test::Url(_) | Test::Exists(_) => return text.to_string(),
        };
        format!("[{} {:?}{place}] {test}", node.role, node.name)
    }

    /// What the check expects, in words for the decision model, which reads them beside the screen or the page map and
    /// says whether they hold. The ways a page writes a typed value, and a control that opens a list, are in the words,
    /// so that it is the decision model that weighs them and no rule of the harness.
    pub fn sentence(&self) -> String {
        let control = match &self.node {
            Some(Node::Ref(wanted)) => describe_ref(wanted),
            Some(Node::Number(n)) => format!("the control numbered {n} on the page map"),
            None => String::new(),
        };
        let combobox = matches!(&self.node, Some(Node::Ref(wanted)) if wanted.role == "combobox");
        match &self.test {
            Test::Checked(true) => format!("{control} is checked (ticked, selected or switched on)"),
            Test::Checked(false) => format!("{control} is not checked"),
            Test::Focused => format!("{control} has the keyboard focus (a focus ring, a caret, or a darker border than its neighbours); a control that opened a list of its own passes the keyboard to the list and is open, which counts"),
            Test::Gone => format!("{control} is no longer on the page (a dialog closed, a banner dismissed); a control that was only renamed or drawn again is still there"),
            Test::Value(value) if combobox => format!("{control} shows {value:?} as its chosen value (a framework may write the chosen option in a text beside the control)"),
            Test::Value(value) => format!("{control} shows {value:?} as its value"),
            Test::Typed(value) => format!(
                "{control} holds the text {value:?}, however the page writes it: spacing, case, a mask or a leading zero do not matter, a box that takes fewer characters than were typed holds what it takes, and the page may have completed the text; the typed text twice, or with other text stuck on in front of it or behind it, is not what was typed"
            ),
            Test::Url(text) => format!("the page's address holds {text:?}"),
            Test::Exists(text) => format!("the page shows the text {text:?}"),
        }
    }

    /// What the page map holds of the control the check names, for the decision model to read as evidence beside the
    /// screen: the control's line as the map has it, or that the map has no such control. No verdict: whether it is what
    /// the check asks is for the decision model to say. Empty for a check on no control.
    pub fn reading(&self, page: &PageMap, url: &str, focus: Option<&Focus>) -> String {
        if let Test::Url(_) = &self.test {
            return format!("The page's address is {url}.");
        }
        let Some(Node::Ref(wanted)) = &self.node else { return String::new() };
        let place = if wanted.section.is_empty() { String::new() } else { format!(" in {:?}", wanted.section) };
        match self.found(page) {
            Some(node) => {
                let mut line = format!("The page map lists {} {:?}{place}", node.role, node.name);
                if !node.value.is_empty() {
                    line.push_str(&format!(" with value {:?}", node.value));
                }
                if node.states.is_empty() {
                    line.push_str(", with no state");
                } else {
                    line.push_str(&format!(", states {}", node.states.join(", ")));
                }
                if focus.is_some_and(|focus| focus.is_at(node)) {
                    line.push_str("; the page reports the keyboard focus is in it");
                }
                line.push('.');
                line
            }
            None => format!("The page map has no {} named {:?}{place}.", wanted.role, wanted.name),
        }
    }

    /// Whether the check is about what a password box holds, which no map and no screen ever shows: nothing can be asked
    /// about it. A structural fact of the control (its input type), not a word of the page.
    pub fn about_a_password(&self, page: &PageMap) -> bool {
        matches!(self.test, Test::Value(_) | Test::Typed(_)) && self.found(page).is_some_and(|node| node.kind == "password")
    }

    /// The checks a combined sentence (`action::COMBINED_CHECK_PREFIX`, then the checks joined by
    /// "; ") is made of, when every one of them is the harness's own. A part in the model's words,
    /// or one that is cut where a value holds "; ", leaves the whole to the checker.
    pub fn parse_combined(expect: &str) -> Option<Vec<Check>> {
        let rest = expect.strip_prefix(crate::action::COMBINED_CHECK_PREFIX)?;
        let mut parts: Vec<String> = Vec::new();
        for piece in rest.split("; ") {
            match parts.last_mut() {
                // Only a value whose quote is still open takes the piece on: the "; " was inside it. A part in the model's own
                // words that follows a closed check is a part of its own, and leaves the whole to the checker.
                Some(last) if last.matches('"').count() % 2 == 1 => {
                    last.push_str("; ");
                    last.push_str(piece);
                }
                _ => parts.push(piece.to_string()),
            }
        }
        let checks: Vec<Check> = parts.iter().map(|part| Check::parse(part)).collect::<Option<_>>()?;
        (!checks.is_empty()).then_some(checks)
    }

    /// The node the check names on `page`: among the nodes with that role, name and section, the
    /// one at its place, or the first when it has none. A section the page no longer has leaves
    /// the node unfound, not another section's twin. This only locates the control, to be shown
    /// to the decision model; it decides nothing.
    fn found<'a>(&self, page: &'a PageMap) -> Option<&'a PageNode> {
        let Some(Node::Ref(wanted)) = &self.node else { return None };
        let alike = alike_in_section(page, wanted);
        match wanted.nth {
            Some(n) => alike.get(n.saturating_sub(1)).copied(),
            None => alike.first().copied(),
        }
    }
}

/// The control a check names, in words: "the text box labelled "Search" in "Filters", the third of several alike".
fn describe_ref(wanted: &NodeRef) -> String {
    let kind = match wanted.role.as_str() {
        "textbox" | "searchbox" => "text box".to_string(),
        "combobox" => "dropdown".to_string(),
        other => other.to_string(),
    };
    let mut label = if wanted.name.trim().is_empty() { "with no label".to_string() } else { format!("labelled {:?}", wanted.name.trim()) };
    if !wanted.section.is_empty() {
        label.push_str(&format!(" in {:?}", wanted.section));
    }
    let place = match wanted.nth {
        Some(n) => format!(", the {} of several alike", ordinal_word(n)),
        None => String::new(),
    };
    format!("the {kind} {label}{place}")
}

/// "first", "second", "third", then "4th".
fn ordinal_word(n: usize) -> String {
    match n {
        1 => "first".to_string(),
        2 => "second".to_string(),
        3 => "third".to_string(),
        n => format!("{n}th"),
    }
}

/// The quoted name, the section that follows it (`in "Work Experience 2"`) and the place among
/// nodes alike after that (`#3`), each when there is one: `"Security code" #3`, `"I currently work
/// here" in "Work Experience 2"`, `"" in "Work Experience 1 > From" #2`.
fn name_section_nth(text: &str) -> (String, String, Option<usize>) {
    let text = text.trim();
    let Some(rest) = text.strip_prefix('"') else { return (unquote(text), String::new(), None) };
    // The name ends at the quote that is followed by the rest of the reference: nothing, a place, or " in ".
    let mut close = None;
    for (at, _) in rest.match_indices('"') {
        let after = rest[at + 1..].trim_start();
        if after.is_empty() || after.starts_with('#') || after.starts_with("in \"") {
            close = Some(at);
            break;
        }
    }
    let Some(close) = close else { return (unquote(text), String::new(), None) };
    let name = rest[..close].to_string();
    let mut after = rest[close + 1..].trim();
    let mut section = String::new();
    if let Some(inner) = after.strip_prefix("in \"")
        && let Some(end) = inner.find('"').map(|first| {
            // The section ends at the last quote before the place, or at the end.
            let tail_hash = inner.rfind('#');
            match tail_hash.and_then(|hash| inner[..hash].rfind('"')) {
                Some(quote) => quote,
                None => inner.rfind('"').unwrap_or(first),
            }
        })
    {
        section = inner[..end].to_string();
        after = inner[end + 1..].trim();
    }
    let nth = after.strip_prefix('#').and_then(|n| n.trim().parse::<usize>().ok()).filter(|n| *n > 0);
    (name, section, nth)
}

/// The nodes of the page with the role, name and section a reference names, in the map's order. A
/// reference that names a section, or a place (which counts the nodes alike in one section, and with
/// no section the ones that sit in none), is looked for there; one that names neither had no twins,
/// and any node of that role and name is it. The control's own handle (its role and the name it had
/// when the check was bound) is how it is found again on a later map; the name is a handle and no
/// word that is judged.
fn alike_in_section<'a>(page: &'a PageMap, wanted: &NodeRef) -> Vec<&'a PageNode> {
    let by_place = !wanted.section.is_empty() || wanted.nth.is_some();
    let identities = if by_place { page.identities() } else { Vec::new() };
    page.nodes
        .iter()
        .enumerate()
        .filter(|(at, node)| node.role == wanted.role && same_handle(&node.name, &wanted.name) && (!by_place || identities.get(*at).is_some_and(|identity| identity.section == wanted.section)))
        .map(|(_, node)| node)
        .collect()
}

/// Whether two names are one control's handle: the name it had when the check was bound, as the map writes it now.
fn same_handle(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// The text without the quotes round it, when it has them.
fn unquote(text: &str) -> String {
    let text = text.trim();
    let inner = text.strip_prefix('"').and_then(|t| t.strip_suffix('"')).or_else(|| text.strip_prefix('\'').and_then(|t| t.strip_suffix('\'')));
    // A value with quotes of its own (a search for a quoted phrase) is written with them escaped,
    // `value="\"14 of 83\" strikes"`, as any quoted string is; the control holds them plain. Read
    // literally, the expectation never matched, and the key after the typing was dropped every time.
    inner.unwrap_or(text).replace("\\\"", "\"")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: u32, role: &str, name: &str, states: &[&str], value: &str) -> PageNode {
        PageNode { id, role: role.into(), name: name.into(), states: states.iter().map(|s| s.to_string()).collect(), value: value.into(), ..Default::default() }
    }

    fn page() -> PageMap {
        PageMap {
            nodes: vec![
                node(1, "heading", "What will you be doing in the UK?", &[], ""),
                node(2, "radio", "Work, academic visit or business", &["checked"], "work"),
                node(3, "radio", "Study", &[], "study"),
                node(4, "textbox", "Search", &["focused"], "laptop"),
                node(5, "button", "Continue", &[], ""),
            ],
        }
    }

    #[test]
    fn the_harness_s_checks_parse_and_the_model_s_do_not() {
        assert_eq!(Check::parse("[12] checked"), Some(Check { node: Some(Node::Number(12)), test: Test::Checked(true) }));
        assert_eq!(Check::parse("[12] value=\"laptop\""), Some(Check { node: Some(Node::Number(12)), test: Test::Value("laptop".into()) }));
        // Quotes inside the value come escaped, as in any quoted string, and are read plain.
        assert_eq!(Check::parse(r#"[12] value="\"14 of 83\" strikes""#), Some(Check { node: Some(Node::Number(12)), test: Test::Value("\"14 of 83\" strikes".into()) }));
        assert_eq!(Check::parse("url~=\"/results\""), Some(Check { node: None, test: Test::Url("/results".into()) }));
        assert_eq!(Check::parse("exists \"Thank you\""), Some(Check { node: None, test: Test::Exists("Thank you".into()) }));
        assert_eq!(Check::parse("the Work option is selected"), None);
        assert_eq!(Check::parse("[12] wobbles"), None);
    }

    #[test]
    fn a_number_is_bound_to_the_node_so_the_check_holds_on_the_next_map() {
        let page = page();
        assert_eq!(Check::bind("[2] checked", &page), "[radio \"Work, academic visit or business\"] checked");
        assert_eq!(Check::bind("[4] value=\"laptop\"", &page), "[textbox \"Search\"] value=\"laptop\"");
        assert_eq!(Check::bind("[4] focused", &page), "[textbox \"Search\"] focused");
        // A number the map does not have, or a check in the model's words, is left as it was.
        assert_eq!(Check::bind("[99] checked", &page), "[99] checked");
        assert_eq!(Check::bind("the list is open", &page), "the list is open");
    }

    #[test]
    fn a_check_is_said_in_words_for_the_decision_model() {
        let value = Check::parse("[textbox \"Search\"] value=\"laptop\"").unwrap().sentence();
        assert!(value.contains("text box labelled \"Search\"") && value.contains("\"laptop\""), "{value}");
        let typed = Check::parse("[textbox \"Search\"] value~=\"uber\"").unwrap().sentence();
        assert!(typed.contains("completed the text") && typed.contains("stuck on"), "{typed}");
        assert!(Check::parse("[checkbox \"Agree\"] checked").unwrap().sentence().contains("is checked"));
        assert!(Check::parse("[button \"Accept\"] gone").unwrap().sentence().contains("no longer on the page"));
        assert!(Check::parse("url~=\"/results\"").unwrap().sentence().contains("address holds \"/results\""));
        assert!(Check::parse("exists \"Thank you\"").unwrap().sentence().contains("shows the text \"Thank you\""));
        let combo = Check::parse("[combobox \"Sort by\"] value=\"Price\"").unwrap().sentence();
        assert!(combo.contains("dropdown") && combo.contains("chosen value"), "{combo}");
    }

    #[test]
    fn what_the_map_holds_of_the_control_is_evidence_and_no_verdict() {
        let page = page();
        let reading = Check::parse("[textbox \"Search\"] value=\"laptops\"").unwrap().reading(&page, "", None);
        // The map holds "laptop", the check asks for "laptops": the reading says what the map holds and says nothing of the two.
        assert!(reading.contains("textbox \"Search\"") && reading.contains("value \"laptop\""), "{reading}");
        assert!(!reading.contains("laptops"), "{reading}");
        let missing = Check::parse("[button \"Accept cookies\"] gone").unwrap().reading(&page, "", None);
        assert!(missing.contains("has no button named \"Accept cookies\""), "{missing}");
        let checked = Check::parse("[radio \"Study\"] checked").unwrap().reading(&page, "", None);
        assert!(checked.contains("with no state"), "{checked}");
        let at = Check::parse("url~=\"/results\"").unwrap().reading(&page, "https://shop.test/results?q=1", None);
        assert!(at.contains("https://shop.test/results?q=1"), "{at}");
        assert_eq!(Check::parse("exists \"Thank you\"").unwrap().reading(&page, "", None), "");
        assert_eq!(Check::parse("[12] checked").unwrap().reading(&page, "", None), "");
    }

    #[test]
    fn nodes_alike_are_told_apart_by_their_place_among_them() {
        let boxed = |id: u32, name: &str, value: &str| PageNode { id, role: "textbox".into(), name: name.into(), value: value.into(), w: 50.0, h: 60.0, ..Default::default() };
        let mut nodes = vec![boxed(10, "Security code", "w")];
        for (i, c) in "1RZ".chars().enumerate() {
            nodes.push(boxed(12 + 2 * i as u32, "", &c.to_string()));
        }
        let page = PageMap { nodes };
        // The first box is named, so the other three are alike; node 16 is the third of the three.
        let bound = Check::bind("[16] value=\"Z\"", &page);
        assert_eq!(bound, "[textbox \"\" #3] value=\"Z\"");
        let check = Check::parse(&bound).unwrap();
        assert_eq!(check.node, Some(Node::Ref(NodeRef { section: String::new(), role: "textbox".into(), name: "".into(), nth: Some(3) })));
        assert!(check.reading(&page, "", None).contains("value \"Z\""));
        // Searched by role and name alone, the check finds the first unnamed box.
        assert!(Check::parse("[textbox \"\"] value=\"Z\"").unwrap().reading(&page, "", None).contains("value \"1\""));
        // A name with a hash in it is no place.
        let hashed = PageMap { nodes: vec![PageNode { id: 1, role: "button".into(), name: "Item #5".into(), w: 10.0, h: 10.0, ..Default::default() }] };
        let bound = Check::bind("[1] focused", &hashed);
        assert_eq!(bound, "[button \"Item #5\"] focused");
        assert_eq!(Check::parse(&bound).unwrap().node, Some(Node::Ref(NodeRef { section: String::new(), role: "button".into(), name: "Item #5".into(), nth: None })));
        assert_eq!(Check::parse("[textbox \"\" #2] focused").unwrap().node, Some(Node::Ref(NodeRef { section: String::new(), role: "textbox".into(), name: "".into(), nth: Some(2) })));
    }

    #[test]
    fn a_combined_sentence_is_read_back_into_its_checks_or_left_whole() {
        let prefix = crate::action::COMBINED_CHECK_PREFIX;
        let whole = format!("{prefix}[textbox \"A\"] value=\"x\"; [textbox \"B\"] value=\"y\"");
        assert_eq!(Check::parse_combined(&whole).map(|checks| checks.len()), Some(2));
        // A part in the model's own words leaves the whole to the checker.
        assert_eq!(Check::parse_combined(&format!("{prefix}[textbox \"A\"] value=\"x\"; the form is complete")), None);
        // A value that holds "; " is not cut in two.
        let checks = Check::parse_combined(&format!("{prefix}[textbox \"A\"] value~=\"x; y\"; [textbox \"B\"] value=\"z\"")).unwrap();
        assert_eq!(checks.len(), 2);
        assert_eq!(checks[0].test, Test::Typed("x; y".into()));
    }

    #[test]
    fn a_password_box_is_never_asked_about() {
        let page = PageMap { nodes: vec![PageNode { id: 1, role: "textbox".into(), name: "Password".into(), kind: "password".into(), ..Default::default() }, node(2, "textbox", "Search", &[], "x")] };
        assert!(Check::parse("[textbox \"Password\"] value~=\"secret\"").unwrap().about_a_password(&page));
        assert!(!Check::parse("[textbox \"Password\"] focused").unwrap().about_a_password(&page));
        assert!(!Check::parse("[textbox \"Search\"] value=\"x\"").unwrap().about_a_password(&page));
    }
}
