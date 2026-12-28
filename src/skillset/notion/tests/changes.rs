//! What is written, changed, put in the trash and brought back, against a Notion that keeps it (`kept.rs`).

use serde_json::{Value, json};

use super::kept::{Answer, Notion, notion, site};
use super::run;

/// What a script gives, as JSON, on this Notion.
fn given(notion: &Notion, source: &str) -> Value {
    let (answer, _) = run(source, true, site(notion));
    let answer = answer.unwrap_or_else(|error| panic!("{error}\n{source}"));
    serde_json::from_str(&answer).unwrap_or(Value::String(answer))
}

fn refused(notion: &Notion, source: &str) -> String {
    let before = notion.lock().unwrap().changes.len();
    let (answer, _) = run(source, true, site(notion));
    assert_eq!(notion.lock().unwrap().changes.len(), before, "nothing is changed: {source}");
    answer.unwrap_err()
}

const FORMS: &str = "# Goals\n#### Four\nWords with **bold**, *it*, `a*b*`, ~~no~~, snake_case and a [link](https://example.com/a_b).\nSee https://example.com/bare.\n- one\n  - inside\n    more of it\n- two\n1. first\n- [ ] to do\n- [x] done\n> Quote\n---\n| Name | Price |\n| --- | --- |\n| One | $1 |\n| **Two** | a \\| b |\n```js\nconst a = 1;\n  b();\n```\n![Logo](https://example.com/a.png)";

#[test]
fn a_page_with_no_parent_is_a_private_one_and_comes_back_as_the_markdown_it_was_made_of() {
    let notion = notion();
    let made = given(&notion, &format!("return await notion.createPage(null, 'Plan', {FORMS:?});"));
    assert_eq!((&made["verified"], &made["private"], &made["workspace"], &made["wrote"]), (&json!(true), &json!(true), &json!("Acme"), &json!("20 of 20 blocks")));
    let shown = FORMS.replace("#### Four", "### Four").replace("```js", "```JavaScript").replace("![Logo](https://example.com/a.png)", "Picture: Logo https://example.com/a.png");
    assert_eq!(made["saved"].as_str().unwrap(), shown);
    let id = made["id"].as_str().unwrap();
    let kept = notion.lock().unwrap();
    let page = &kept.records[&("block".to_string(), id.to_string())];
    assert_eq!((&page["parent_table"], &page["permissions"][0]["role"]), (&json!("space"), &json!("editor")));
    let view = kept.records.iter().find(|((table, _), _)| table == "space_view").unwrap().1;
    assert_eq!(view["private_pages"], json!([id]));
    drop(kept);
    let read = given(&notion, &format!("return await notion.getPage({:?});", made["url"].as_str().unwrap()));
    assert_eq!((read["title"].as_str(), read["markdown"].as_str()), (Some("Plan"), Some(shown.as_str())));
    assert!(refused(&notion, "return await notion.createPage('Some page', 'Title');").contains("notion.search"));
}

#[test]
fn what_a_page_says_is_changed_where_it_stands_all_of_it_as_one_change() {
    let notion = notion();
    let id = given(&notion, &format!("return (await notion.createPage(null, 'Plan', {FORMS:?})).id;"));
    let source = format!(
        "return await notion.edit({id}, [
            {{ find: 'bold', replace: 'strong' }}, {{ find: 'https://example.com/bare', replace: '[there](https://example.com/there)' }},
            {{ check: '- [ ] to do' }}, {{ uncheck: 'done' }},
            {{ after: '- one', insert: '- and a half\\n  - with this' }}, {{ before: '# Goals', insert: 'First' }},
            {{ after: '| One | $1 |', insert: '| Half | $0.5 |' }}, {{ find: '| One | $1 |', replace: '| Uno | $1 |' }}, {{ find: 'a | b', replace: 'c' }},
            {{ remove: 'Quote' }}, {{ find: 'first', replace: '' }}, {{ find: 'two', style: 'to-do' }}, {{ find: 'Four', style: 'italic' }}, {{ append: 'Last' }} ]);"
    );
    let changed = given(&notion, &source);
    let shown = "First\n# Goals\n### *Four*\nWords with **strong**, *it*, `a*b*`, ~~no~~, snake_case and a [link](https://example.com/a_b).\nSee [there](https://example.com/there).\n- one\n  - inside\n    more of it\n- and a half\n  - with this\n- [ ] two\n- [x] to do\n- [ ] done\n---\n| Name | Price |\n| --- | --- |\n| Uno | $1 |\n| Half | $0.5 |\n| **Two** | c |\n```JavaScript\nconst a = 1;\n  b();\n```\nPicture: Logo https://example.com/a.png\nLast";
    assert_eq!((changed["verified"].as_bool(), changed["changes"].as_u64(), changed["saved"].as_str()), (Some(true), Some(14), Some(shown)));
    assert!(changed["lines"].as_array().unwrap().contains(&json!("| Uno | $1 |")), "{changed}");
    assert_eq!(notion.lock().unwrap().changes.len(), 2, "the page, and one change of it");
}

#[test]
fn a_change_that_finds_no_block_or_several_changes_nothing_and_says_which() {
    let notion = notion();
    let id = given(&notion, "return (await notion.createPage(null, 'Plan', '- one\\n- gone one\\n- [ ] ask Bo\\n- ask Bo again')).id;");
    let error = refused(&notion, &format!("return await notion.edit({id}, [{{ find: 'gone', replace: 'x' }}, {{ find: 'nowhere', replace: 'x' }}]);"));
    assert!(error.contains("Nothing was changed") && error.contains("\"nowhere\"") && error.contains("getPage"), "{error}");
    let error = refused(&notion, &format!("return await notion.edit({id}, {{ find: 'one', replace: 'x' }});"));
    assert!(error.contains("2 places") && error.contains("\"- gone one\"") && error.contains("all: true"), "{error}");
    let error = refused(&notion, &format!("return await notion.edit({id}, {{ remove: 'ask' }});"));
    assert!(error.contains("2 blocks say") && error.contains("\"- [ ] ask Bo\""), "{error}");
    assert!(refused(&notion, &format!("return await notion.edit({id}, {{ search: 'one' }});")).contains("{find: \"old words\", replace: \"new words\"}"));
    // The block that says just this is meant, though another says it among more; and a tick is only looked for among the to-dos.
    let changed = given(&notion, &format!("return await notion.edit({id}, [{{ remove: 'one' }}, {{ check: 'ask Bo' }}]);"));
    assert_eq!(changed["saved"], "- gone one\n- [x] ask Bo\n- ask Bo again");
    let changed = given(&notion, &format!("return await notion.edit({id}, {{ find: 'ask Bo', replace: 'ask Al', all: true }});"));
    assert_eq!(changed["saved"], "- gone one\n- [x] ask Al\n- ask Al again");
}

#[test]
fn a_database_is_made_and_its_rows_are_written_by_the_names_of_the_columns() {
    let notion = notion();
    let made = given(
        &notion,
        "const page = await notion.createPage(null, 'Plan', '');
         const db = await notion.createDatabase(page.id, 'Tasks', { Name: 'title', Status: ['To do', 'Done'], Due: 'date', Price: 'number', Paid: 'checkbox', Tags: 'tags' }, [{ Name: 'One', Status: 'to do', Due: '2027-01-05', Price: 3.5, Paid: false, Tags: ['a', 'b'] }]);
         return { page: page.id, db };",
    );
    let (page, db) = (&made["page"], &made["db"]);
    assert_eq!((db["name"].as_str(), &db["columns"][0], &db["types"]["Status"]), (Some("Tasks"), &json!("Name"), &json!("select: To do, Done")));
    let row = &db["rows"][0];
    assert_eq!((&row["Status"], &row["Due"], &row["Price"], &row["Paid"], &row["Tags"]), (&json!("To do"), &json!("2027-01-05"), &json!("3.5"), &json!("No"), &json!("a,b")));
    // The page that holds one database names it too; a new option is one from then on; a row has a page of its own.
    let added = given(&notion, &format!("return await notion.addRow({page}, {{ name: 'Two', Status: 'Waiting', Due: {{ start: '2027-02-01 14:00', end: '2027-02-01 15:30' }}, Price: '$1,200' }}, '# Inside');"));
    let two = &added["rows"][0];
    assert_eq!((&two["Status"], &two["Due"], &two["Price"]), (&json!("Waiting"), &json!("2027-02-01 14:00 → 2027-02-01 15:30"), &json!("1200")));
    let set = given(&notion, &format!("await notion.setRow({}, {{ Status: 'Done', Price: null, Paid: 'yes' }}); return await notion.getPage({});", two["id"], two["id"]));
    assert_eq!((&set["properties"]["Status"], &set["properties"]["Paid"], &set["properties"]["Price"], &set["markdown"]), (&json!("Done"), &json!("Yes"), &json!(""), &json!("# Inside")));
    let query = given(&notion, &format!("return await notion.queryDatabase({});", db["id"]));
    assert_eq!((query["rows"].as_array().unwrap().len(), &query["types"]["Status"]), (2, &json!("select: To do, Done, Waiting")));
    // A page made in a database is a row of it.
    let third = given(&notion, &format!("return (await notion.createPage({}, 'Three', '- x')).rows[0].Name;", db["id"]));
    assert_eq!(third, "Three");
    for (values, why) in [("{ Colour: 'red' }", "no column \"Colour\"; its columns are Name (title), Status (select)"), ("{ Name: 'x', Due: 'tomorrow' }", "\"2027-01-15\""), ("{ Price: 'much' }", "takes a number"), ("'x'", "A row is {column: value}")] {
        let error = refused(&notion, &format!("return await notion.addRow({}, {values});", db["id"]));
        assert!(error.contains(why), "{error}");
    }
    assert!(refused(&notion, &format!("return await notion.setRow({page}, {{ Status: 'Done' }});")).contains("no row of a database"));
    let renamed = given(&notion, &format!("await notion.setTitle({}, 'Jobs'); return (await notion.getPage({page})).markdown;", db["id"]));
    assert!(renamed.as_str().unwrap().starts_with(&format!("Database: Jobs ({})", db["id"].as_str().unwrap())), "{renamed}");
}

#[test]
fn a_page_goes_to_the_trash_and_comes_back_and_a_comment_is_read_with_its_page() {
    let notion = notion();
    let ids = given(&notion, "const page = await notion.createPage(null, 'Plan', 'Words'); const sub = await notion.createPage(page.id, 'Below', 'More'); await notion.comment(page.id, 'Looks **good**'); await notion.comment(page.url, 'And this', { on: 'Words' }); return [page.id, sub.id];");
    let read = given(&notion, &format!("return await notion.getPage({});", ids[0]));
    let mut comments = read["comments"].as_array().unwrap().clone();
    comments.sort_by_key(|comment| comment["words"].to_string());
    assert_eq!(comments, [json!({"by": "Ana", "words": "And this", "on": "Words"}), json!({"by": "Ana", "words": "Looks **good**"})]);
    let gone = given(&notion, &format!("const gone = await notion.trash({}); return [gone, (await notion.getPage({})).markdown, (await notion.search('Below')).length, (await notion.search('Below', {{ trash: true }})).length];", ids[1], ids[0]));
    assert_eq!((&gone[0]["inTrash"], &gone[0]["pages"][0]["title"], &gone[1], &gone[2], &gone[3]), (&json!(true), &json!("Below"), &json!("Words"), &json!(0), &json!(1)));
    let back = given(&notion, &format!("await notion.restore([{}]); return (await notion.getPage({})).markdown;", ids[1], ids[0]));
    assert_eq!(back, format!("Words\nSub-page: Below ({})", ids[1].as_str().unwrap()));
    // The private page itself, out of the list of them and into it again.
    given(&notion, &format!("return await notion.trash({});", ids[0]));
    let private = || notion.lock().unwrap().records.iter().find(|((table, _), _)| table == "space_view").unwrap().1["private_pages"].clone();
    assert_eq!(private(), json!([]));
    given(&notion, &format!("return await notion.restore({});", ids[0]));
    assert_eq!(private(), json!([ids[0]]));
}

#[test]
fn a_change_whose_answer_never_came_is_looked_for_and_never_sent_again() {
    let notion = notion();
    let id = given(&notion, "return (await notion.createPage(null, 'Plan', 'One')).id;");
    notion.lock().unwrap().answer = Answer::DoneAndLost;
    let written = given(&notion, &format!("return await notion.appendMarkdown({id}, 'Two');"));
    assert_eq!((&written["verified"], &written["saved"]), (&json!(true), &json!("Two")), "what stands there was written");
    notion.lock().unwrap().answer = Answer::Lost;
    let error = refused(&notion, &format!("return await notion.edit({id}, {{ find: 'Two', replace: 'Three' }});"));
    assert!(error.contains("It is not sure that the page was changed") && error.contains("before you do it again"), "{error}");
    assert_eq!(given(&notion, &format!("return (await notion.getPage({id})).markdown;")), "One\nTwo");
}

#[test]
fn a_call_on_notion_itself_goes_to_the_workspace_that_holds_the_page() {
    let notion = notion();
    let id = given(&notion, "return (await notion.createPage(null, 'Plan', 'One')).id;");
    notion.lock().unwrap().two_spaces = true;
    assert_eq!(given(&notion, &format!("return (await notion.getPage({id})).markdown;")), "One");
    assert_eq!(given(&notion, "return (await notion.search('Plan')).map((page) => page.title + ' in ' + page.workspace);"), json!(["Plan in Acme"]));
    let changed = given(&notion, &format!("return (await notion.edit({id}, {{ append: 'Two' }})).saved;"));
    assert_eq!(changed, "One\nTwo");
    assert_eq!(given(&notion, &format!("return [(await notion.trash({id})).inTrash, (await notion.restore({id})).inTrash];")), json!([true, false]));
    let error = refused(&notion, &format!("const n = await notion.getClient('another'); return await n.trash({id});"));
    assert!(error.contains("Notion shows no page") && error.contains("in Another"), "{error}");
}
