use super::*;
use crate::page::{PageMap, PageNode};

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

/// A sign-in dialog as a page draws one: two tabs, and under them a button drawn as a heading, which the map lists as such.
fn sign_in() -> PageMap {
    let node = |id: u32, role: &str, name: &str, depth: u32, x: f64, y: f64, w: f64, h: f64| PageNode { id, role: role.into(), name: name.into(), depth, x, y, w, h, ..Default::default() };
    PageMap {
        nodes: vec![
            node(9, "button", "SIGN IN", 0, 1060.0, 1020.0, 120.0, 36.0),
            node(14, "dialog", "Welcome to the harbour", 0, 444.0, 1147.0, 488.0, 616.0),
            node(16, "group", "Account type", 1, 476.0, 1251.0, 424.0, 40.0),
            node(17, "link", "Companies", 2, 688.0, 1251.0, 212.0, 40.0),
            node(18, "heading", "Sign in with Harbour", 1, 476.0, 1327.0, 424.0, 24.0),
            node(24, "button", "SIGN IN", 1, 476.0, 1571.0, 424.0, 48.0),
        ],
    }
}

/// The page is scrolled down by 1000: the picture's points are that much above the page's.
fn on_sign_in(action: &str, resolver: &dyn LabelResolver) -> (Vec<Option<u32>>, Vec<String>) {
    let vp = Viewport { width: 1376, height: 910, page_width: 1376.0, page_height: 9510.0, scroll_y: 1000.0, ..Default::default() };
    let (valid, dropped) = check_actions(1, vec![raw(action)], &vp, 30, &[], Some(&sign_in()), resolver);
    (valid.iter().map(|action| action.target.as_ref().map(|target| target.id)).collect(), dropped)
}

/// The run of 2026-12-23 that left for another site: the words and the point were the button's, the number the tab's above it.
#[test]
fn where_the_words_and_the_point_are_one_controls_it_is_that_one_whatever_the_number_with_nothing_asked() {
    let resolver = Picks::of(None);
    let click = r#"{"kind":"click","target":17,"x":625,"y":338,"label":"Sign in with Harbour","commit":"attest","check":"[17] focused"}"#;
    assert_eq!(on_sign_in(click, &resolver), (vec![Some(18)], vec![]));
    assert!(resolver.asked.lock().unwrap().is_empty());
    // A number whose control shares a word with the label is as wrong when the point says so too.
    let click = r#"{"kind":"click","target":24,"x":625,"y":338,"label":"Sign in with Harbour"}"#;
    assert_eq!(on_sign_in(click, &resolver), (vec![Some(18)], vec![]));
}

#[test]
fn a_button_drawn_as_a_heading_is_put_to_the_resolver_when_the_number_has_nothing_of_the_words() {
    let resolver = Picks::of(Some(18));
    let click = r#"{"kind":"click","target":17,"x":0,"y":0,"label":"Sign in with Harbour"}"#;
    assert_eq!(on_sign_in(click, &resolver), (vec![Some(18)], vec![]));
    assert_eq!(*resolver.asked.lock().unwrap(), vec![("Sign in with Harbour".to_string(), 17, vec![18])]);
    // The label is the name of the part the numbered control stands in, which says where it is and not what it is.
    let resolver = Picks::of(Some(16));
    assert_eq!(on_sign_in(r#"{"kind":"click","target":17,"label":"Account type"}"#, &resolver), (vec![Some(17)], vec![]));
    assert!(resolver.asked.lock().unwrap().is_empty(), "{:?}", resolver.asked.lock().unwrap());
}

#[test]
fn a_click_whose_words_and_point_are_both_not_the_numbers_is_not_sent_and_says_why() {
    let (sent, dropped) = on_sign_in(r#"{"kind":"click","target":17,"x":625,"y":600,"label":"Go on as a guest"}"#, &Picks::of(None));
    assert!(sent.is_empty());
    assert!(dropped[0].contains("[17] is link \"Companies\"") && dropped[0].contains("\"Go on as a guest\"") && dropped[0].contains("x and y 0"), "{dropped:?}");
}

/// Five of the six recorded clicks whose point lay elsewhere had the right number.
#[test]
fn a_point_elsewhere_alone_holds_nothing_back() {
    for click in [
        r#"{"kind":"click","target":17,"x":625,"y":600,"label":"Companies"}"#,
        r#"{"kind":"click","target":17,"x":625,"y":600,"label":"the companies tab"}"#,
        r#"{"kind":"click","target":17,"x":625,"y":600}"#,
        r#"{"kind":"click","target":17,"x":790,"y":270,"label":"Go on as a guest"}"#,
        r#"{"kind":"click","target":17,"x":683,"y":247,"label":"Go on as a guest"}"#,
    ] {
        assert_eq!(on_sign_in(click, &Picks::of(None)), (vec![Some(17)], vec![]), "{click}");
    }
}
