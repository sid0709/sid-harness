//! One guarded editor operation. Only the server's CSV export can confirm a write.
use super::*;
use std::{thread, time::Duration};

const ORIGIN: &str = "https://docs.google.com";
const EDITOR: &str = include_str!("editor.js");

struct Table {
    rows: Vec<Vec<String>>,
    row: usize,
    col: usize,
}

impl Table {
    fn new(start: &str, rows: Option<&Value>) -> Result<Self, String> {
        let (row, col) = read::a1(start)?;
        let data = rows
            .and_then(Value::as_array)
            .ok_or("Pass a two-dimensional array of plain values.")?;
        let width = data.first().and_then(Value::as_array).map_or(0, Vec::len);
        if width == 0
            || row.saturating_add(data.len()) > 10_000_000
            || col.saturating_add(width) > 18_278
        {
            return Err("The table is empty or the destination is outside the grid.".into());
        }
        let mut rows = Vec::new();
        for line in data {
            let cells = line
                .as_array()
                .filter(|v| v.len() == width)
                .ok_or("All rows must have the same width.")?;
            let mut values = Vec::new();
            for entry in cells {
                let value = match entry {
                    Value::String(s) => s.replace("\r\n", "\n").replace('\r', "\n"),
                    Value::Number(n) => n.to_string(),
                    Value::Bool(b) => b.to_string().to_uppercase(),
                    Value::Null => String::new(),
                    _ => return Err("Each cell must be a plain value.".into()),
                };
                if value.trim_start().starts_with('=') || value.contains('\0') {
                    return Err("Formulas and NUL bytes are not allowed in a plain table.".into());
                }
                values.push(value);
            }
            rows.push(values);
        }
        Ok(Self { rows, row, col })
    }

    fn cell(&self, r: usize, c: usize) -> String {
        format!("{}{}", read::letters(self.col + c), self.row + r + 1)
    }

    fn compare(&self, data: &[Vec<String>]) -> (Option<String>, Option<String>) {
        let (mut mismatch, mut occupied) = (None, None);
        for (r, line) in self.rows.iter().enumerate() {
            for (c, wanted) in line.iter().enumerate() {
                let actual = data
                    .get(self.row + r)
                    .and_then(|a| a.get(self.col + c))
                    .map(String::as_str)
                    .unwrap_or_default();
                if actual != wanted {
                    mismatch.get_or_insert_with(|| self.cell(r, c));
                    if !actual.is_empty() {
                        occupied.get_or_insert_with(|| self.cell(r, c));
                    }
                }
            }
        }
        (mismatch, occupied)
    }
}

pub(super) fn create(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let title = text_arg(args.first(), "spreadsheet title")?.trim();
    if title.is_empty() {
        return Err("Give the spreadsheet a title.".into());
    }
    let data = Table::new("A1", args.get(1))?;
    let uid = match args.get(2) {
        None => 0,
        Some(v) => v.as_u64().ok_or("Expected a numeric account index.")?,
    };
    let query = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("title", title)
        .finish();
    let path = format!("/spreadsheets/u/{uid}/create?{query}");
    ctx.change()?;
    let result = ctx.in_page(ORIGIN,&path,EDITOR,json!({"create":true}))
        .map_err(|err| format!("{err} Creation is uncertain. Check recent files before creating another spreadsheet."))?;
    let (mut doc, gid) = sheet_of(result.get("url"))?;
    if doc.uid.is_some_and(|account| account != uid) {
        return Err("The editor opened a different account.".into());
    }
    doc.uid = Some(uid);
    write(
        ctx,
        doc,
        gid.unwrap_or_else(|| "0".into()),
        data,
        false,
        Some(path),
    )
}

pub(super) fn write_range(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let (doc, gid) = sheet_of(args.first())?;
    let data = Table::new(text_arg(args.get(1), "first cell")?, args.get(2))?;
    let overwrite = args.get(3).and_then(Value::as_bool) == Some(true);
    ctx.change()?;
    write(
        ctx,
        doc,
        gid.unwrap_or_else(|| "0".into()),
        data,
        overwrite,
        None,
    )
}

fn write(
    ctx: &mut Ctx<'_>,
    doc: Doc,
    gid: String,
    data: Table,
    overwrite: bool,
    created: Option<String>,
) -> Result<Value, String> {
    let first = data.cell(0, 0);
    let url = format!("{}#gid={gid}&range={first}", address(KIND, &doc, "edit"));
    let path = created.unwrap_or_else(|| url[ORIGIN.len()..].to_owned());
    let verify = |ctx: &mut Ctx<'_>, attempt: u32| {
        let csv = fetch(
            ctx,
            &doc,
            &format!("export?format=csv&gid={gid}&sidCheck={attempt}"),
        )?;
        if csv.trim_start().starts_with('<') && csv.to_ascii_lowercase().contains("<html") {
            return Err("Expected a CSV export.".to_owned());
        }
        Ok(data.compare(&read::csv(&csv)))
    };
    let answer = |changed: bool| json!({"verified":true,"url":url,"rows":data.rows.len(),"columns":data.rows[0].len(),"changed":changed});
    let (different, conflict) = verify(ctx, 0)
        .map_err(|err| format!("{url} could not be checked before writing. {err}"))?;
    if different.is_none() {
        return Ok(answer(false));
    }
    if let Some(cell) = conflict
        && !overwrite
    {
        return Err(format!(
            "{url} already has a different value at {cell}. Read it before intentional replacement."
        ));
    }
    let result = ctx
        .in_page(
            ORIGIN,
            &path,
            EDITOR,
            json!({"id":doc.id,"gid":gid,"first":first,"rows":data.rows}),
        )
        .map_err(|err| {
            format!("{url} could not confirm paste. {err} Check the sheet before retrying.")
        })?;
    if result["sent"] != true {
        return Err(format!("{url} did not acknowledge a paste."));
    }
    let mut last = String::new();
    for i in 1..=6 {
        thread::sleep(Duration::from_millis(100 << (i - 1)));
        match verify(ctx, i) {
            Ok((None, _)) => return Ok(answer(true)),
            Ok((Some(cell), _)) => last = format!("value differs at {cell}"),
            Err(why) => last = why,
        }
    }
    Err(format!(
        "{url} save unverified ({last}). Check the existing file. Do not create or paste again."
    ))
}
