use super::*;

fn node(id: u32, depth: u32, role: &str, name: &str, y: f64) -> PageNode {
    PageNode { id, depth, role: role.into(), name: name.into(), x: 10.0, y, w: 200.0, h: 20.0, ..Default::default() }
}

fn view(scroll_y: f64) -> Viewport {
    Viewport { width: 800, height: 600, scroll_y, page_height: 3000.0, ..Default::default() }
}

/// A page of a form with some of its fields below the screen, of kinds in no order that would have them folded as cards alike.
fn form() -> PageMap {
    let mut nodes = vec![node(1, 0, "main", "Order", 0.0), node(2, 1, "heading", "Order the parts", 10.0), node(3, 1, "text", "2 items", 40.0)];
    for id in 4..40 {
        let role = ["textbox", "checkbox", "combobox", "link", "button"][((id * id + id / 3 + 4) % 5) as usize];
        nodes.push(node(id, 1, role, &format!("Quantity of part number {id}, as it is in the list"), 40.0 + 25.0 * id as f64));
    }
    nodes.push(node(40, 1, "button", "Go on", 1100.0));
    PageMap { nodes }
}

fn at(map: &mut PageMap, id: u32) -> &mut PageNode {
    map.nodes.iter_mut().find(|node| node.id == id).unwrap()
}

#[test]
fn a_page_that_stays_as_it_was_but_for_a_scroll_is_told_by_what_is_on_the_screen_now() {
    let page = form();
    let (before, now) = (page.written(&view(0.0)), page.written(&view(500.0)));
    assert_eq!(now.since(&before).unwrap(), "VIEW y=500..1100 of 3000, from [18] to [39]");
    assert_eq!(before.text, page.text(&view(0.0)), "the map itself is written as it always was");
}

#[test]
fn a_field_that_holds_something_else_a_new_part_and_what_is_gone_are_told_by_number() {
    let before = form().written(&view(0.0));
    let mut page = form();
    // A field is filled in and has the keyboard, the count in the text changes, and all below the heading moves down.
    at(&mut page, 5).value = "12".into();
    at(&mut page, 5).states = vec!["focused".into()];
    at(&mut page, 3).name = "3 items".into();
    page.nodes.iter_mut().skip(3).for_each(|node| node.y += 30.0);
    // Two fields go, and a part with a field and words comes after the tenth.
    page.nodes.retain(|node| ![20, 21, 30].contains(&node.id));
    let place = page.nodes.iter().position(|node| node.id == 10).unwrap() + 1;
    page.nodes.splice(place..place, [node(41, 1, "group", "Colour", 330.0), node(42, 2, "checkbox", "Red", 340.0), node(43, 2, "text", "costs more", 350.0)]);
    let told = page.written(&view(0.0)).since(&before).unwrap();
    assert_eq!(
        told,
        "VIEW y=0..600 of 3000, from [1] to [19]\n\
         ~ \"3 items\" (was \"2 items\")\n\
         ~ textbox[5] \"Quantity of part number 5, as it is in the list\" value=\"12\" focused @10,195 200x20\n\
         after combobox[10] \"Quantity of part number 10, as it is in the l…\":\n\
         +   group[41] \"Colour\" @10,330 200x20\n\
         +     checkbox[42] \"Red\" @10,340 200x20\n\
         +     \"costs more\"\n\
         gone: [20]-[21], [30]"
    );
}

#[test]
fn the_keyboard_moving_on_and_a_change_out_of_sight_are_each_told_once() {
    let mut page = form();
    at(&mut page, 4).states = vec!["focused".into()];
    let before = page.written(&view(0.0));
    at(&mut page, 4).states.clear();
    at(&mut page, 6).states = vec!["focused".into()];
    // Where the keyboard is, is told beside the map.
    assert_eq!(page.written(&view(0.0)).since(&before).unwrap(), "VIEW y=0..600 of 3000, from [1] to [21]");
    at(&mut page, 39).value = "7".into();
    let told = page.written(&view(0.0)).since(&before).unwrap();
    assert_eq!(told.lines().skip(1).collect::<Vec<_>>(), ["~ link[39] \"Quantity of part number 39, as it is in the list\" value=\"7\" @10,1015 200x20"]);
}

#[test]
fn a_page_that_is_mostly_another_a_short_one_and_one_with_no_numbers_of_its_own_are_sent_whole() {
    let before = form().written(&view(0.0));
    let mut other = form();
    other.nodes.iter_mut().skip(5).for_each(|node| node.name = format!("{} of the other order", node.name));
    assert_eq!(other.written(&view(0.0)).since(&before), None);
    let short = PageMap { nodes: vec![node(1, 0, "button", "Go on", 10.0)] };
    assert_eq!(short.written(&view(0.0)).since(&short.written(&view(0.0))), None);
    let mut unnumbered = form();
    unnumbered.nodes.iter_mut().for_each(|node| node.id = 0);
    assert_eq!(unnumbered.written(&view(0.0)).since(&unnumbered.written(&view(0.0))), None);
}

#[test]
fn a_card_folded_into_one_line_is_told_whole_once_it_is_on_the_screen() {
    let mut nodes = vec![node(1, 0, "list", "Results", 0.0)];
    for card in 0..30u32 {
        let y = 20.0 + 90.0 * card as f64;
        nodes.push(node(2 + card * 3, 1, "listitem", "", y));
        nodes.push(node(3 + card * 3, 2, "link", &format!("The part of card {card} with a rather long name to it"), y));
        nodes.push(node(4 + card * 3, 2, "text", &format!("{card}.50 in stock"), y + 20.0));
    }
    let page = PageMap { nodes };
    let (before, now) = (page.written(&view(0.0)), page.written(&view(900.0)));
    let told = now.since(&before).unwrap();
    assert!(told.lines().any(|line| line.starts_with("+ ") && line.contains("link[33]")), "{told}");
    assert!(!told.contains("gone") && !told.contains("link[3]") && told.len() * 3 < now.text.len(), "{told}");
    // The last cards go. Their words, which had no number in the map, are given none now.
    let mut fewer = page.clone();
    fewer.nodes.truncate(1 + 27 * 3);
    let told = fewer.written(&view(0.0)).since(&before).unwrap();
    assert_eq!(told.lines().last(), Some("gone: [83]-[90]"));
}
