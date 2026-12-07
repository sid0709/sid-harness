use super::*;
use crate::vault::Vault;

fn raw(json: &str) -> RawAction {
    serde_json::from_str(json).unwrap()
}

#[test]
fn a_check_keeps_none_of_the_debris_of_a_broken_reply() {
    assert_eq!(clean_check("[75] value=\"\"},{"), "[75] value=\"\"");
    assert_eq!(clean_check("  [12] value=\"abc\"}]}  "), "[12] value=\"abc\"");
    assert_eq!(clean_check("The page shows the Next button"), "The page shows the Next button");
    assert_eq!(clean_check("[3] checked"), "[3] checked");
    // A quote left open by the cut: what is left is not a claim about the page.
    assert_eq!(clean_check("[9] value=\"x},{\"kind\":\"click\""), "");
}

#[test]
fn a_tab_action_names_a_tab_and_ends_the_plan() {
    let vp = Viewport { width: 800, height: 600, page_height: 3000.0, ..Default::default() };
    let written = vec![
        raw(r#"{"kind":"click","x":10,"y":10}"#),
        raw(r#"{"kind":"switch_tab","tab":2}"#),
        raw(r#"{"kind":"click","x":20,"y":20}"#),
        raw(r#"{"kind":"close_tab","tab":null}"#),
    ];
    let (valid, dropped) = check_actions(1, written, &vp, 30, &[], None, &NoResolver);
    // What was planned after the tab action was made for the page it leaves.
    assert_eq!(valid.len(), 2);
    assert_eq!(valid[1].kind, Kind::SwitchTab { tab: 2 });
    assert_eq!(dropped.len(), 2);
    assert!(dropped[0].contains("tab action"), "{}", dropped[0]);
    // A close with no number closes the tab the run is in; a switch or a park without one is refused.
    let (valid, _) = check_actions(1, vec![raw(r#"{"kind":"close_tab"}"#)], &vp, 30, &[], None, &NoResolver);
    assert_eq!(valid[0].kind, Kind::CloseTab { tab: None });
    let (valid, dropped) = check_actions(1, vec![raw(r#"{"kind":"switch_tab"}"#), raw(r#"{"kind":"park_tab","tab":1}"#)], &vp, 30, &[], None, &NoResolver);
    assert_eq!(valid.len(), 1);
    assert_eq!(valid[0].kind, Kind::ParkTab { tab: 1 });
    assert!(dropped[0].contains("needs the number"), "{}", dropped[0]);
    // A new tab names a whole address, and ends the plan too; with "background" the run stays where it is.
    let (valid, dropped) = check_actions(1, vec![raw(r#"{"kind":"new_tab","url":" https://shop.example/item ","background":true}"#), raw(r#"{"kind":"click","x":5,"y":5}"#)], &vp, 30, &[], None, &NoResolver);
    assert_eq!(valid.len(), 1);
    assert_eq!(valid[0].kind, Kind::NewTab { url: "https://shop.example/item".to_string(), background: true });
    assert_eq!(dropped.len(), 1);
    let (valid, _) = check_actions(1, vec![raw(r#"{"kind":"new_tab","url":"https://shop.example/"}"#)], &vp, 30, &[], None, &NoResolver);
    assert_eq!(valid[0].kind, Kind::NewTab { url: "https://shop.example/".to_string(), background: false });
    let (valid, dropped) = check_actions(1, vec![raw(r#"{"kind":"new_tab","url":"the shop"}"#)], &vp, 30, &[], None, &NoResolver);
    assert!(valid.is_empty());
    assert!(dropped[0].contains("not a web address"), "{}", dropped[0]);
    // The tab actions are in the schema of a run that has tabs, and only there.
    let with = reply_schema_for(false, true, true, false, &Vault::default(), true).to_string();
    let without = reply_schema(false, true, true, false, &Vault::default()).to_string();
    assert!(with.contains("switch_tab") && with.contains("new_tab") && with.contains("close_tab") && with.contains("park_tab"));
    assert!(!without.contains("switch_tab") && !without.contains("new_tab") && !without.contains("park_tab"));
}

#[test]
fn actions_are_checked_placed_and_named() {
    let vp = Viewport { width: 800, height: 600, page_height: 3000.0, ..Default::default() };
    let raw = vec![
        raw(r#"{"kind":"click","screen":2,"x":100,"y":50,"label":"Send","commit":"send","check":"a thank-you"}"#),
        raw(r#"{"kind":"type","text":""}"#),
        raw(r#"{"kind":"wait","ms":5}"#),
        raw(r#"{"kind":"scroll","dy":99999}"#),
        raw(r#"{"kind":"click","x":900,"y":50}"#),
        raw(r#"{"kind":"survey"}"#),
        raw(r#"{"kind":"dance"}"#),
        raw(r#"{"kind":"drag","screen":1,"path":[{"x":10,"y":10},{"x":50,"y":60}],"modifiers":"shift+cmd","label":"Brush"}"#),
        raw(r#"{"kind":"drag","path":[{"x":10,"y":10}]}"#),
        raw(r#"{"kind":"click","x":5,"y":5,"modifiers":"Hyper"}"#),
        raw(r#"{"kind":"navigate","url":"https://example.test/a"}"#),
        raw(r#"{"kind":"navigate","url":"example.test"}"#),
        raw(r#"{"kind":"back"}"#),
        raw(r#"{"kind":"choose","option":" United States of America "}"#),
        raw(r#"{"kind":"choose","option":""}"#),
    ];
    let (valid, dropped) = check_actions(3, raw, &vp, 30, &[0.0, 500.0], None, &NoResolver);
    let ids: Vec<&str> = valid.iter().map(|a| a.id.as_str()).collect();
    // A type of nothing empties the focused box: it is the keys that select and delete.
    assert_eq!(ids, vec!["s3a1", "s3a2", "s3a3", "s3a4", "s3a6", "s3a8", "s3a11", "s3a13", "s3a14"]);
    assert_eq!(valid[1].kind, Kind::Key { keys: "Control+a Backspace".to_string() });
    assert_eq!(valid[8].kind, Kind::Choose { option: "United States of America".to_string(), hint: String::new() });
    assert_eq!(valid[6].kind, Kind::Navigate { url: "https://example.test/a".to_string() });
    assert_eq!(valid[7].kind, Kind::Back);
    assert_eq!(valid[5].kind, Kind::Drag { path: vec![Point { x: 10.0, y: 10.0 }, Point { x: 50.0, y: 60.0 }], modifiers: "Shift+Meta".to_string() });
    assert_eq!(valid[5].zone, 1);
    assert_eq!(valid[5].label, "Brush");
    assert_eq!(valid[0].scroll_to, Some(500.0));
    assert_eq!(valid[0].zone, 2);
    assert_eq!(valid[0].commit, Commit::Send);
    assert_eq!(valid[0].label, "Send");
    assert_eq!(valid[2].kind, Kind::Wait { ms: 100 });
    // A distance with no point is the page's own scrolling part, which the browser finds: not the middle of the screen.
    assert_eq!(valid[3].kind, Kind::Scroll { x: None, y: None, dx: 0.0, dy: 1800.0, to: None, node: None });
    assert_eq!(valid[4].kind, Kind::Survey);
    assert_eq!(dropped.len(), 6);
}

#[test]
fn a_scroll_with_a_distance_moves_the_part_that_holds_its_node_or_the_point_it_names() {
    use crate::page::{PageMap, PageNode};
    let vp = Viewport { width: 800, height: 600, page_width: 800.0, page_height: 600.0, ..Default::default() };
    let page = PageMap {
        nodes: vec![
            PageNode { id: 1, role: "pane".into(), x: 0.0, y: 80.0, w: 400.0, h: 500.0, ..Default::default() },
            PageNode { id: 2, role: crate::page::SEEN.into(), name: "Lisbon".into(), x: 600.0, y: 300.0, w: 60.0, h: 14.0, ..Default::default() },
        ],
    };
    let written = vec![
        raw(r#"{"kind":"scroll","target":1,"dy":600}"#),
        raw(r#"{"kind":"scroll","target":2,"dy":600}"#),
        raw(r#"{"kind":"scroll","x":200,"y":400,"dy":600}"#),
        raw(r#"{"kind":"scroll","dy":600}"#),
    ];
    let (valid, dropped) = check_actions(1, written, &vp, 30, &[], Some(&page), &NoResolver);
    assert!(dropped.is_empty(), "{dropped:?}");
    // The pane scrolls; its centre is where the wheel turns if the browser cannot find it again.
    let pane = Target { id: 1, role: "pane".into(), ..Default::default() };
    assert_eq!(valid[0].kind, Kind::Scroll { x: Some(200.0), y: Some(330.0), dx: 0.0, dy: 600.0, to: None, node: Some(pane) });
    // A line read off the screen has no node behind it: the wheel turns where its words are.
    assert_eq!(valid[1].kind, Kind::Scroll { x: Some(630.0), y: Some(307.0), dx: 0.0, dy: 600.0, to: None, node: None });
    assert_eq!(valid[2].kind, Kind::Scroll { x: Some(200.0), y: Some(400.0), dx: 0.0, dy: 600.0, to: None, node: None });
    // No node and no point: the page's own scrolling part, never the middle of the screen.
    assert_eq!(valid[3].kind, Kind::Scroll { x: None, y: None, dx: 0.0, dy: 600.0, to: None, node: None });
    assert!(valid.iter().all(|action| action.target.is_none()));
}

#[test]
fn a_target_gives_the_action_its_point_and_binds_its_check_to_the_node() {
    use crate::page::{PageMap, PageNode};
    let vp = Viewport { width: 800, height: 600, scroll_y: 1000.0, page_width: 800.0, page_height: 3000.0, ..Default::default() };
    let page = PageMap {
        nodes: vec![
            PageNode { id: 1, role: "radio".into(), name: "Work".into(), x: 100.0, y: 1200.0, w: 20.0, h: 20.0, ..Default::default() },
            PageNode { id: 2, role: "text".into(), name: "Some words".into(), x: 0.0, y: 0.0, w: 100.0, h: 10.0, ..Default::default() },
            PageNode { id: 3, role: "button".into(), name: "Continue".into(), x: 100.0, y: 2500.0, w: 100.0, h: 40.0, ..Default::default() },
        ],
    };
    let written = vec![
        raw(r#"{"kind":"click","target":1,"check":"[1] checked"}"#),
        raw(r#"{"kind":"click","target":2}"#),
        raw(r#"{"kind":"click","target":9}"#),
        raw(r#"{"kind":"scroll","target":3}"#),
        raw(r#"{"kind":"scroll","to":2400}"#),
        raw(r#"{"kind":"read","target":3}"#),
        raw(r#"{"kind":"read"}"#),
        raw(r#"{"kind":"click","x":5,"y":5,"check":"the list is open"}"#),
        raw(r#"{"kind":"read","target":2}"#),
    ];
    let (valid, dropped) = check_actions(1, written, &vp, 30, &[], Some(&page), &NoResolver);
    let ids: Vec<&str> = valid.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, vec!["s1a1", "s1a4", "s1a5", "s1a6", "s1a8", "s1a9"]);
    // Text is read, never pressed: the click on it is refused, the read of it is not.
    assert_eq!(valid[5].kind, Kind::Read);
    assert_eq!(valid[5].target.as_ref().map(|t| (t.id, t.role.as_str())), Some((2, "text")));
    // The point is the node's centre in screenshot pixels, off screen or not.
    assert_eq!(valid[0].kind, Kind::Click { x: 110.0, y: 210.0, modifiers: String::new() });
    assert_eq!(valid[0].target, Some(Target { id: 1, role: "radio".into(), name: "Work".into(), ..Default::default() }));
    assert_eq!(valid[0].check, "[radio \"Work\"] checked");
    assert!(valid[0].scroll_to.is_none());
    let continue_button = Target { id: 3, role: "button".into(), name: "Continue".into(), ..Default::default() };
    assert_eq!(valid[1].kind, Kind::Scroll { x: None, y: None, dx: 0.0, dy: 0.0, to: Some(2320.0), node: Some(continue_button) });
    assert_eq!(valid[1].target, None, "a scroll keeps its node in its kind, never as a target the gates refuse on");
    assert_eq!(valid[2].kind, Kind::Scroll { x: None, y: None, dx: 0.0, dy: 0.0, to: Some(2400.0), node: None });
    assert_eq!(valid[3].kind, Kind::Read);
    assert_eq!(valid[3].target.as_ref().map(|t| t.id), Some(3));
    assert_eq!(valid[4].check, "the list is open");
    assert_eq!(dropped.len(), 3);
    assert!(dropped[0].contains("plain text"), "{}", dropped[0]);
    assert!(dropped[1].contains("no node [9]"), "{}", dropped[1]);
    assert!(dropped[2].contains("needs a target"), "{}", dropped[2]);
    // Without a map, a target is refused rather than guessed.
    let (valid, dropped) = check_actions(1, vec![raw(r#"{"kind":"click","target":1}"#)], &vp, 30, &[], None, &NoResolver);
    assert!(valid.is_empty() && dropped[0].contains("no page map"), "{dropped:?}");
}

/// A resolver that names a fixed control (or none), and notes what it was asked: the label, the numbered control and the
/// controls put to it.
struct Picks {
    pick: Option<u32>,
    asked: std::sync::Mutex<Vec<(String, u32, Vec<u32>)>>,
}

impl Picks {
    fn of(pick: Option<u32>) -> Picks {
        Picks { pick, asked: std::sync::Mutex::new(Vec::new()) }
    }
}

impl LabelResolver for Picks {
    fn which(&self, label: &str, numbered: &PageNode, candidates: &[&PageNode], _page: &PageMap) -> Option<u32> {
        self.asked.lock().unwrap().push((label.to_string(), numbered.id, candidates.iter().map(|node| node.id).collect()));
        self.pick
    }
}

#[test]
fn an_action_whose_label_may_name_another_control_is_put_to_the_resolver_and_is_never_refused() {
    use crate::page::{PageMap, PageNode};
    let vp = Viewport { width: 800, height: 600, page_width: 800.0, page_height: 900.0, ..Default::default() };
    let node = |id: u32, role: &str, name: &str, y: f64| PageNode { id, role: role.into(), name: name.into(), x: 100.0, y, w: 200.0, h: 40.0, ..Default::default() };
    let page = PageMap { nodes: vec![node(48, "textbox", "Role Description", 100.0), node(49, "button", "Add Another", 200.0), node(52, "button", "Add", 300.0), node(53, "textbox", "Search", 400.0)] };
    // The number of the button next to the box it means: the label is the box's very words. The resolver is asked, says the box, and the
    // click goes to the box, with its check. A label that is the words of the numbered control itself is asked of nobody.
    let written = vec![
        raw(r#"{"kind":"click","target":52,"label":"Add"}"#),
        raw(r#"{"kind":"click","target":49,"label":"Role Description","check":"[49] focused"}"#),
        raw(r#"{"kind":"type","text":"Developed systems"}"#),
        raw(r#"{"kind":"click","target":52,"label":"Add"}"#),
    ];
    let resolver = Picks::of(Some(48));
    let (valid, dropped) = check_actions(1, written, &vp, 30, &[], Some(&page), &resolver);
    assert!(dropped.is_empty(), "{dropped:?}");
    assert_eq!(valid.len(), 4);
    assert_eq!(valid[1].target.as_ref().map(|t| t.id), Some(48), "the resolver's word wins over the number");
    assert!(valid[1].check.contains("Role Description") && !valid[1].check.contains("Add Another"), "{}", valid[1].check);
    assert_eq!(*resolver.asked.lock().unwrap(), vec![("Role Description".to_string(), 49, vec![48])]);
    // A label that only agrees with a control as a page's own label does, with a number that has nothing in common with it, is put to the
    // resolver as well; when it names none, the number stands and nothing is refused.
    let written = vec![
        raw(r#"{"kind":"click","target":52,"label":"Add"}"#),
        raw(r#"{"kind":"click","target":49,"label":"Role Description of the job"}"#),
        raw(r#"{"kind":"type","text":"Developed systems"}"#),
    ];
    let resolver = Picks::of(None);
    let (valid, dropped) = check_actions(1, written, &vp, 30, &[], Some(&page), &resolver);
    assert_eq!(valid.len(), 3, "{dropped:?}");
    assert_eq!(valid[1].target.as_ref().map(|t| t.id), Some(49));
    assert_eq!(*resolver.asked.lock().unwrap(), vec![("Role Description of the job".to_string(), 49, vec![48])]);
    // A label that words its control loosely, one that is the control's words, and one that no control of the map has put nothing to it.
    let written = vec![
        raw(r#"{"kind":"click","target":53,"label":"the search box"}"#),
        raw(r#"{"kind":"click","target":49,"label":"Add Another"}"#),
        raw(r#"{"kind":"click","target":49,"label":"Something else entirely"}"#),
        raw(r#"{"kind":"click","target":49}"#),
    ];
    let resolver = Picks::of(Some(48));
    let (valid, dropped) = check_actions(1, written, &vp, 30, &[], Some(&page), &resolver);
    assert_eq!(valid.len(), 4, "{dropped:?}");
    assert!(resolver.asked.lock().unwrap().is_empty(), "{:?}", resolver.asked.lock().unwrap());
    // The click at the logo ("onto") that was meant for the chip "• ONTO Website" two lines below it took the run to the careers page:
    // the chip has the label's very words, and it is put to the resolver, which names it.
    let page = PageMap { nodes: vec![node(89, "seen", "onto", 10.0), node(90, "seen", "ion, Rudolph Technologies, or Nanometrics?*", 60.0), node(91, "seen", "• ONTO Website", 120.0)] };
    let resolver = Picks::of(Some(91));
    let (valid, dropped) = check_actions(1, vec![raw(r#"{"kind":"click","target":89,"label":"• ONTO Website"}"#)], &vp, 30, &[], Some(&page), &resolver);
    assert!(dropped.is_empty() && valid[0].target.as_ref().map(|t| t.id) == Some(91), "{dropped:?}");
    let (valid, dropped) = check_actions(1, vec![raw(r#"{"kind":"click","target":91,"label":"ONTO Website"}"#)], &vp, 30, &[], Some(&page), &resolver);
    assert_eq!(valid.len(), 1, "{dropped:?}");
    assert_eq!(resolver.asked.lock().unwrap().len(), 1, "the control the number names has the label's words: nobody is asked");
    // Several controls with the label's very words: they are all put to the resolver, and when it names none the number stands.
    let page = PageMap { nodes: vec![node(1, "button", "Back", 10.0), node(2, "radio", "Yes", 60.0), node(3, "radio", "Yes", 120.0)] };
    let resolver = Picks::of(None);
    let (valid, dropped) = check_actions(1, vec![raw(r#"{"kind":"click","target":1,"label":"Yes"}"#)], &vp, 30, &[], Some(&page), &resolver);
    assert_eq!(valid.len(), 1, "{dropped:?}");
    assert_eq!(*resolver.asked.lock().unwrap(), vec![("Yes".to_string(), 1, vec![2, 3])]);
}

#[test]
fn typing_into_a_control_the_map_cannot_read_gets_a_check_of_its_own_unless_it_has_one_or_is_a_secret() {
    use crate::page::{PageMap, PageNode};
    let vp = Viewport { width: 800, height: 600, page_width: 800.0, page_height: 900.0, ..Default::default() };
    let node = |id: u32, role: &str, name: &str, depth: u32, opaque: bool| PageNode { id, role: role.into(), name: name.into(), depth, opaque, x: 100.0, y: 10.0 * id as f64, w: 20.0, h: 10.0, ..Default::default() };
    let page = PageMap {
        nodes: vec![
            node(1, "group", "From", 0, false),
            node(2, "clickable", "", 1, true),
            node(3, "clickable", "", 1, true),
            node(4, "textbox", "Role Description", 0, false),
        ],
    };
    let written = vec![
        raw(r#"{"kind":"click","target":2,"label":null}"#),
        raw(r#"{"kind":"type","text":" 01 "}"#),
        raw(r#"{"kind":"click","target":3}"#),
        raw(r#"{"kind":"key","keys":"Control+a"}"#),
        raw(r#"{"kind":"type","text":"2022"}"#),
        raw(r#"{"kind":"type","text":"1999","check":"[3] value=\"1999\""}"#),
        raw(r#"{"kind":"click","target":4}"#),
        raw(r#"{"kind":"type","text":"Built things"}"#),
    ];
    let (mut valid, dropped) = check_actions(1, written, &vp, 30, &[], Some(&page), &NoResolver);
    assert!(dropped.is_empty(), "{dropped:?}");
    check_typing_into_unreadable(&mut valid, &page);
    // The typing after each unreadable control is to show there, said by place within the group;
    // one the model checked keeps its own, and typing into a box the map reads is left to the map.
    assert_eq!(valid[1].check, "[clickable \"\" in \"From\" #1] value=\"01\"");
    assert_eq!(valid[4].check, "[clickable \"\" in \"From\" #2] value=\"2022\"");
    assert_eq!(valid[5].check, "[clickable \"\" in \"From\" #2] value=\"1999\"");
    // Typing into a box the map reads is checked by the map: the box holds what was typed.
    assert_eq!(valid[7].check, "[textbox \"Role Description\"] value~=\"Built things\"");
    // A secret is never put on the screen for a check to read.
    let mut secret = vec![Action::new("a", Kind::Click { x: 1.0, y: 1.0, modifiers: String::new() }), Action::new("b", Kind::Type { text: "hunter2".into(), secret: true, vault: None })];
    secret[0].target = valid[0].target.clone();
    check_typing_into_unreadable(&mut secret, &page);
    assert_eq!(secret[1].check, "");
}

#[test]
fn pages_to_read_out_of_sight_are_whole_addresses_and_few() {
    let vp = Viewport { width: 800, height: 600, page_width: 800.0, page_height: 600.0, ..Default::default() };
    let page = crate::page::PageMap::default();
    let written = vec![
        raw(r#"{"kind":"read_pages","urls":[" https://a.example/one ","https://b.example/two","https://a.example/one"]}"#),
        raw(r#"{"kind":"read_pages","urls":["b.example/two"]}"#),
        raw(r#"{"kind":"read_pages","urls":[]}"#),
        raw(r#"{"kind":"read_pages","urls":["https://1.example/","https://2.example/","https://3.example/","https://4.example/","https://5.example/","https://6.example/"]}"#),
    ];
    let (valid, dropped) = check_actions(1, written, &vp, 30, &[], Some(&page), &NoResolver);
    assert_eq!(valid.len(), 1);
    // Each address once, trimmed, in the order given.
    assert_eq!(valid[0].kind, Kind::ReadPages { urls: vec!["https://a.example/one".into(), "https://b.example/two".into()] });
    assert_eq!(dropped.len(), 3, "{dropped:?}");
    assert!(dropped[0].contains("not a web address"), "{}", dropped[0]);
    assert!(dropped[1].contains("no page to read"), "{}", dropped[1]);
    assert!(dropped[2].contains("more than 5 pages"), "{}", dropped[2]);
    // Only the map's modes are offered it.
    assert!(reply_schema(false, true, true, false, &Vault::default()).to_string().contains("read_pages"));
    assert!(!reply_schema(true, true, false, false, &Vault::default()).to_string().contains("read_pages"));
}

#[test]
fn optional_browser_operations_match_the_hosts_capabilities() {
    let features = crate::task::BrowserActions { read_pages: false, read_document: false, paste: true };
    let schema = reply_schema_with_browser(false, true, true, true, &Vault::default(), true, false, false, features).to_string();
    assert!(schema.contains("\"paste\""));
    assert!(!schema.contains("\"read_pages\"") && !schema.contains("\"read_document\""));

    let viewport = Viewport { width: 800, height: 600, ..Default::default() };
    let paste = raw(r#"{"kind":"paste","text":"Results","table":[["A","B"],["1","2"]]}"#);
    let followed = raw(r#"{"kind":"key","keys":"Enter"}"#);
    let (actions, dropped) = check_actions(1, vec![paste, followed], &viewport, 5, &[], None, &NoResolver);
    assert!(matches!(&actions[0].kind, Kind::Paste { table, .. } if table.len() == 2));
    assert_eq!(actions.len(), 1);
    assert!(dropped[0].contains("wait for the result"));
}

#[test]
fn a_search_and_a_document_are_actions_in_every_mode() {
    let vp = Viewport { width: 800, height: 600, page_width: 800.0, page_height: 600.0, ..Default::default() };
    let page = crate::page::PageMap::default();
    let written = vec![
        raw(r#"{"kind":"search","query":"  four supply   deals 2023 "}"#),
        raw(r#"{"kind":"search","query":"   "}"#),
        raw(r#"{"kind":"read_document","url":"https://a.example/report.pdf"}"#),
        raw(r#"{"kind":"read_document","url":"a.example/report.pdf"}"#),
    ];
    let (valid, dropped) = check_actions(1, written, &vp, 30, &[], Some(&page), &NoResolver);
    assert_eq!(valid.iter().map(|a| a.kind.clone()).collect::<Vec<_>>(), vec![Kind::Search { query: "four supply deals 2023".into() }, Kind::ReadDocument { url: "https://a.example/report.pdf".into() }]);
    assert_eq!(dropped.len(), 2, "{dropped:?}");
    assert!(dropped[0].contains("nothing to search for") && dropped[1].contains("not a web address"), "{dropped:?}");
    for schema in [reply_schema(true, true, false, false, &Vault::default()), reply_schema(false, true, true, false, &Vault::default())] {
        let text = schema.to_string();
        assert!(text.contains("\"search\"") && text.contains("read_document"), "offered in every mode");
    }
}

#[test]
fn the_reply_is_read_past_leading_text_and_the_schema_keeps_its_order() {
    let reply = parse_reply("Sure. {\"status\":\"working\",\"message\":\"\",\"actions\":[{\"kind\":\"wait\",\"ms\":100}]}").unwrap();
    assert_eq!(reply.status, Status::Working);
    assert_eq!(reply.actions[0].kind, "wait");
    assert!(parse_reply("").is_err());
    let reply = parse_reply("{\"status\":\"done\",\"message\":\"\",\"proof\":\"the row shows 9 to 5\",\"answer\":\"Weekdays: 9 to 5\",\"source\":[{\"node\":85,\"text\":\"9:00 to 17:00\"}],\"learned\":[\"The table is at /visit/hours.html\"],\"actions\":[]}").unwrap();
    assert_eq!(reply.proof.as_deref(), Some("the row shows 9 to 5"));
    assert_eq!(reply.answer.as_deref(), Some("Weekdays: 9 to 5"));
    assert_eq!(reply.source.as_deref(), Some(&[RawSource { node: Some(85), text: "9:00 to 17:00".into() }][..]));
    assert_eq!(reply.learned.as_deref(), Some(&["The table is at /visit/hours.html".to_string()][..]));
    let schema = reply_schema(true, true, false, false, &Vault::default()).to_string();
    assert!(schema.find("\"observation\"").unwrap() < schema.find("\"actions\"").unwrap());
    assert!(schema.contains("\"proof\""));
    assert!(schema.contains("\"answer\""));
    assert!(schema.contains("\"source\"") && schema.contains("\"node\""));
    assert!(schema.contains("\"learned\""));
    assert!(schema.contains("\"choose\""));
    assert!(schema.contains("\"survey\""));
    assert!(schema.contains("\"needs_person\""));
    let plain = reply_schema(false, false, false, false, &Vault::default()).to_string();
    assert!(!plain.contains("\"check\"") && !plain.contains("\"fields\""));
    let dom = reply_schema(true, true, true, false, &Vault::default()).to_string();
    assert!(dom.contains("\"target\"") && dom.contains("\"read\"") && dom.contains("\"to\"") && !dom.contains("\"survey\"") && !dom.contains("\"screen\""), "{dom}");
    // A click's shape in DOM mode has no point; in hybrid mode it may have one instead of a target.
    assert!(!dom.contains("\"x\":{\"anyOf\":[{\"type\":\"null\"},{\"type\":\"number\"}]}"), "{dom}");
    let hybrid = reply_schema(true, true, true, true, &Vault::default()).to_string();
    assert!(hybrid.contains("\"target\":{\"anyOf\":[{\"type\":\"null\"},{\"type\":\"integer\"}]}") && hybrid.contains("\"x\":{\"anyOf\":[{\"type\":\"null\"},{\"type\":\"number\"}]}"), "{hybrid}");
}

/// What in a schema some provider's strict mode refuses, by where it is: OpenAI's wants every object closed and every
/// property required; Anthropic's refuses an `enum` on a list of types, and keywords outside the few used here.
fn unportable(schema: &Value, at: &str, problems: &mut Vec<String>) {
    let Some(node) = schema.as_object() else {
        problems.push(format!("{at}: not a schema"));
        return;
    };
    for key in node.keys() {
        if !["type", "enum", "anyOf", "properties", "required", "additionalProperties", "items"].contains(&key.as_str()) {
            problems.push(format!("{at}: the keyword \"{key}\""));
        }
    }
    if node.get("type").is_some_and(|kind| !kind.is_string()) {
        problems.push(format!("{at}: a list of types (null goes through anyOf)"));
    }
    if let Some(values) = node.get("enum") {
        let strings = values.as_array().is_some_and(|values| values.iter().all(Value::is_string));
        if node.get("type").and_then(Value::as_str) != Some("string") || !strings {
            problems.push(format!("{at}: an enum that is not of strings on the type string"));
        }
    }
    if node.get("type").and_then(Value::as_str) == Some("object") {
        let required: Vec<&str> = node.get("required").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
        let properties = node.get("properties").and_then(Value::as_object);
        if node.get("additionalProperties") != Some(&Value::Bool(false)) {
            problems.push(format!("{at}: an object not closed"));
        }
        if properties.is_none_or(|properties| properties.len() != required.len() || properties.keys().any(|name| !required.contains(&name.as_str()))) {
            problems.push(format!("{at}: a property not required"));
        }
    }
    for (name, inner) in node.get("properties").and_then(Value::as_object).into_iter().flatten() {
        unportable(inner, &format!("{at}.{name}"), problems);
    }
    if let Some(items) = node.get("items") {
        unportable(items, &format!("{at}[]"), problems);
    }
    for (index, member) in node.get("anyOf").and_then(Value::as_array).into_iter().flatten().enumerate() {
        unportable(member, &format!("{at}|{index}"), problems);
    }
}

/// The reply schema goes to whatever model drives, through each provider's strict mode. A field written as
/// `["string", "null"]` with an enum is taken by one provider and refused by another at a run's first step.
#[test]
fn every_reply_schema_is_one_every_provider_takes() {
    // A vault with every part that adds to the reply: a detail typed by key, an answer to recall, the mail's code, a
    // saved sign-in.
    let full = Vault {
        fields: vec![
            crate::vault::Field::new("national_id", "National ID number", "", crate::vault::Policy::Ask, true),
            crate::vault::Field::new(crate::vault::MAIL_CODE_KEY, "The code from the e-mail", "", crate::vault::Policy::Fill, true),
        ],
        answers: vec![crate::vault::Answer { id: "why".into(), title: "Why".into(), text: "Because.".into() }],
        logins: vec![crate::vault::Login { key: "login_1".into(), host: "shop.example".into(), user: "jane".into(), policy: crate::vault::Policy::Fill }],
        ..Default::default()
    };
    for flags in 0..128u32 {
        let on = |bit: u32| flags & (1 << bit) != 0;
        let vault = if on(5) { full.clone() } else { Vault::default() };
        let mut problems = Vec::new();
        unportable(&reply_schema_with(on(0), on(1), on(2), on(3), &vault, on(4), on(6)), "reply", &mut problems);
        assert!(problems.is_empty(), "flags {flags:07b}: {problems:#?}");
    }
    // A task with no milestones is asked nothing of them.
    assert!(!reply_schema_for(true, true, true, true, &full, true).to_string().contains("\"milestone\""));
    assert!(reply_schema_with(true, true, true, true, &full, true, true).to_string().contains("\"milestone\""));
    let mut problems = Vec::new();
    unportable(&crate::history::summary::schema(), "summary", &mut problems);
    assert!(problems.is_empty(), "{problems:#?}");
}

#[test]
fn what_a_secret_typed_is_never_put_in_a_check_and_typing_the_map_can_answer_for_is_checked() {
    use crate::page::{PageMap, PageNode};
    let vp = Viewport { width: 800, height: 600, page_width: 800.0, page_height: 900.0, ..Default::default() };
    let node = |id: u32, role: &str, name: &str, kind: &str| PageNode { id, role: role.into(), name: name.into(), kind: kind.into(), x: 100.0, y: 10.0 * id as f64, w: 20.0, h: 10.0, ..Default::default() };
    let page = PageMap {
        nodes: vec![
            node(1, "textbox", "Email Address", ""),
            node(2, "textbox", "Password", "password"),
            node(3, "textbox", "Verify", "password"),
            node(4, "button", "Create Account", ""),
            node(5, "clickable", "", ""),
        ],
    };
    let written = vec![
        raw(r#"{"kind":"click","target":1}"#),
        raw(r#"{"kind":"type","text":"a@b.test"}"#),
        raw(r#"{"kind":"click","target":2}"#),
        raw(r#"{"kind":"type","text":"Hunter2!","secret":true,"check":"[2] value=\"Hunter2!\""}"#),
        raw(r#"{"kind":"click","target":3}"#),
        // Not marked secret, but into a password box.
        raw(r#"{"kind":"type","text":"Hunter2!","check":"[3] value=\"Hunter2!\""}"#),
        raw(r#"{"kind":"click","target":5}"#),
        raw(r#"{"kind":"type","text":"01"}"#),
        raw(r#"{"kind":"type","text":"already","check":"the model's own words"}"#),
        raw(r#"{"kind":"click","target":4}"#),
        raw(r#"{"kind":"type","text":"into a button"}"#),
    ];
    let (valid, dropped) = check_actions(1, written, &vp, 30, &[], Some(&page), &NoResolver);
    assert!(dropped.is_empty(), "{dropped:?}");
    let checks: Vec<&str> = valid.iter().map(|a| a.check.as_str()).collect();
    assert_eq!(checks[1], "[textbox \"Email Address\"] value~=\"a@b.test\"");
    assert_eq!((checks[3], checks[5]), ("", ""), "{checks:?}");
    assert_eq!(checks[7], "[clickable \"\"] value~=\"01\"");
    assert_eq!(checks[8], "the model's own words");
    assert_eq!(checks[10], "", "a button holds no typed value");
    assert!(checks.iter().all(|check| !check.contains("Hunter2")), "a secret typed is kept out of the checks");
}

#[test]
fn a_skill_action_is_in_the_schema_only_for_a_run_that_was_given_skills() {
    let vault = Vault::default();
    let without = reply_schema_with(true, true, true, true, &vault, true, true).to_string();
    let with = reply_schema_full(true, true, true, true, &vault, true, true, true).to_string();
    assert!(!without.contains("\"skill\"") && with.contains("\"skill\""), "{with}");
    // A run with no skills is asked for the same reply as before.
    assert_eq!(without, reply_schema_full(true, true, true, true, &vault, true, true, false).to_string());
}

#[test]
fn only_the_first_json_object_of_an_answer_is_kept_of_it() {
    assert_eq!(first_json_object(r#"{"a":1}"#), r#"{"a":1}"#);
    // Text before it, and a repeat of it after a stray tag: the object the run acts on, and no more.
    assert_eq!(first_json_object("Sure. {\"a\":{\"b\":\"}\"}} \n</STRAY>\n\n{\"a\":2}"), r#"{"a":{"b":"}"}}"#);
    // A code fence around it is not kept.
    assert_eq!(first_json_object("```json\n{\"a\":1}\n```"), r#"{"a":1}"#);
    // What holds no object that reads is given back as it is, trimmed.
    assert_eq!(first_json_object("  no object here  "), "no object here");
    assert_eq!(first_json_object("{ broken"), "{ broken");
    assert_eq!(first_json_object(""), "");
}
