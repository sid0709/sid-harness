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
        "<html><head><title>Budget &amp; Plan - Google Sheets</title></head><body><ul id=\"sheet-menu\"><li id=\"sheet-button-0\"><a href=\"#\">Summary</a></li><li id=\"sheet-button-987654\" class=\"\"><a href=\"#\">Q1 &amp; Q2</a></li></ul><div id=\"0\">{}</div><div id=\"987654\">{}</div></body></html>",
        headers("0", 3, 2),
        headers("987654", 2, 4)
    )
}

#[test]
fn a_sheet_is_named_by_its_address_with_its_account_and_its_gid() {
    let mut site = FakeSite::new();
    let parsed = call(&SKILL, "parseUrl", &[json!(format!("https://docs.google.com/spreadsheets/u/2/d/{ID}/edit#gid=987654"))], &mut site).unwrap();
    assert_eq!(parsed, json!({"spreadsheetId": ID, "uid": 2, "gid": "987654"}));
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
    let args = [json!("회사 & 자료"),json!([["기업","태그"],["A, B","기업\n데이터"]]),json!(1)];
    let mut site = FakeSite::new();
    assert!(call_with(&SKILL,"create",&args,&mut site,false,false).1);
    assert!(call_with(&SKILL,"create",&args,&mut site,true,true).0.is_err());
    assert!(site.sent().is_empty() && site.pages_run().is_empty());
    let mut site = FakeSite::new().page("https://docs.google.com",|call| {
        assert!(call.path.starts_with("/spreadsheets/u/1/create?title="));
        if call.argument["create"] == true {
            return Ok(json!({"url":format!("https://docs.google.com/spreadsheets/d/{ID}/edit#gid=17")}));
        }
        assert_eq!(call.argument["rows"][1][1],"기업\n데이터");
        assert_eq!(call.argument["gid"],"17");
        Ok(json!({"sent":true}))
    }).with(|call| {
        assert!(call.url.contains("/u/1/d/") && call.url.contains("gid=17"));
        let text = if call.url.ends_with("=0") {""} else {"기업,태그\r\n\"A, B\",\"기업\n데이터\""};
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
    assert_eq!(site.sent().len(),2);
    assert!(site.pages_run().is_empty());
}

#[test]
fn a_misordered_research_table_is_rejected_before_creating_a_file() {
    let headers=json!(["회사명","설립연도","창업자","제품 설명","공식 웹사이트","제품 카테고리"]);
    for row in [
        json!(["Co","2023","Person","https://example.org","Data tools","Tech"]),
        json!(["Co","W2023","Person","Data tools","https://example.org","Tech"]),
    ] {
        let mut site=FakeSite::new();
        let result=call(&SKILL,"create",&[json!("List"),json!([headers,row])],&mut site);
        assert!(result.is_err() && site.pages_run().is_empty() && site.sent().is_empty());
    }
}

#[test]
fn matching_account_creates_with_data_in_one_call_then_checks_the_server() {
    use crate::browse::{SheetRequest as S, SkillRequest};
    use crate::repl::{FetchCall,FetchReply,SessionPort};
    #[derive(Default)]
    struct Site {creates:usize,reads:usize,updates:usize,events:Vec<Value>,lost:bool}
    impl SessionPort for Site {
        fn site_page(&mut self,_:&crate::browse::SitePage)->Result<Value,String>{panic!("no editor")}
        fn fetch(&mut self, call:&FetchCall)->Result<FetchReply,String>{
            assert!(call.url.contains("ListAccounts"));
            Ok(FetchReply{status:200,text:json!([null,[[0,0,"Name","test@example.org","",0,0,0,0,1,"id"]]]).to_string(),cut:false})
        }
        fn native(&mut self, call:&SkillRequest)->Result<Value,String>{
            match call {
                SkillRequest::Research(_)=>Ok(Value::Null),
                SkillRequest::Diagnostic(event)=>{self.events.push(event.clone()); Ok(Value::Null)}
                SkillRequest::Sheets(S::Available)=>Ok(json!(true)),
                SkillRequest::Sheets(S::Linked{email})=>Ok(json!(email=="test@example.org")),
                SkillRequest::Sheets(S::Create{body,email})=>{
                    self.creates+=1;
                    assert_eq!(email,"test@example.org");
                    assert_eq!(body["sheets"][0]["data"][0]["rowData"][0]["values"][0]["userEnteredValue"]["stringValue"],"셀 내용");
                    if self.lost {return Err("timeout".into());}
                    Ok(json!({"spreadsheetId":ID}))
                }
                SkillRequest::Sheets(S::Update{body,..})=>{
                    self.updates+=1;
                    assert_eq!(body["valueInputOption"],"RAW");
                    assert_eq!(body["data"][0]["dataFilter"]["gridRange"]["startRowIndex"],1);
                    Err("lost acknowledgment".into())
                }
                SkillRequest::Sheets(S::Read{body,id,..})=>{
                    self.reads+=1;
                    assert_eq!(id,ID);
                    let start=&body["dataFilters"][0]["gridRange"]["startRowIndex"];
                    let data=if start==1 && self.updates==0 {json!([["old"]])} else {json!([["셀 내용"]])};
                    Ok(json!({"valueRanges":[{"valueRange":{"range":"Sheet1!A1","values":data}}]}))
                }
            }
        }
    }
    let mut site=Site::default();
    let args=[json!("title"),json!([["셀 내용"]])];
    for (allowed,read_only) in [(false,false),(true,true)] {
        assert!(write::create(&mut Ctx::new(&mut site,&SKILL,allowed,read_only),&args).is_err());
        assert_eq!(site.creates,0);
    }
    let output=write::create(&mut Ctx::new(&mut site,&SKILL,true,false),&args).unwrap();
    assert_eq!(output["verified"],true);
    assert_eq!((site.creates,site.reads),(1,1));
    let mut range=[json!(ID),json!("B2"),args[1].clone(),json!(false)];
    assert!(write::write_range(&mut Ctx::new(&mut site,&SKILL,true,false),&range).unwrap_err().contains("B2"));
    assert_eq!(site.updates,0);
    range[3]=json!(true);
    assert_eq!(write::write_range(&mut Ctx::new(&mut site,&SKILL,true,false),&range).unwrap()["verified"],true);
    assert_eq!(site.updates,1);
    site.lost=true;
    assert!(write::create(&mut Ctx::new(&mut site,&SKILL,true,false),&args).unwrap_err().contains("recent files"));
    assert_eq!(site.creates,2);
    let trace=json!(site.events).to_string();
    assert!(!trace.contains("test@example.org") && !trace.contains("셀 내용") && !trace.contains(ID));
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
