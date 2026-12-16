//! The native provider is available only after explicit grant. Match Google's
//! browser account index before submitting any content to a connected account.
use super::*;
use crate::browse::{SheetRequest as Request, SkillRequest};

fn send(ctx: &mut Ctx<'_>, phase: &str, request: Request) -> Result<Value, String> {
    let started = Instant::now();
    ctx.diagnostic(json!({"phase":"sheets.api.start","operation":phase}));
    let answer = ctx.native(SkillRequest::Sheets(request));
    ctx.diagnostic(json!({"phase":phase,"elapsedMs":started.elapsed().as_millis(),
        "ok":answer.is_ok(),"failure":answer.as_ref().err().map(|e|crate::conduct::diagnostics::reason(e))}));
    answer
}

pub(super) fn account(ctx: &mut Ctx<'_>, uid: u64) -> Option<String> {
    let available = send(ctx, "sheets.api.available", Request::Available).unwrap_or_default();
    let email = if available == true {
        super::super::super::google_accounts::list(ctx, &[])
            .ok()
            .and_then(|accounts| accounts.get(usize::try_from(uid).ok()?).cloned())
            .filter(|account| account["needsSignIn"] != true)
            .and_then(|account| account["email"].as_str().map(str::to_owned))
    } else {
        None
    };
    let email = email.filter(|mail| {
        send(ctx, "sheets.api.match", Request::Linked { email: mail.clone() }).ok() == Some(Value::Bool(true))
    });
    ctx.diagnostic(json!({"phase":"sheets.route","connected":available==true,
        "matchedBrowserAccount":email.is_some()}));
    email
}

fn filter(table: &Table, gid: &str) -> Result<Value, String> {
    let sheet = gid.parse::<i32>().map_err(|_| "Invalid sheet id.")?;
    Ok(
        json!({"gridRange":{"sheetId":sheet,"startRowIndex":table.row,"startColumnIndex":table.col,
        "endRowIndex":table.row+table.rows.len(),"endColumnIndex":table.col+table.rows[0].len()}}),
    )
}

type Comparison = (Option<String>, Option<String>);
fn read(ctx: &mut Ctx<'_>, email: &str, doc: &Doc, gid: &str, table: &Table) -> Result<Comparison, String> {
    let body = json!({"dataFilters":[filter(table,gid)?],"majorDimension":"ROWS","valueRenderOption":"FORMULA"});
    let response = send(
        ctx,
        "sheets.api.read",
        Request::Read {
            email: email.into(),
            id: doc.id.clone(),
            body,
        },
    )?;
    let range = &response["valueRanges"][0]["valueRange"];
    if !range.is_object() || !range["range"].is_string() {
        return Err("The API did not confirm the requested range.".into());
    }
    let mut rows = Vec::new();
    if let Some(values) = range.get("values") {
        for row in values.as_array().ok_or("Invalid API rows.")? {
            let mut cells = Vec::new();
            for cell in row.as_array().ok_or("Invalid API cells.")? {
                cells.push(match cell {
                    Value::String(s) => s.clone(),
                    Value::Bool(b) => b.to_string().to_uppercase(),
                    Value::Number(n) => n.to_string(),
                    _ => return Err("Unexpected Sheets value.".into()),
                });
            }
            rows.push(cells);
        }
    }
    let comparison = table.compare_at(&rows, 0, 0);
    ctx.diagnostic(json!({"phase":"sheets.api.compare","firstMismatch":comparison.0,"firstConflict":comparison.1}));
    Ok(comparison)
}

fn answer(url: &str, table: &Table, changed: bool) -> Value {
    json!({"verified":true,"url":url,"rows":table.rows.len(),"columns":table.rows[0].len(),
        "changed":changed,"method":"api"})
}

fn verify(ctx: &mut Ctx<'_>, email: &str, doc: &Doc, gid: &str, table: &Table, url: &str) -> Result<Value, String> {
    let mut why = String::new();
    for attempt in 0..3 {
        if attempt > 0 {
            thread::sleep(Duration::from_millis(200 * attempt));
        }
        match read(ctx, email, doc, gid, table) {
            Ok((None, _)) => return Ok(answer(url, table, true)),
            Ok((Some(cell), _)) => why = format!("value differs at {cell}"),
            Err(error) => why = error,
        }
    }
    Err(format!(
        "{url} save unverified ({why}). Read this file before retrying. Do not create a second file."
    ))
}

pub(super) fn create(ctx: &mut Ctx<'_>, email: String, uid: u64, title: &str, table: &Table) -> Result<Value, String> {
    let rows: Vec<_> = table
        .rows
        .iter()
        .map(|row| {
            json!({"values":row.iter().map(|s|
        json!({"userEnteredValue":{"stringValue":s}})).collect::<Vec<_>>()})
        })
        .collect();
    let body = json!({"properties":{"title":title},"sheets":[{"properties":{"sheetId":0,
        "gridProperties":{"rowCount":table.rows.len().max(1000),"columnCount":table.rows[0].len().max(26)}},
        "data":[{"rowData":rows}]}]});
    let response = send(
        ctx,
        "sheets.api.create",
        Request::Create {
            email: email.clone(),
            body,
        },
    )
    .map_err(|e| format!("{e} Check recent files before creating another spreadsheet."))?;
    let id = response["spreadsheetId"]
        .as_str()
        .filter(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c)))
        .ok_or("Creation uncertain. Check recent files before creating another spreadsheet.")?;
    let doc = Doc {
        id: id.into(),
        uid: Some(uid),
    };
    let url = format!("{}#gid=0&range=A1", address(KIND, &doc, "edit"));
    verify(ctx, &email, &doc, "0", table, &url)
}

pub(super) fn update(
    ctx: &mut Ctx<'_>,
    email: String,
    doc: &Doc,
    gid: &str,
    table: &Table,
    overwrite: bool,
) -> Result<Option<Value>, String> {
    let url = format!("{}#gid={gid}&range={}", address(KIND, doc, "edit"), table.cell(0, 0));
    match read(ctx, &email, doc, gid, table) {
        // No change has been sent. A file outside drive.file can still be edited by the browser.
        Err(e) if e.contains("HTTP 403") || e.contains("HTTP 404") => return Ok(None),
        Err(e) => return Err(e),
        Ok((None, _)) => return Ok(Some(answer(&url, table, false))),
        Ok((_, Some(cell))) if !overwrite => return Err(format!("{url} already has a different value at {cell}.")),
        _ => {}
    }
    let body = json!({"valueInputOption":"RAW","data":[{"dataFilter":filter(table,gid)?,
        "majorDimension":"ROWS","values":table.rows}]});
    // A transport error may have occurred after the write. Recover by reading, never by reposting.
    let sent = send(
        ctx,
        "sheets.api.update",
        Request::Update {
            email: email.clone(),
            id: doc.id.clone(),
            body,
        },
    );
    verify(ctx, &email, doc, gid, table, &url)
        .map(Some)
        .map_err(|why| match sent {
            Err(error) => format!("{error} {why}"),
            Ok(_) => why,
        })
}
