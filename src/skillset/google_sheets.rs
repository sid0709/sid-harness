//! google-sheets (`googleSheets`): a Google Sheet read with the person's own login and no tab: the names and ids of its sheets
//! from Sheets' own plain view of it (`htmlview`), and a sheet's values, as the sheet shows them, from Sheets' export of it as
//! CSV, for the account the address names (`/u/N/`). Writes use a background editor and are checked against a fresh export; so are
//! the sheets it adds and names (`google_sheets/tabs.rs`). A sheet is named by its id or its name wherever a call takes one.

mod append;
mod cells;
mod read;
mod tabs;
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
    changes: Some("make spreadsheets, write into their cells, and add and name their sheets"),
    functions: &[
        Function { name: "create", run: write::create },
        Function { name: "writeRange", run: write::write_range },
        Function { name: "append", run: append::append },
        Function { name: "addSheet", run: tabs::add },
        Function { name: "renameSheet", run: tabs::rename },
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
/// Sheets' plain page of one sheet, its id behind it.
const PLAIN: &str = "htmlview/sheet?headers=true&gid=";

fn sheet_of(target: Option<&Value>) -> Result<(Doc, Option<String>), String> {
    let doc = doc_of(target, KIND)?;
    let gid = match target {
        Some(Value::String(url)) => query_value(url, "gid"),
        Some(Value::Object(fields)) => fields.get("gid").and_then(|gid| gid.as_str().map(str::to_string).or_else(|| gid.as_u64().map(|n| n.to_string()))),
        _ => None,
    };
    Ok((doc, gid.filter(|gid| gid.chars().all(|c| c.is_ascii_digit()))))
}

/// The sheet a script names beside the spreadsheet: its id or its name, as text or as a number, or `{sheet}` or `{gid}`.
fn sheet_named(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(name) => Some(name.trim().to_string()).filter(|name| !name.is_empty()),
        Value::Number(gid) => gid.as_u64().map(|gid| gid.to_string()),
        Value::Object(fields) => sheet_named(fields.get("sheet").or_else(|| fields.get("sheetName"))),
        _ => None,
    }
}

/// The id of the sheet a call is about: the one it names, looked up among the spreadsheet's when that is a name, else the address's,
/// else the first there is.
fn gid_of(ctx: &mut Ctx<'_>, doc: &Doc, named: Option<String>, from_url: Option<String>) -> Result<String, String> {
    match named {
        Some(named) => Ok(info(ctx, doc)?.sheet(&named)?.gid.clone()),
        None => match from_url {
            Some(gid) => Ok(gid),
            None => Ok(info(ctx, doc)?.sheets.first().map_or_else(|| "0".to_string(), |sheet| sheet.gid.clone())),
        },
    }
}

fn account(doc: &Doc) -> String {
    doc.uid.map_or_else(|| "the default account".to_string(), |uid| format!("uid {uid}"))
}

/// The waits before a page is asked for again, in milliseconds, while Google says that it was asked too often: it gives a person's
/// documents only so many times in a few seconds (HTTP 429, 2026-12-28).
const PATIENCE: [u64; 2] = [2500, 6000];
const TOO_MANY: u16 = 429;

/// A page of Sheets' own for the spreadsheet, refused in words the run can act on.
fn fetch(ctx: &mut Ctx<'_>, doc: &Doc, rest: &str) -> Result<String, String> {
    let mut reply = ctx.get(&address(KIND, doc, rest))?;
    for wait in PATIENCE {
        if reply.status != TOO_MANY {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(if cfg!(test) { 0 } else { wait }));
        reply = ctx.get(&address(KIND, doc, rest))?;
    }
    if reply.status == TOO_MANY {
        return Err(format!("Google Sheets was asked too often in a short time (HTTP {TOO_MANY}), and gives this spreadsheet to nobody for the moment: wait some seconds, and then ask once"));
    }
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

/// `googleSheets.getSpreadsheetInfo(url)`: `{docTitle, sheets: [{name, gid, gridId, size: {rows, cols}}]}`, the size being that of
/// what a sheet holds.
fn get_info(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let (doc, _) = sheet_of(args.first())?;
    let mut info = info(ctx, &doc)?;
    let unknown: Vec<usize> = (0..info.sheets.len()).filter(|at| info.sheets[*at].size.is_none()).take(MAX_SHEETS).collect();
    let pages: Vec<String> = unknown.iter().map(|at| address(KIND, &doc, &format!("{PLAIN}{}", info.sheets[*at].gid))).collect();
    // The names are what is asked for most; a size that does not come is left out, and one of a page cut short would be too small.
    for (at, page) in unknown.into_iter().zip(ctx.get_all(&pages).unwrap_or_default()) {
        if let Ok(page) = page && page.ok() && !page.cut {
            info.sheets[at].size = read::size(&page.text, &info.sheets[at].gid);
        }
    }
    Ok(info.json())
}

/// `googleSheets.readSheet(url, sheet?)`: the cells of a sheet (the one `sheet` or the address names, else the first) that hold
/// something, each with its A1 address and its value as the sheet shows it.
fn read_sheet(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let (doc, from_url) = sheet_of(args.first())?;
    let listed = info(ctx, &doc)?;
    let found = match sheet_named(args.get(1)).or_else(|| args.first().filter(|target| target.is_object()).and_then(|target| sheet_named(Some(target)))) {
        Some(named) => Some(listed.sheet(&named)?),
        None => from_url.as_ref().map_or_else(|| listed.sheets.first(), |gid| listed.sheets.iter().find(|sheet| sheet.gid == *gid)),
    };
    let (gid, name) = found.map_or_else(|| (from_url.unwrap_or_else(|| "0".into()), String::new()), |sheet| (sheet.gid.clone(), sheet.name.clone()));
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

/// `googleSheets.readCell(url, "B3")`, or `"Costs!B3"`: the cell's value as the sheet shows it; empty for a blank cell.
fn read_cell(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let (doc, from_url) = sheet_of(args.first())?;
    let (named, cell) = read::split(text_arg(args.get(1), "the cell (A1)")?);
    let (row, col) = read::a1(cell)?;
    let gid = gid_of(ctx, &doc, named, from_url)?;
    let rows = read::csv(&fetch(ctx, &doc, &format!("export?format=csv&gid={gid}"))?);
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
        for key in ["frameWaitMs","worldMs","contextRestarts","frameProbes","frames","firstFrameMs","maxFrameGapMs","width","height","refusals","takenMs"] {
            if let Some(n)=stats[key].as_u64() { event[key]=json!(n); }
        }
        if let Some(target @ ("iframe"|"grid"|"none"))=stats["target"].as_str(){event["target"]=json!(target);}
        if let Some(reason @ ("signed_out"|"origin"|"created"|"id_mismatch"|"document_missing"|
            "gid_mismatch"|"loading"|"name_box_missing"|"selection_mismatch"|"editor_missing"|
            "selection_changed"|"dispatched"|"dispatch_error"|"refused"))=stats["reason"].as_str(){
            event["reason"]=json!(reason);
        }
    } else if let Err(error)=response {
        event["failure"]=json!(crate::conduct::diagnostics::reason(error));
    }
    ctx.diagnostic(event);
}
