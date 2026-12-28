//! The Sheets skill reads a spreadsheet's sheets from Sheets' plain view of it and a sheet's values from its CSV export, as
//! the account the address names. The ids and values are made up.

use serde_json::json;

use super::read::{a1, csv, letters};
use super::*;
use crate::skillset::testing::{FakeSite, call};

const ID: &str = "1ZyXwVuTsRqPoNmLkJiHgFeDcBa9876543210";

fn view() -> String {
    let headers = |gid: &str, cols: usize, rows: usize| {
        let mut table = (0..cols).map(|c| format!("<th id=\"{gid}C{c}\">")).collect::<String>();
        table.push_str(&(0..rows).map(|r| format!("<th id=\"{gid}R{r}\">")).collect::<String>());
        table
    };
    format!(
        "<html><head><title>Budget &amp; Plan - Google スプレッドシート</title></head><body><ul id=\"sheet-menu\"><li id=\"sheet-button-0\"><a href=\"#\">Summary</a></li><li id=\"sheet-button-987654\" class=\"\"><a href=\"#\">Q1 &amp; Q2</a></li></ul><div id=\"0\">{}</div><div id=\"987654\">{}</div></body></html>",
        headers("0", 3, 2),
        headers("987654", 2, 4)
    )
}

#[test]
fn a_sheet_is_named_by_its_address_with_its_account_and_its_gid() {
    let mut site = FakeSite::new();
    let parsed = call(&SKILL, "parseUrl", &[json!(format!("https://docs.google.com/spreadsheets/u/2/d/{ID}/edit#gid=987654"))], &mut site).unwrap();
    assert_eq!(parsed, json!({"spreadsheetId": ID, "uid": 2, "gid": "987654"}));
    let found = json!({"id": ID, "name": "Budget", "url": format!("https://docs.google.com/spreadsheets/u/2/d/{ID}/edit")});
    assert_eq!(call(&SKILL, "parseUrl", &[found], &mut site).unwrap()["uid"], 2, "a file as a search of the drive gave it");
    let edit = call(&SKILL, "editUrl", &[json!(format!("https://docs.google.com/spreadsheets/d/{ID}/edit?gid=5"))], &mut site).unwrap();
    assert_eq!(edit["url"], format!("https://docs.google.com/spreadsheets/d/{ID}/edit#gid=5"));
}

#[test]
fn the_sheets_and_their_sizes_are_the_plain_views() {
    let mut site = FakeSite::new().get(&format!("https://docs.google.com/spreadsheets/d/{ID}/htmlview"), 200, &view());
    let info = call(&SKILL, "getSpreadsheetInfo", &[json!(format!("https://docs.google.com/spreadsheets/d/{ID}/edit"))], &mut site).unwrap();
    assert_eq!(info, json!({"docTitle": "Budget & Plan", "sheets": [
        {"name": "Summary", "gid": "0", "gridId": "0", "size": {"rows": 2, "cols": 3}},
        {"name": "Q1 & Q2", "gid": "987654", "gridId": "987654", "size": {"rows": 4, "cols": 2}},
    ]}));
}

#[test]
fn a_sheets_cells_are_its_csv_with_their_addresses_and_a_cell_is_read_alone() {
    let csv_text = "Item,Cost,Paid\r\n\"Rent, March\",1200.5,TRUE\r\n\"Said \"\"hi\"\"\",,FALSE\r\n";
    let mut site = FakeSite::new()
        .get(&format!("https://docs.google.com/spreadsheets/u/1/d/{ID}/htmlview"), 200, &view())
        .get(&format!("https://docs.google.com/spreadsheets/u/1/d/{ID}/export?format=csv&gid=987654"), 200, csv_text);
    let target = json!(format!("https://docs.google.com/spreadsheets/u/1/d/{ID}/edit#gid=987654"));
    let sheet = call(&SKILL, "readSheet", std::slice::from_ref(&target), &mut site).unwrap();
    assert_eq!((sheet["name"].clone(), sheet["docTitle"].clone(), sheet["size"].clone()), (json!("Q1 & Q2"), json!("Budget & Plan"), json!({"rows": 3, "cols": 3})));
    let cells = sheet["cells"].as_array().unwrap();
    assert_eq!(cells[3], json!({"cell": "A2", "row": 2, "col": 0, "colLetter": "A", "value": "Rent, March", "valueType": "string"}));
    assert_eq!((cells[4]["value"].clone(), cells[4]["valueType"].clone()), (json!(1200.5), json!("number")));
    assert_eq!((cells[5]["value"].clone(), cells[5]["valueType"].clone()), (json!(true), json!("boolean")));
    assert_eq!(cells[6]["value"], "Said \"hi\"");
    assert_eq!(cells.len(), 8, "a blank cell is not listed");
    assert_eq!(call(&SKILL, "readCell", &[target.clone(), json!("a2")], &mut site).unwrap(), json!("Rent, March"));
    assert_eq!(call(&SKILL, "readCell", &[target, json!("B3")], &mut site).unwrap(), json!(""));
}

#[test]
fn every_sheet_is_read_and_one_the_account_cannot_open_says_to_try_another() {
    let mut site = FakeSite::new()
        .get(&format!("https://docs.google.com/spreadsheets/d/{ID}/htmlview"), 200, &view())
        .get(&format!("https://docs.google.com/spreadsheets/d/{ID}/export?format=csv&gid=0"), 200, "a,b\n")
        .get(&format!("https://docs.google.com/spreadsheets/d/{ID}/export?format=csv&gid=987654"), 200, "c\n");
    let all = call(&SKILL, "readAllSheets", &[json!(ID)], &mut site).unwrap();
    assert_eq!(all.as_array().unwrap().iter().map(|sheet| sheet["name"].clone()).collect::<Vec<_>>(), [json!("Summary"), json!("Q1 & Q2")]);
    let mut site = FakeSite::new().get("https://docs.google.com/spreadsheets/", 403, "denied");
    assert!(call(&SKILL, "getSpreadsheetInfo", &[json!(ID)], &mut site).unwrap_err().contains("another uid"));
}

#[test]
fn csv_and_a1_are_read_as_sheets_write_them() {
    assert_eq!(csv("a,\"b\nc\",d\n\ne"), vec![vec!["a".to_string(), "b\nc".into(), "d".into()], vec!["".to_string()], vec!["e".to_string()]]);
    assert_eq!((letters(0), letters(25), letters(26), letters(701), letters(702)), ("A".into(), "Z".into(), "AA".into(), "ZZ".into(), "AAA".into()));
    assert_eq!((a1("A1").unwrap(), a1("$C$10").unwrap(), a1("aa2").unwrap()), ((0, 0), (9, 2), (1, 26)));
    assert!(a1("10").is_err() && a1("B0").is_err());
}

/// With no Google login, Sheets' refusal is the person's sign-in to make, which the run asks for (`sign_in.rs`).
#[test]
fn a_refusal_with_no_google_login_asks_for_the_sign_in() {
    let mut site = FakeSite::new()
        .get("https://docs.google.com/spreadsheets/d/", 403, "")
        .on("POST", "https://accounts.google.com/ListAccounts", 200, "");
    let error = call(&SKILL, "getSpreadsheetInfo", &[json!(ID)], &mut site).unwrap_err();
    assert_eq!(crate::skillset::sign_in::heard(&error).map(|skill| skill.name), Some("google-sheets"), "{error}");
}

#[test]
fn table_changes_are_held_before_opening_an_editor_and_verified_against_an_export() {
    use crate::skillset::testing::call_with;
    let args = [json!("会社 & 資料"),json!([["企業","タグ"],["A, B","企業\nデータ"]]),json!(1)];
    let mut site = FakeSite::new();
    assert!(call_with(&SKILL,"create",&args,&mut site,false,false).1);
    assert!(call_with(&SKILL,"create",&args,&mut site,true,true).0.is_err());
    assert!(site.sent().is_empty() && site.pages_run().is_empty());
    let mut site = FakeSite::new().page("https://docs.google.com",|call| {
        assert!(call.path.starts_with("/spreadsheets/u/1/create?title="));
        if call.argument["create"] == true {
            return Ok(json!({"url":format!("https://docs.google.com/spreadsheets/d/{ID}/edit#gid=17")}));
        }
        assert_eq!(call.argument["rows"][1][1],"企業\nデータ");
        assert_eq!(call.argument["gid"],"17");
        Ok(json!({"sent":true}))
    }).with(|call| {
        assert!(call.url.contains("/u/1/d/") && call.url.contains("gid=17"));
        let text = if call.url.ends_with("=0") {""} else {"企業,タグ\r\n\"A, B\",\"企業\nデータ\""};
        Some(crate::repl::FetchReply{status:200,text:text.into(),cut:false})
    });
    let result = call(&SKILL,"create",&args,&mut site).unwrap();
    assert_eq!(result["verified"],true);
    assert_eq!(result["rows"],2);
    assert_eq!(site.pages_run().len(),2);
    assert_eq!(site.sent().len(),2);
}

#[test]
fn a_repeat_does_not_paste_twice_and_conflicts_are_held() {
    let mut site = FakeSite::new().get("https://docs.google.com/",200,",\n,old");
    let mut args = [json!(ID),json!("B2"),json!([["old"]])];
    assert_eq!(call(&SKILL,"writeRange",&args,&mut site).unwrap()["changed"],false);
    args[2] = json!([["new"]]);
    assert!(call(&SKILL,"writeRange",&args,&mut site).unwrap_err().contains("B2"));
    args[2] = json!([["  =1+2"]]);
    assert!(call(&SKILL,"writeRange",&args,&mut site).is_err());
    assert_eq!(site.sent().iter().filter(|call|call.url.contains("export")).count(),2);
    assert!(site.pages_run().is_empty());
}

#[test]
fn malformed_selectors_do_not_default_to_the_first_account_or_sheet() {
    for destination in [
        json!(format!("https://example.org/spreadsheets/d/{ID}/edit")),
        json!(format!("https://docs.google.com/spreadsheets/u/bad/d/{ID}/edit")),
        json!(format!("https://docs.google.com/spreadsheets/d/{ID}/edit#gid=oops")),
        json!({"spreadsheetId":ID,"uid":-1}),
        json!({"spreadsheetId":ID,"gid":"bad"}),
    ] {
        let mut site=FakeSite::new();
        assert!(call(&SKILL,"writeRange",&[destination,json!("A1"),json!([["value"]])],&mut site).is_err());
        assert!(site.pages_run().is_empty() && site.sent().is_empty());
    }
}

/// The plain view as Sheets gave it on 2026-12-28, with nothing of a sheet but its name, and a sheet's own page with its table.
const NOW: &str = r#"<html><head><title>Trips - Google Sheets</title></head><script>function init() {var items = [];items.push({name: "Costs", pageUrl: "https:\/\/docs.google.com\/x?headers\x3dtrue&gid=0", gid: "0",initialSheet: ("0" == gid)});items.push({name: "Q1 \x26 \x22Q2\x22 \u00e9t\u00e9", pageUrl: "https:\/\/docs.google.com\/x?gid=77", gid: "77",initialSheet: ("77" == gid)});}</script></html>"#;

fn page_of(gid: &str, rows: usize) -> String {
    format!("<table><th id=\"{gid}C0\">A</th><th id=\"{gid}C1\">B</th>{}</table>", (0..rows).map(|row| format!("<th id=\"{gid}R{row}\">")).collect::<String>())
}

/// A spreadsheet of two sheets, whose values are kept as CSV and change as the editor pastes.
fn trips(values: [&str; 2]) -> (FakeSite, std::sync::Arc<std::sync::Mutex<[String; 2]>>) {
    let kept = std::sync::Arc::new(std::sync::Mutex::new(values.map(str::to_string)));
    let (read, pasted) = (kept.clone(), kept.clone());
    let base = format!("https://docs.google.com/spreadsheets/d/{ID}/");
    let site = FakeSite::new()
        .get(&format!("{base}htmlview/sheet?headers=true&gid=0"), 200, &page_of("0", 3))
        .get(&format!("{base}htmlview/sheet?headers=true&gid=77"), 429, "")
        .get(&format!("{base}htmlview"), 200, NOW)
        .with(move |call| {
            let gid = crate::skillset::text::query_value(&call.url, "gid")?;
            Some(crate::repl::FetchReply { status: 200, text: read.lock().unwrap()[usize::from(gid == "77")].clone(), cut: false })
        })
        .page("https://docs.google.com", move |call| {
            let at = usize::from(call.argument["gid"] == "77");
            let (row, col) = a1(call.argument["first"].as_str().unwrap()).unwrap();
            let mut kept = pasted.lock().unwrap();
            let mut table = csv(&kept[at]);
            for (r, line) in call.argument["rows"].as_array().unwrap().iter().enumerate() {
                for (c, cell) in line.as_array().unwrap().iter().enumerate() {
                    let (r, c) = (row + r, col + c);
                    table.resize(table.len().max(r + 1), Vec::new());
                    let width = table[r].len().max(c + 1);
                    table[r].resize(width, String::new());
                    // Text as it stands, and a plain amount in the column's format.
                    let cell = cell.as_str().unwrap();
                    table[r][c] = cell.strip_prefix('\'').map_or_else(|| cell.parse::<f64>().map_or_else(|_| cell.to_string(), |n| format!("${n:.2}")), str::to_string);
                }
            }
            kept[at] = table.iter().map(|line| line.join(",")).collect::<Vec<_>>().join("\n");
            Ok(json!({"sent": true}))
        });
    (site, kept)
}

#[test]
fn the_sheets_of_todays_plain_view_have_their_names_and_the_sizes_of_their_own_pages() {
    let (mut site, _) = trips(["Day,Cost\n", ""]);
    let info = call(&SKILL, "getSpreadsheetInfo", &[json!(ID)], &mut site).unwrap();
    assert_eq!(info, json!({"docTitle": "Trips", "sheets": [
        {"name": "Costs", "gid": "0", "gridId": "0", "size": {"rows": 3, "cols": 2}},
        {"name": "Q1 & \"Q2\" été", "gid": "77", "gridId": "77", "size": null},
    ]}));
}

#[test]
fn a_sheet_is_read_and_written_by_its_name() {
    let (mut site, kept) = trips(["Day,Cost\n", "Zip,Phone\n"]);
    let sheet = call(&SKILL, "readSheet", &[json!(ID), json!("q1 & \"q2\" été")], &mut site).unwrap();
    assert_eq!((sheet["gid"].as_str(), sheet["cells"][0]["value"].as_str()), (Some("77"), Some("Zip")));
    assert_eq!(call(&SKILL, "readCell", &[json!({"spreadsheetId": ID}), json!("Costs!B1")], &mut site).unwrap(), json!("Cost"));
    let error = call(&SKILL, "readSheet", &[json!(ID), json!("Bills")], &mut site).unwrap_err();
    assert!(error.contains("Its sheets are: \"Costs\""), "{error}");
    let written = call(&SKILL, "writeRange", &[json!(ID), json!("'Q1 & \"Q2\" été'!A2:B2"), json!([["02139", "+1 312 555 0100"]])], &mut site).unwrap();
    assert!(written["verified"] == true && written["url"].as_str().unwrap().contains("#gid=77&range=A2") && written.get("shownAs").is_none(), "{written}");
    assert_eq!(kept.lock().unwrap()[1], "Zip,Phone\n02139,+1 312 555 0100");
}

#[test]
fn rows_are_added_under_the_last_one_by_the_headers_and_not_a_second_time() {
    let (mut site, kept) = trips([",Day,What,Cost\n,2026-12-27,Tea,$3.00\n,,,\n", ""]);
    let row = json!([{"day": "2026-12-28", "Cost": 4.5}]);
    let added = call(&SKILL, "append", &[json!(ID), row.clone(), json!({"sheet": "Costs"})], &mut site).unwrap();
    assert_eq!((added["from"].as_str(), added["changed"].as_bool(), added["shownAs"].clone()), (Some("B3"), Some(true), json!({"D3": "$4.50"})));
    assert!(kept.lock().unwrap()[0].contains(",2026-12-28,,$4.50"));
    let again = call(&SKILL, "append", &[json!(ID), row.clone()], &mut site).unwrap();
    assert!(again["changed"] == false && again["note"].as_str().unwrap().contains("again: true"), "{again}");
    assert_eq!(call(&SKILL, "append", &[json!(ID), row, json!({"again": true})], &mut site).unwrap()["from"], "B4");
    let error = call(&SKILL, "append", &[json!(ID), json!({"Price": 1})], &mut site).unwrap_err();
    assert!(error.contains("no column \"Price\"") && error.contains("\"Day\", \"What\", \"Cost\""), "{error}");
    // One row alone, into a sheet that holds nothing.
    assert_eq!(call(&SKILL, "append", &[json!(ID), json!(["a", "b"]), json!({"sheet": 77})], &mut site).unwrap()["from"], "A1");
    for wrong in [json!([]), json!("a"), json!([["a"], "b"])] {
        assert!(call(&SKILL, "append", &[json!(ID), wrong], &mut site).unwrap_err().contains("googleSheets.append("));
    }
}

/// The editor of a spreadsheet, which keeps the names of its sheets: `(name, gid)`.
fn tabs(names: &std::sync::Arc<std::sync::Mutex<Vec<(String, String)>>>, answers: bool) -> FakeSite {
    let (shown, changed) = (names.clone(), names.clone());
    FakeSite::new()
        .with(move |_| {
            let items: String = shown.lock().unwrap().iter().map(|(name, gid)| format!("items.push({{name: \"{name}\", pageUrl: \"x\", gid: \"{gid}\"}});")).collect();
            Some(crate::repl::FetchReply { status: 200, text: items, cut: false })
        })
        .page("https://docs.google.com", move |call| {
            assert!(call.path.ends_with(&format!("/d/{ID}/edit")));
            let mut names = changed.lock().unwrap();
            let name = call.argument["name"].as_str().unwrap().to_string();
            if call.argument["add"] == true {
                let gid = (8 + names.len()).to_string();
                names.push((name, gid));
            } else {
                let at = names.iter().position(|(was, gid)| *was == call.argument["was"].as_str().unwrap() && *gid == call.argument["gid"].as_str().unwrap()).unwrap();
                names[at].0 = name;
            }
            if answers { Ok(json!({"kept": true})) } else { Err("Chromium did not answer the page request.".into()) }
        })
}

#[test]
fn a_sheet_is_added_once_and_renamed_and_the_plain_view_is_the_proof() {
    use crate::skillset::testing::call_with;
    let names = std::sync::Arc::new(std::sync::Mutex::new(vec![("Costs".to_string(), "0".to_string())]));
    let url = json!(format!("https://docs.google.com/spreadsheets/u/1/d/{ID}/edit#gid=0"));
    let mut site = tabs(&names, true);
    assert!(call_with(&SKILL, "addSheet", &[url.clone(), json!("Trips")], &mut site, false, false).1);
    let added = call(&SKILL, "addSheet", &[url.clone(), json!(" Trips ")], &mut site).unwrap();
    assert_eq!((added["changed"].as_bool(), added["sheet"].clone(), added["sheets"].clone()), (Some(true), json!({"name": "Trips", "gid": "9"}), json!(["Costs", "Trips"])));
    assert_eq!(added["url"], format!("https://docs.google.com/spreadsheets/u/1/d/{ID}/edit#gid=9"));
    assert_eq!(call(&SKILL, "addSheet", &[url.clone(), json!("trips")], &mut site).unwrap()["changed"], false);
    let renamed = call(&SKILL, "renameSheet", &[url.clone(), json!("Trips"), json!("Travel")], &mut site).unwrap();
    assert_eq!((renamed["was"].as_str(), renamed["sheet"]["name"].as_str()), (Some("Trips"), Some("Travel")));
    assert_eq!(call(&SKILL, "renameSheet", &[url.clone(), json!("Bills")], &mut site).unwrap()["sheet"]["gid"], "0", "the address names the sheet");
    assert!(call(&SKILL, "renameSheet", &[url.clone(), json!("Travel"), json!("bills")], &mut site).unwrap_err().contains("called"));
    assert!(call(&SKILL, "renameSheet", &[json!(ID), json!("Travel")], &mut site).unwrap_err().contains("which sheet"));
    assert!(call(&SKILL, "addSheet", &[url.clone(), json!("")], &mut site).unwrap_err().contains("addSheet(url"));
    assert_eq!(site.pages_run().len(), 3, "nothing else reached the editor");
    // An answer that was lost: the plain view says that it was done.
    assert_eq!(call(&SKILL, "addSheet", &[url, json!("Lost")], &mut tabs(&names, false)).unwrap()["verified"], true);
}

/// Google refuses for some seconds what it was asked for too often: a read waits, and goes on.
#[test]
fn a_read_that_google_puts_off_is_asked_for_again() {
    let asked = std::sync::Arc::new(std::sync::Mutex::new(0));
    let count = asked.clone();
    let mut site = FakeSite::new().with(move |_| {
        let mut count = count.lock().unwrap();
        *count += 1;
        Some(crate::repl::FetchReply { status: if *count < 3 { 429 } else { 200 }, text: if *count < 3 { "<!DOCTYPE html>".into() } else { "a,b\n".into() }, cut: false })
    });
    let url = json!(format!("https://docs.google.com/spreadsheets/d/{ID}/edit#gid=0"));
    assert_eq!(call(&SKILL, "readCell", &[url.clone(), json!("B1")], &mut site).unwrap(), json!("b"));
    assert_eq!(*asked.lock().unwrap(), 3);
    let error = call(&SKILL, "readCell", &[url, json!("B1")], &mut FakeSite::new().get("https://docs.google.com/", 429, "")).unwrap_err();
    assert!(error.contains("too often") && error.contains("wait some seconds"), "{error}");
}
