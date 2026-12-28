//! A spreadsheet's sheets added and named with no tab: done in Sheets' own editor on a page out of sight (`tabs.js`), as a person
//! does it, and said to be done once Sheets' plain view of the spreadsheet shows it.

use std::thread;
use std::time::Duration;

use serde_json::{Value, json};

use super::write::validate_target;
use super::{KIND, address, gid_of, info, read, sheet_named, sheet_of};
use crate::skillset::Ctx;
use crate::skillset::google_docs::Doc;
use crate::skillset::sign_in::heard;

const ORIGIN: &str = "https://docs.google.com";
const EDITOR: &str = include_str!("tabs.js");
/// The waits before the looks at what the change left, in milliseconds.
const LOOKS: [u64; 5] = [0, 400, 1000, 2000, 4000];
/// The longest name a sheet takes.
const NAME: usize = 100;

fn name_of(value: Option<&Value>, how: &str) -> Result<String, String> {
    let name = value.and_then(Value::as_str).map(str::trim).unwrap_or_default();
    if name.is_empty() || name.chars().count() > NAME || name.contains(['\n', '\t']) {
        return Err(format!("say the sheet's name, a text of 1 to {NAME} characters: {how}"));
    }
    Ok(name.to_string())
}

/// `googleSheets.addSheet(url, name)`: a new, empty sheet. One of that name that is there already is given instead, so that a call made
/// twice adds one.
pub(super) fn add(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    validate_target(args.first())?;
    let (doc, _) = sheet_of(args.first())?;
    let name = name_of(args.get(1), "googleSheets.addSheet(url, \"Costs\")")?;
    let before = info(ctx, &doc)?;
    if let Ok(there) = before.sheet(&name) {
        let gid = there.gid.clone();
        return Ok(told(&doc, &gid, &before, false));
    }
    ctx.change()?;
    let answer = in_editor(ctx, &doc, json!({"add": true, "name": name, "singleDispatch": true}));
    let known: Vec<String> = before.sheets.iter().map(|sheet| sheet.gid.clone()).collect();
    settled(ctx, &doc, answer, |now| now.sheets.iter().find(|sheet| sheet.name == name && !known.contains(&sheet.gid)).map(|sheet| sheet.gid.clone()))
}

/// `googleSheets.renameSheet(url, sheet, name)`, the sheet by its name or its id; the one the address names when only the new name is
/// given.
pub(super) fn rename(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let how = "googleSheets.renameSheet(url, \"Old name\", \"New name\")";
    validate_target(args.first())?;
    let (doc, from_url) = sheet_of(args.first())?;
    let (named, name) = match args.get(2) {
        Some(name) => (sheet_named(args.get(1)), name_of(Some(name), how)?),
        None => (None, name_of(args.get(1), how)?),
    };
    if named.is_none() && from_url.is_none() {
        return Err(format!("say which sheet: {how}"));
    }
    let gid = gid_of(ctx, &doc, named, from_url)?;
    let before = info(ctx, &doc)?;
    let was = before.sheet(&gid)?.name.clone();
    if was == name {
        return Ok(told(&doc, &gid, &before, false));
    }
    if before.sheets.iter().any(|sheet| sheet.gid != gid && sheet.name.to_lowercase() == name.to_lowercase()) {
        return Err(format!("another sheet of this spreadsheet is called {name:?} already"));
    }
    ctx.change()?;
    let answer = in_editor(ctx, &doc, json!({"gid": gid, "was": was, "name": name}));
    let mut answer = settled(ctx, &doc, answer, |now| now.sheets.iter().find(|sheet| sheet.gid == gid && sheet.name == name).map(|sheet| sheet.gid.clone()))?;
    answer["was"] = json!(was);
    Ok(answer)
}

fn in_editor(ctx: &mut Ctx<'_>, doc: &Doc, argument: Value) -> Result<Value, String> {
    let page = address(KIND, doc, "edit");
    ctx.in_page(ORIGIN, &page[ORIGIN.len()..], EDITOR, argument)
}

/// What the plain view shows in the end: the sheet that `found` finds in it. The editor's own word counts for nothing by itself, neither
/// that it was done nor that it was not.
fn settled(ctx: &mut Ctx<'_>, doc: &Doc, answer: Result<Value, String>, found: impl Fn(&read::Info) -> Option<String>) -> Result<Value, String> {
    if let Err(why) = &answer && (heard(why).is_some() || why.starts_with("Nothing was changed")) {
        return Err(why.clone());
    }
    let mut why = answer.as_ref().err().cloned();
    for wait in LOOKS {
        thread::sleep(Duration::from_millis(if cfg!(test) { 0 } else { wait }));
        match info(ctx, doc) {
            Ok(now) => {
                if let Some(gid) = found(&now) {
                    return Ok(told(doc, &gid, &now, true));
                }
            }
            Err(error) => why = Some(why.unwrap_or(error)),
        }
        // The editor said what went wrong: one look has shown that it is so.
        if answer.is_err() && wait > 0 {
            break;
        }
    }
    let url = address(KIND, doc, "edit");
    Err(format!("{} It is not sure what {url} holds now: look with googleSheets.getSpreadsheetInfo before you do it again.", why.unwrap_or_else(|| "Sheets took the change and does not show it.".into())))
}

fn told(doc: &Doc, gid: &str, now: &read::Info, changed: bool) -> Value {
    let name = now.sheets.iter().find(|sheet| sheet.gid == gid).map(|sheet| sheet.name.clone());
    json!({
        "verified": true,
        "changed": changed,
        "sheet": {"name": name, "gid": gid},
        "sheets": now.sheets.iter().map(|sheet| sheet.name.as_str()).collect::<Vec<_>>(),
        "url": format!("{}#gid={gid}", address(KIND, doc, "edit")),
    })
}
