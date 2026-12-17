//! google-sheets (`googleSheets`): a Google Sheet read with the person's own login and no tab: the names and ids of its sheets
//! from Sheets' own plain view of it (`htmlview`), and a sheet's values, as the sheet shows them, from Sheets' export of it as
//! CSV, for the account the address names (`/u/N/`). Writes use a background editor and are checked against a fresh export.

mod read;
mod write;

use serde_json::{Value, json};

use super::google_docs::{Doc, address, doc_of, refused};
use super::text::{query_value, text_arg};
use super::{App, Category, Ctx, Function, Group, SiteSkill};

pub(super) static SKILL: SiteSkill = SiteSkill {
    name: "google-sheets",
    global: "googleSheets",
    sites: &["https://docs.google.com", "https://accounts.google.com"],
    pages: &["docs.google.com/spreadsheets"],
    sign_in: "https://accounts.google.com/ServiceLogin?service=wise",
    changes: Some("create spreadsheets and write cell values"),
    functions: &[
        Function { name: "create", run: write::create },
        Function { name: "writeRange", run: write::write_range },
        Function { name: "parseUrl", run: parse_url },
        Function { name: "getSpreadsheetInfo", run: get_info },
        Function { name: "readSheet", run: read_sheet },
        Function { name: "readAllSheets", run: read_all },
        Function { name: "readCell", run: read_cell },
        Function { name: "editUrl", run: edit_url },
    ],
    prelude: include_str!("google_sheets/stage.js"),
    app: Some(App {
        title: "Google Sheets",
        summary: "Read, make and fill in spreadsheets.",
        group: Group::Google,
        category: Category::Google,
        icon: "https://docs.google.com/spreadsheets/",
        signed_in: super::google_accounts::COOKIES,
        account: Some(&super::google_accounts::ACCOUNT),
    }),
};

const KIND: &str = "spreadsheets";
/// The most sheets read at once.
const MAX_SHEETS: usize = 40;

fn sheet_of(target: Option<&Value>) -> Result<(Doc, Option<String>), String> {
    let doc = doc_of(target, KIND)?;
    let gid = match target {
        Some(Value::String(url)) => query_value(url, "gid"),
        Some(Value::Object(fields)) => fields.get("gid").and_then(|gid| gid.as_str().map(str::to_string).or_else(|| gid.as_u64().map(|n| n.to_string()))),
        _ => None,
    };
    Ok((doc, gid.filter(|gid| gid.chars().all(|c| c.is_ascii_digit()))))
}

fn account(doc: &Doc) -> String {
    doc.uid.map_or_else(|| "the default account".to_string(), |uid| format!("uid {uid}"))
}

/// A page of Sheets' own for the spreadsheet, refused in words the run can act on.
fn fetch(ctx: &mut Ctx<'_>, doc: &Doc, rest: &str) -> Result<String, String> {
    let reply = ctx.get(&address(KIND, doc, rest))?;
    if matches!(reply.status, 401 | 403 | 404) || (reply.ok() && refused(&reply.text)) {
        if let Some(signed_out) = super::google_accounts::signed_out(ctx, doc.uid) {
            return Err(ctx.signed_out(&format!("Google Sheets did not give spreadsheet {}: {signed_out}", doc.id)));
        }
        return Err(format!(
            "Google Sheets did not give spreadsheet {} to {} (HTTP {}): it may be another account's (pass {{spreadsheetId, uid}} with another uid from googleAccounts.list), or not shared with them.",
            doc.id,
            account(doc),
            reply.status
        ));
    }
    if reply.cut { return Err("The spreadsheet export was incomplete. Read a smaller range.".into()); }
    Ok(reply.expect_ok("Google Sheets")?.text)
}

fn info(ctx: &mut Ctx<'_>, doc: &Doc) -> Result<read::Info, String> {
    Ok(read::info(&fetch(ctx, doc, "htmlview")?))
}

/// One sheet's cells, from its CSV export.
fn sheet(ctx: &mut Ctx<'_>, doc: &Doc, gid: &str, name: &str) -> Result<Value, String> {
    let csv = fetch(ctx, doc, &format!("export?format=csv&gid={gid}"))?;
    if csv.trim_start().starts_with("<!DOCTYPE") || csv.trim_start().starts_with("<html") {
        return Err(format!("Google Sheets gave a page, not sheet {gid}'s values: the sheet may be gone; list them with getSpreadsheetInfo."));
    }
    let rows = read::csv(&csv);
    Ok(read::sheet_data(name, gid, &rows))
}

/// `googleSheets.parseUrl(url)`: `{spreadsheetId, uid, gid}`.
fn parse_url(_ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let (doc, gid) = sheet_of(args.first())?;
    Ok(json!({"spreadsheetId": doc.id, "uid": doc.uid, "gid": gid}))
}

/// `googleSheets.getSpreadsheetInfo(url)`: `{docTitle, sheets: [{name, gid, gridId, size: {rows, cols}}]}`.
fn get_info(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let (doc, _) = sheet_of(args.first())?;
    Ok(info(ctx, &doc)?.json())
}

/// `googleSheets.readSheet(url, gid?)`: the cells of a sheet (the one the address or `gid` names, else the first) that hold
/// something, each with its A1 address and its value as the sheet shows it.
fn read_sheet(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let (doc, from_url) = sheet_of(args.first())?;
    let given = args.get(1).and_then(|gid| gid.as_str().map(str::to_string).or_else(|| gid.as_u64().map(|n| n.to_string())));
    let listed = info(ctx, &doc)?;
    let gid = given.or(from_url).or_else(|| listed.sheets.first().map(|sheet| sheet.gid.clone())).unwrap_or_else(|| "0".to_string());
    let name = listed.sheets.iter().find(|sheet| sheet.gid == gid).map(|sheet| sheet.name.clone()).unwrap_or_default();
    let mut data = sheet(ctx, &doc, &gid, &name)?;
    data["docTitle"] = json!(listed.title);
    Ok(data)
}

/// `googleSheets.readAllSheets(url)`: every sheet's cells, as `readSheet` gives them.
fn read_all(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let (doc, _) = sheet_of(args.first())?;
    let listed = info(ctx, &doc)?;
    let mut all = Vec::new();
    for listed_sheet in listed.sheets.iter().take(MAX_SHEETS) {
        all.push(sheet(ctx, &doc, &listed_sheet.gid, &listed_sheet.name)?);
    }
    Ok(Value::Array(all))
}

/// `googleSheets.readCell(url, "B3")`: the cell's value as the sheet shows it; empty for a blank cell.
fn read_cell(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let (doc, gid) = sheet_of(args.first())?;
    let (row, col) = read::a1(text_arg(args.get(1), "the cell (A1)")?)?;
    let rows = read::csv(&fetch(ctx, &doc, &format!("export?format=csv&gid={}", gid.unwrap_or_else(|| "0".into())))?);
    Ok(json!(rows.get(row).and_then(|cells| cells.get(col)).cloned().unwrap_or_default()))
}

/// `googleSheets.editUrl(url)`: the address of the editor at the sheet, to open in a tab.
fn edit_url(_ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let (doc, gid) = sheet_of(args.first())?;
    let at = gid.map(|gid| format!("#gid={gid}")).unwrap_or_default();
    Ok(json!({"url": format!("{}{at}", address(KIND, &doc, "edit"))}))
}

#[cfg(test)]
mod tests;

/// The page is untrusted. Never copy its free text or objects to diagnostics.
pub(super) fn record_editor(ctx:&mut Ctx<'_>, response:&Result<Value,String>, ms:u128, create:bool) {
    let mut event = json!({"phase":"sheets.editor","create":create,"elapsedMs":ms,"transportOk":response.is_ok()});
    if let Ok(value)=response {
        let stats=&value["diagnostics"];
        for field in ["sent","cancelled","nameBox","cellPresent","selected","focused","interactive",
            "complete","hidden","hasId","gidMatch","activeTabKnown"] {
            if let Some(flag)=stats[field].as_bool(){event[field]=json!(flag);}
        }
        event["polls"]=json!(stats["polls"].as_u64());
        event["editorMs"]=json!(stats["elapsedMs"].as_u64());
        for key in ["frameWaitMs","worldMs","contextRestarts","frameProbes","frames","firstFrameMs","maxFrameGapMs","width","height"] {
            if let Some(n)=stats[key].as_u64() { event[key]=json!(n); }
        }
        if let Some(target @ ("iframe"|"grid"|"none"))=stats["target"].as_str(){event["target"]=json!(target);}
        if let Some(reason @ ("signed_out"|"origin"|"created"|"id_mismatch"|"document_missing"|
            "gid_mismatch"|"loading"|"name_box_missing"|"selection_mismatch"|"editor_missing"|
            "selection_changed"|"dispatched"|"dispatch_error"))=stats["reason"].as_str(){
            event["reason"]=json!(reason);
        }
    } else if let Err(error)=response {
        event["failure"]=json!(crate::conduct::diagnostics::reason(error));
    }
    ctx.diagnostic(event);
}
