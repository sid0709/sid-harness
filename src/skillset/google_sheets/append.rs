//! Rows added under the last row of a sheet that holds something, below the table's own columns.

use serde_json::{Map, Value, json};

use super::cells::same;
use super::write::{Table, Write, validate_target, write};
use super::{fetch, gid_of, read, sheet_named, sheet_of};
use crate::skillset::Ctx;

const HOW: &str = "googleSheets.append(url, [[\"2026-12-28\", \"Coffee\", 4.5]], {sheet: \"Costs\"}), or rows as objects by the headers: [{Day: \"2026-12-28\", Amount: 4.5}]";

/// `googleSheets.append(url, rows, {sheet, again})`: the rows, lists of values or objects by the headers of the table, under its last
/// one. Rows that stand there already as its last are not added a second time, for a call that is made twice, unless `again` is true.
pub(super) fn append(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    validate_target(args.first())?;
    let (doc, from_url) = sheet_of(args.first())?;
    let options = args.get(2);
    let named = sheet_named(options).or_else(|| args.first().filter(|target| target.is_object()).and_then(|target| sheet_named(Some(target))));
    let given = rows_of(args.get(1))?;
    let gid = gid_of(ctx, &doc, named, from_url)?;
    let there = read::csv(&fetch(ctx, &doc, &format!("export?format=csv&gid={gid}"))?);
    let filled: Vec<usize> = (0..there.len()).filter(|row| there[*row].iter().any(|cell| !cell.is_empty())).collect();
    let (first, end) = (filled.first().copied(), filled.last().map_or(0, |last| last + 1));
    let left = there.iter().filter_map(|row| row.iter().position(|cell| !cell.is_empty())).min().unwrap_or(0);
    let headers: Vec<String> = first.map(|row| there[row].iter().skip(left).cloned().collect()).unwrap_or_default();
    let rows = given.iter().map(|row| by_headers(row, &headers)).collect::<Result<Vec<_>, _>>()?;
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    let rows: Vec<Vec<Value>> = rows.into_iter().map(|mut row| {
        row.resize(width, Value::Null);
        row
    }).collect();
    let table = Table::new(&format!("{}{}", read::letters(left), end + 1), Some(&json!(rows)))?;
    let again = options.and_then(|options| options.get("again")) == Some(&json!(true));
    let from = table.cell(0, 0);
    if !again && end >= rows.len() && table.stands_at(&there, end - rows.len(), left, same) {
        return Ok(json!({"verified": true, "changed": false, "rows": rows.len(), "note": "The last rows of the sheet are these already, so nothing was added. To add them once more, give {again: true}."}));
    }
    ctx.change()?;
    let mut answer = write(ctx, doc, gid, table, Write { seen: Some(there), ..Write::default() })?;
    answer["from"] = json!(from);
    Ok(answer)
}

/// The rows of a call: a list of them, or a single one.
fn rows_of(value: Option<&Value>) -> Result<Vec<Value>, String> {
    let rows = match value {
        Some(row @ Value::Object(_)) => vec![row.clone()],
        Some(Value::Array(rows)) if !rows.is_empty() && rows.iter().all(|row| row.is_array() || row.is_object()) => rows.clone(),
        Some(row @ Value::Array(cells)) if !cells.is_empty() && cells.iter().all(|cell| !cell.is_array() && !cell.is_object()) => vec![row.clone()],
        _ => return Err(format!("give the rows to add: {HOW}")),
    };
    Ok(rows)
}

/// A row as its cells: an object's values stand under the headers it names them by.
fn by_headers(row: &Value, headers: &[String]) -> Result<Vec<Value>, String> {
    let fields: &Map<String, Value> = match row {
        Value::Array(cells) => return Ok(cells.clone()),
        Value::Object(fields) => fields,
        _ => return Err(format!("give the rows to add: {HOW}")),
    };
    let same = |header: &str, name: &str| header.trim().to_lowercase() == name.trim().to_lowercase();
    if let Some(unknown) = fields.keys().find(|name| !headers.iter().any(|header| same(header, name))) {
        return Err(format!("the table has no column {unknown:?}. Its headers are: {}", headers.iter().filter(|header| !header.is_empty()).map(|header| format!("{header:?}")).collect::<Vec<_>>().join(", ")));
    }
    let mut cells: Vec<Value> = headers.iter().map(|header| fields.iter().find(|(name, _)| same(header, name)).map_or(Value::Null, |(_, value)| value.clone())).collect();
    // What the row says nothing of at its end is not written over.
    while cells.last().is_some_and(Value::is_null) {
        cells.pop();
    }
    Ok(cells)
}
