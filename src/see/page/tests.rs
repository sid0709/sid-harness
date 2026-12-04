use super::*;
use super::presentation::Block;

fn viewport(scroll_y: f64) -> Viewport {
    Viewport { width: 1280, height: 800, scroll_y, page_height: 1170.0, ..Default::default() }
}

#[test]
fn a_part_that_scrolls_on_its_own_says_where_it_stands_and_names_no_section() {
    let scroll = Scrolls { top: 600.0, view: 700.0, height: 3400.0, label: "Results".into() };
    let pane = PageNode { id: 4, role: "pane".into(), x: 0.0, y: 80.0, w: 400.0, h: 500.0, scroll: Some(scroll), ..Default::default() };
    assert_eq!(pane.line(), "pane[4] scrolls 600-1300 of 3400 (\"Results\") @0,80 400x500");
    let row = PageNode { id: 5, role: "link".into(), name: "Target".into(), depth: 1, x: 10.0, y: 100.0, w: 300.0, h: 40.0, ..Default::default() };
    let map = PageMap { nodes: vec![pane, row] };
    assert_eq!(map.identities()[1].section, "", "a pane's words are not a section of what it holds");
}

/// The map of a public service's form page, as the reference builder made it from the
/// accessibility tree and the DOM snapshot of a copy of the page.
fn service_form() -> PageMap {
    serde_json::from_str(include_str!("../fixtures/service.page.json")).unwrap()
}

/// Rows of a list the page draws over itself are in no node of the map, and the screen shows them: the browser reads
/// them off the picture and adds them at the end as `seen` nodes, which are listed apart, under their own heading,
/// numbered like a control, and counted as nothing the page itself holds.
#[test]
fn lines_read_off_the_screen_are_listed_apart_numbered_and_not_counted_as_the_page() {
    let node = |id: u32, role: &str, name: &str, y: f64| PageNode { id, role: role.into(), name: name.into(), x: 172.0, y, w: 160.0, h: 18.0, ..Default::default() };
    let mut map = PageMap { nodes: vec![node(1, "heading", "My Information", 100.0), node(2, "textbox", "How Did You Hear About Us?", 425.0), node(3, "button", "Save and Continue", 760.0)] };
    // Out of order on purpose: the list is written top to bottom.
    map.nodes.push(node(5, SEEN, "Referral", 501.0));
    map.nodes.push(node(4, SEEN, "External Career Site Sources", 469.0));
    map.annotate();
    let text = map.text(&viewport(0.0));
    let at = |needle: &str| text.find(needle).unwrap_or_else(|| panic!("{needle} is not in\n{text}"));
    assert!(at("button[3] \"Save and Continue\"") < at("SEEN ON THE SCREEN"), "the page's own lines come first: {text}");
    assert!(at("seen[4] \"External Career Site Sources\" @172,469 160x18") < at("seen[5] \"Referral\" @172,501 160x18"), "{text}");
    assert!(!text.contains("BELOW THE SCREEN") && !text.contains("MINIMAP"), "the lines are not folded into the page's parts: {text}");
    // They are controls to act on by number and by words, and nothing the page holds.
    assert!(map.nodes[3].is_control() && map.nodes[3].is_seen() && !map.nodes[0].is_seen());
    assert_eq!((map.controls(), map.mapped()), (2, 3));
    let only_seen = PageMap { nodes: vec![node(1, SEEN, "Loading", 100.0), node(2, SEEN, "Please wait", 130.0)] };
    assert_eq!(only_seen.mapped(), 0);
    // Two lines of the same words are told apart by their place, as twins of a control are.
    let twins = {
        let mut twins = PageMap { nodes: vec![node(1, SEEN, "Yes", 100.0), node(2, SEEN, "Yes", 300.0)] };
        twins.annotate();
        twins.text(&viewport(0.0))
    };
    assert!(twins.contains("seen[1] \"Yes\" #1") && twins.contains("seen[2] \"Yes\" #2"), "{twins}");
}

#[test]
fn the_map_reads_as_lines_with_live_state_and_the_rest_of_the_page_below() {
    let map = service_form();
    let text = map.text(&viewport(0.0));
    assert!(text.starts_with("VIEW y=0..800 of 1170\n"), "{text}");
    // The name comes from the alt of the image in the link; the state is the live one.
    assert!(text.contains("link[2] \"PORTAL\" @30,12 77x17"), "{text}");
    assert!(text.contains("    radio[10] \"Jobs, community work or training\" value=\"jobs\" checked @181,224 13x13"), "{text}");
    assert!(text.contains("radio[12] \"Passage (passing through a town)\" value=\"passage\" disabled"), "{text}");
    // A select's options have no box: they follow their list into the view.
    assert!(text.contains("combobox[15] \"Select a country\" value=\"United States\" hasPopup=menu @279,335 103x19\n    option[16] \"Choose\"\n    option[17] \"United States\" selected\n"), "{text}");
    // A pressed div with no role is a clickable, named from its text.
    assert!(text.contains("clickable[19] \"Community members plan Read about eligibility\" class=card"), "{text}");
    // The footer is out of view, and the page fits: it is listed whole, after the view, to
    // act on by number without a scroll.
    assert!(text.contains("\nBELOW THE SCREEN\ncontentinfo[23] @0,916 1280x254\n  heading[24] \"Support links\" level=2 @30,976 1220x28\n"), "{text}");
    assert!(text.contains("      link[27] \"Help\" @70,1024 33x17"), "{text}");
    assert!(!text.contains("MINIMAP"), "{text}");
    assert_eq!(map.controls(), 20);
}

#[test]
fn scrolling_moves_the_view_and_what_was_passed_is_listed_above() {
    let map = service_form();
    let text = map.text(&viewport(600.0));
    assert!(text.starts_with("VIEW y=600..1400 of 1170\n"));
    let (view, above) = text.split_once("\nABOVE THE SCREEN\n").unwrap();
    assert!(view.contains("link[27] \"Help\""), "{text}");
    assert!(!view.contains("radio[10]"), "{text}");
    assert!(above.contains("radio[10] \"Jobs, community work or training\""), "{text}");
    assert!(!text.contains("MINIMAP"), "{text}");
}

/// The same page, captured by the reference builder scrolled to its foot (370 px down), with
/// the viewport it reported. Page coordinates do not move with the scroll: the header's link
/// is at y=12 as it was, and the view shows the foot. A builder that added the scroll to
/// boxes the browser already gives from the document's top would put every node 370 px
/// lower, and the view would show what lies a screen above where the page is.
#[test]
fn a_map_captured_scrolled_keeps_page_coordinates_and_shows_the_view_it_was_at() {
    let fixture: serde_json::Value = serde_json::from_str(include_str!("../fixtures/service-scrolled.page.json")).unwrap();
    let map: PageMap = serde_json::from_value(fixture.clone()).unwrap();
    let viewport: Viewport = serde_json::from_value(fixture["viewport"].clone()).unwrap();
    assert_eq!(viewport.scroll_y, 370.0);
    let header = map.nodes.iter().find(|n| n.name == "PORTAL").unwrap();
    assert_eq!((header.x, header.y), (30.0, 12.0));
    let text = map.text(&viewport);
    assert!(text.starts_with("VIEW y=370..1170 of 1170\n"), "{text}");
    let (view, above) = text.split_once("\nABOVE THE SCREEN\n").unwrap();
    assert!(view.contains("link[27] \"Help\""), "{text}");
    assert!(!view.contains("radio[10]"), "{text}");
    assert!(above.contains("radio[10]"), "{text}");
}

/// The table's last row sat half below the screen in a run: the map held its cells, so the
/// model called the task done, while the person, reading the screen, saw the row cut off.
#[test]
fn a_node_the_screen_cuts_is_marked_so_it_is_scrolled_whole_into_view() {
    let map = PageMap {
        nodes: vec![
            PageNode { id: 1, role: "main".into(), y: 100.0, w: 1000.0, h: 3000.0, ..Default::default() },
            PageNode { id: 2, role: "text".into(), name: "Weekend".into(), depth: 1, y: 1700.0, w: 100.0, h: 20.0, ..Default::default() },
            PageNode { id: 3, role: "cell".into(), name: "10:00 to 16:00".into(), depth: 1, x: 443.0, y: 1845.0, w: 168.0, h: 89.0, ..Default::default() },
        ],
    };
    let text = map.text(&Viewport { width: 1254, height: 890, scroll_y: 1000.0, page_height: 3478.0, ..Default::default() });
    assert!(text.contains("\n  \"Weekend\"\n  cell[3] \"10:00 to 16:00\" @443,1845 168x89 (cut off at the screen's bottom)"), "{text}");
    assert!(text.contains("\nmain[1] @0,100 1000x3000\n"), "{text}");
}

#[test]
fn a_long_text_is_kept_whole_and_text_has_no_number() {
    let long = "A paragraph the browser holds to its end, however long it runs, with a figure at the very last: 42 kg.";
    let map = PageMap {
        nodes: vec![
            PageNode { id: 1, role: "text".into(), name: "A whole line".into(), y: 10.0, w: 100.0, h: 10.0, ..Default::default() },
            PageNode { id: 2, role: "text".into(), name: long.into(), y: 30.0, w: 100.0, h: 10.0, ..Default::default() },
        ],
    };
    let text = map.text(&viewport(0.0));
    assert!(text.contains(&format!("\n\"A whole line\"\n\"{long}\"")), "{text}");
}

#[test]
fn a_frame_hangs_under_its_line_in_page_coordinates() {
    let map: PageMap = serde_json::from_str(include_str!("../fixtures/frame.page.json")).unwrap();
    let text = map.text(&Viewport { width: 1280, height: 800, page_height: 800.0, ..Default::default() });
    assert!(text.contains("frame[3] \"Payment\" @300,150 400x300\n  textbox[4] \"Card number\" @404,170 185x21\n  button[5] \"Pay $10\""), "{text}");
    assert_eq!(map.nodes[3].frame, 1);
}

/// A design system's radios and checkboxes are transparent inputs over drawn circles, named by
/// their labels. A run that dropped them for their opacity saw nameless labels and read them one
/// by one until the stale count ended it.
#[test]
fn a_transparent_control_styled_through_its_label_keeps_its_line_and_name() {
    let map: PageMap = serde_json::from_str(include_str!("../fixtures/transparent.page.json")).unwrap();
    let text = map.text(&Viewport { width: 1280, height: 800, page_height: 800.0, ..Default::default() });
    assert!(text.contains("radio[5] \"Jobs, community work or training\" value=\"jobs\" @28,158 44x44"), "{text}");
    assert!(text.contains("checkbox[7] \"I agree to the terms\" value=\"on\" @28,208 44x44"), "{text}");
}

#[test]
fn a_run_of_cards_alike_is_folded_after_the_first_two() {
    let map: PageMap = serde_json::from_str(include_str!("../fixtures/shop.page.json")).unwrap();
    let text = map.text(&Viewport { width: 1280, height: 800, page_width: 1280.0, page_height: 1600.0, ..Default::default() });
    // The first two cards whole, the rest one line each with the number to act on.
    assert!(text.contains("link[13] \"Acer Aspire 5 15.6in Laptop (1)\" @29,289 274x120\nlink[14] \"Acer Aspire 5 15.6in Laptop (1)\" @29,427 274x22\n\"4.3 out of 5 stars\"\n  \"★★★★☆\"\n  \"(1,023)\"\n\"$199.00\"\nbutton[19] \"Add to cart\""), "{text}");
    assert!(text.contains("· link[27] \"Lenovo IdeaPad 3 (3)\"  \"$214.00\"  \"4.3 out of 5 stars\"  (+2 controls)"), "{text}");
    assert!(text.contains("· link[34] \"ASUS Vivobook 16 (4)\""), "{text}");
    assert!(!text.contains("button[33]"), "{text}");
    // The controls above the list are untouched.
    assert!(text.contains("searchbox[2] \"Search Shopmart\" value=\"laptop\""), "{text}");
    let (view, below) = text.split_once("\nBELOW THE SCREEN\n").unwrap();
    let lines = view.lines().count();
    assert!(lines < 60, "{lines} lines:\n{text}");
    // The rest of the page follows in the same form, folded alike, down to the pagination,
    // which the model can press without scrolling to it.
    assert!(below.contains("· button[82] \"Add to cart\"  \"$274.00\""), "{text}");
    assert!(below.contains("link[129] \"Next\""), "{text}");
}

#[test]
fn a_run_of_boxes_alike_is_folded_with_what_each_holds_and_its_state() {
    // A code in eight boxes, as the map had them: each a textbox with the character as its text.
    let mut nodes = vec![PageNode { id: 1, role: "group".into(), name: "A verification code was sent".into(), depth: 0, x: 80.0, y: 100.0, w: 852.0, h: 146.0, ..Default::default() }];
    for (i, c) in "w1RZEYyn".chars().enumerate() {
        let x = 80.0 + 58.0 * i as f64;
        let states = if i == 7 { vec!["required".to_string(), "invalid".to_string(), "focused".to_string()] } else { vec!["required".to_string(), "invalid".to_string()] };
        nodes.push(PageNode { id: 10 + 2 * i as u32, role: "textbox".into(), name: if i == 0 { "Security code".into() } else { String::new() }, depth: 1, x, y: 200.0, w: 50.0, h: 60.0, value: c.to_string(), states, ..Default::default() });
        nodes.push(PageNode { id: 11 + 2 * i as u32, role: "text".into(), name: c.to_string(), depth: 2, x: x + 20.0, y: 220.0, w: 10.0, h: 20.0, ..Default::default() });
    }
    let map = PageMap { nodes };
    let text = map.text(&Viewport { width: 1000, height: 800, page_width: 1000.0, page_height: 800.0, ..Default::default() });
    // The first two boxes whole, the rest one line each: and each line says what its box holds.
    assert!(text.contains("textbox[10] \"Security code\" value=\"w\" required invalid @80,200 50x60"), "{text}");
    for (i, c) in "w1RZEYyn".chars().enumerate().skip(2) {
        assert!(text.contains(&format!("· textbox[{}] value=\"{c}\" required invalid", 10 + 2 * i)), "{text}");
    }
    // The state the page gives the box that has the keyboard is not lost in the fold either.
    assert!(text.contains("textbox[24] value=\"n\" required invalid focused"), "{text}");
    // A value is cut, and a card with no value or state is folded as it was.
    let wide = PageNode { id: 7, role: "textbox".into(), value: "x".repeat(100), ..Default::default() };
    let long = Block { nodes: vec![&wide], shape: vec!["textbox"] };
    assert_eq!(long.folded(), format!("· textbox[7] value=\"{}\"", "x".repeat(FOLDED_VALUE_CHARS)));
}

#[test]
fn a_table_is_never_folded_and_a_folded_block_keeps_its_first_words() {
    // A price table: a header row of four column headers alike in shape (a header with two
    // lines of text), which a fold would cut from the third on.
    let node = |id: u32, role: &str, name: &str, depth: u32, x: f64| PageNode { id, role: role.into(), name: name.into(), depth, x, y: 100.0, w: 120.0, h: 80.0, ..Default::default() };
    let mut nodes = vec![node(1, "table", "", 0, 0.0), node(2, "row", "", 1, 0.0), node(3, "columnheader", "", 2, 0.0)];
    let mut id = 4;
    for (n, fare) in ["Plan Basic", "Plan Standard", "Plan Plus", "Plan Premium"].iter().enumerate() {
        let x = 120.0 * (n as f64 + 1.0);
        nodes.push(node(id, "columnheader", fare, 2, x));
        let (first, second) = fare.split_once(' ').unwrap();
        nodes.push(node(id + 1, "text", first, 3, x));
        nodes.push(node(id + 2, "text", second, 3, x));
        id += 3;
    }
    let map = PageMap { nodes };
    let text = map.text(&Viewport { width: 1280, height: 800, page_width: 1280.0, page_height: 800.0, ..Default::default() });
    for fare in ["Plan Basic", "Plan Standard", "Plan Plus", "Plan Premium"] {
        assert!(text.contains(&format!("columnheader[{}] \"{fare}\"", map.nodes.iter().find(|n| n.name == fare).unwrap().id)), "{text}");
    }
    assert!(!text.contains('·'), "{text}");
    // Outside a table, a run of blocks with no control and no figure folds to its first words.
    let block = Block { nodes: vec![&map.nodes[4], &map.nodes[5]], shape: vec!["text", "text"] };
    assert_eq!(block.folded(), "      · \"Plan\"");
    // One whose first node is more than a line of text (a header that opens its part of a list of filters) keeps
    // that node's number, to act on.
    let header = PageNode { id: 40, role: "group".into(), name: " Price".into(), depth: 1, ..Default::default() };
    let words = PageNode { id: 41, role: "text".into(), name: "Price".into(), depth: 2, ..Default::default() };
    let block = Block { nodes: vec![&header, &words], shape: vec!["group", "text"] };
    assert_eq!(block.folded(), "  · group[40] \" Price\"");
}

#[test]
fn over_budget_the_far_part_of_the_page_goes_first_then_text_in_view_and_controls_stay() {
    let map = service_form();
    let full = map.text(&viewport(0.0));
    // A little over: the last lines below the screen go, summed up in the minimap instead;
    // the view keeps its text.
    let small = map.text_within(&viewport(0.0), full.len() - 40);
    assert!(small.contains("\"You need a plan if you are staying for more than 6 weeks.\""), "{small}");
    assert!(small.contains("\nBELOW THE SCREEN\ncontentinfo[23]"), "{small}");
    assert!(!small.contains("link[34]"), "{small}");
    assert!(small.contains("\nMINIMAP\n  y=800..1600  "), "{small}");
    assert!(small.ends_with("lines left out for room)"), "{small}");
    // Far over: the text in view goes too; the controls in view stay, and the rest of the
    // page is a minimap line.
    let tiny = map.text_within(&viewport(0.0), 1);
    assert!(tiny.contains("button[20] \"Continue\""), "{tiny}");
    assert!(!tiny.contains("\"You need a plan"), "{tiny}");
    assert!(!tiny.contains("BELOW THE SCREEN") && tiny.contains("MINIMAP\n  y=800..1600  5 controls"), "{tiny}");
}

#[test]
fn a_long_page_lists_the_nearest_screens_whole_and_sums_up_the_rest() {
    let map: PageMap = serde_json::from_str(include_str!("../fixtures/shop.page.json")).unwrap();
    let viewport = Viewport { width: 1280, height: 800, page_width: 1280.0, page_height: 1600.0, ..Default::default() };
    let text = map.text_within(&viewport, 2500);
    assert!(text.contains("button[4] \"Search\""), "{text}");
    assert!(text.contains("\nMINIMAP\n  y=800..1600  ") && text.ends_with("lines left out for room)"), "{text}");
    assert!(text.len() <= 2500 + 40, "{}", text.len());
}

#[test]
fn a_page_read_out_of_sight_is_its_words_in_order_without_numbers() {
    let node = |id: u32, role: &str, name: &str, depth: u32| PageNode { id, role: role.into(), name: name.into(), depth, w: 10.0, h: 10.0, ..Default::default() };
    let mut checked = node(4, "checkbox", "Large print", 1);
    checked.states = vec!["checked".into(), "focused".into()];
    let map = PageMap { nodes: vec![node(1, "heading", "Reading room", 0), node(2, "list", "", 0), node(3, "text", "40 seats by the window", 1), checked] };
    let text = map.reading_text(1000);
    assert_eq!(text, "heading \"Reading room\"\n  \"40 seats by the window\"\n  checkbox \"Large print\" checked\n");
    assert!(!text.contains('['), "no numbers: nothing on it is acted on");
    let cut = map.reading_text(40);
    assert!(cut.ends_with("(the rest of the page did not fit)\n"), "{cut}");
}

/// Two work-history entries alike, as a recorded form listed them: a group for each, a checkbox, and a
/// date of two unnamed parts.
fn entries() -> PageMap {
    let node = |id: u32, role: &str, name: &str, depth: u32| PageNode { id, role: role.into(), name: name.into(), depth, x: 10.0, y: 10.0 * id as f64, w: 20.0, h: 10.0, ..Default::default() };
    let mut nodes = vec![node(29, "group", "Work Experience", 0)];
    for (first, title) in [(30, "Work Experience 1"), (50, "Work Experience 2")] {
        nodes.extend([
            node(first, "group", title, 1),
            node(first + 1, "heading", title, 2),
            node(first + 2, "textbox", "Job Title", 2),
            node(first + 3, "checkbox", "I currently work here", 2),
            node(first + 4, "group", "From", 2),
            node(first + 5, "clickable", "", 3),
            node(first + 6, "clickable", "", 3),
            node(first + 7, "button", "Delete", 2),
        ]);
    }
    nodes.push(node(90, "button", "Add Another", 1));
    PageMap { nodes }
}

#[test]
fn controls_with_twins_are_told_apart_by_their_section_and_their_place() {
    let map = entries();
    let (_, first) = map.identity(33).unwrap();
    let (_, second) = map.identity(53).unwrap();
    // A part that only begins the next one's words is left out of the section.
    assert_eq!((first.section.as_str(), first.nth, first.alike), ("Work Experience 1", 0, 2));
    assert_eq!((second.section.as_str(), second.nth, second.alike), ("Work Experience 2", 0, 2));
    // The two unnamed parts of a date are told apart by place within their own group.
    let (_, month) = map.identity(35).unwrap();
    let (_, year) = map.identity(56).unwrap();
    assert_eq!((month.section.as_str(), month.nth, month.alike), ("Work Experience 1 > From", 1, 4));
    assert_eq!((year.section.as_str(), year.nth), ("Work Experience 2 > From", 2));
    // A control with no twin needs no place, and is told in no section.
    let (_, add) = map.identity(90).unwrap();
    assert_eq!((add.section.as_str(), add.nth, add.alike), ("Work Experience", 0, 1));
    assert!(map.identity(999).is_none());
    // What the model reads: the number of the one it means, in the section it means.
    let mut map = entries();
    map.annotate();
    let text = map.text(&Viewport { width: 800, height: 600, page_width: 800.0, page_height: 900.0, ..Default::default() });
    assert!(text.contains("checkbox[33] \"I currently work here\" in \"Work Experience 1\""), "{text}");
    assert!(text.contains("checkbox[53] \"I currently work here\" in \"Work Experience 2\""), "{text}");
    assert!(text.contains("clickable[35] in \"Work Experience 1 > From\" #1") && text.contains("clickable[56] in \"Work Experience 2 > From\" #2"), "{text}");
    assert!(text.contains("button[90] \"Add Another\" @") && !text.contains("\"Add Another\" in"), "{text}");
    // Before annotate, or for a page nothing repeats on, the map reads as it always did.
    let plain = entries().text(&Viewport { width: 800, height: 600, page_width: 800.0, page_height: 900.0, ..Default::default() });
    assert!(!plain.contains(" in \"Work Experience"), "{plain}");
}
