//! A guarded table write, verified against a fresh server read.
mod identity;
use super::cells::{pasted, same};
use super::*;
use serde_json::Map;
use std::{
    thread,
    time::{Duration, Instant},
};

const ORIGIN: &str = "https://docs.google.com";
const EDITOR: &str = include_str!("editor.js");

pub(super) struct Table {
    rows: Vec<Vec<String>>,
    row: usize,
    col: usize,
    /// The column that tells its rows from one another, when one does.
    identity: Option<usize>,
}

/// How many blank cells the script is told by name; the count of them all goes with it.
const BLANKS_TOLD: usize = 60;

impl Table {
    pub(super) fn new(start: &str, rows: Option<&Value>) -> Result<Self, String> {
        let (row, col) = read::a1(start)?;
        let data = rows
            .and_then(Value::as_array)
            .ok_or("Pass a two-dimensional array of plain values.")?;
        let width = data.first().and_then(Value::as_array).map_or(0, Vec::len);
        if width == 0 || row.saturating_add(data.len()) > 10_000_000 || col.saturating_add(width) > 18_278 {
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
        let identity = identity::of(&rows, row);
        Ok(Self { rows, row, col, identity })
    }

    // Only called after a full server comparison. Neither return values nor
    // console output from model-written JavaScript can manufacture this receipt.
    fn verified(&self, ctx: &mut Ctx<'_>, url: &str, changed: bool, route: &str) -> Value {
        let mut result = json!({"verified":true,"url":url,"rows":self.rows.len(),
            "columns":self.rows[0].len(),"changed":changed});
        if route == "api" { result["method"] = json!(route); }
        let mut gaps = vec![];
        if let Some(identity) = self.identity {
            for (r, row) in self.rows.iter().enumerate().skip(1) {
                for (c, cell) in row.iter().enumerate() {
                    if cell.is_empty() {
                        gaps.push(json!({"cell":self.cell(r,c),"entity":row[identity],"field":self.rows[0][c]}));
                    }
                }
            }
            result["missing"] = json!(gaps.iter().take(BLANKS_TOLD).collect::<Vec<_>>());
            if gaps.len() > BLANKS_TOLD {
                result["missingInAll"] = json!(gaps.len());
            }
            result["dataRows"] = json!(self.rows.len()-1);
            let _ = ctx.native(crate::browse::SkillRequest::Research(crate::browse::ResearchWrite::Verified {
                url:url.to_owned(), rows:self.rows.clone(), identity, gaps:gaps.clone(),
            }));
        }
        ctx.diagnostic(json!({"phase":"sheets.verified","route":route,"changed":changed,
            "rows":self.rows.len(),"columns":self.rows[0].len(),"research":self.identity.is_some(),
            "missingCells":gaps.iter().map(|g|&g["cell"]).collect::<Vec<_>>() }));
        result
    }

    /// The cells whose value the sheet shows in another form, as in the format of the column, with what they show.
    fn other_forms(&self, data: &[Vec<String>]) -> Map<String, Value> {
        let shown = |r: usize, c: usize| data.get(self.row + r).and_then(|line| line.get(self.col + c)).map(String::as_str).unwrap_or_default();
        let cells = self.rows.iter().enumerate().flat_map(|(r, line)| line.iter().enumerate().map(move |(c, wanted)| (r, c, wanted)));
        cells.filter(|(r, c, wanted)| shown(*r, *c) != wanted.as_str()).take(BLANKS_TOLD).map(|(r, c, _)| (self.cell(r, c), json!(shown(r, c)))).collect()
    }

    pub(super) fn cell(&self, r: usize, c: usize) -> String {
        format!("{}{}", read::letters(self.col + c), self.row + r + 1)
    }

    /// Whether these rows stand in the sheet from `row` and `col` on.
    pub(super) fn stands_at(&self, data: &[Vec<String>], row: usize, col: usize, same: impl Fn(&str, &str) -> bool) -> bool {
        let shown = |r: usize, c: usize| data.get(row + r).and_then(|line| line.get(col + c)).map(String::as_str).unwrap_or_default();
        self.rows.iter().enumerate().all(|(r, line)| line.iter().enumerate().all(|(c, wanted)| same(shown(r, c), wanted)))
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
                if !same(actual, wanted) {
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
    let data = prepare(ctx, "A1", args.get(1))?;
    let uid = match args.get(2) {
        None => 0,
        Some(v) => v.as_u64().ok_or("Expected a numeric account index.")?,
    };
    let query = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("title", title)
        .finish();
    let path = format!("/spreadsheets/u/{uid}/create?{query}");
    if let Err(why) = ctx.change() {
        ctx.diagnostic(json!({"phase":"sheets.permission","ok":false,
            "failure":if ctx.held {"approval_pending"} else {"read_only"}}));
        return Err(why);
    }
    let _ = ctx.native(crate::browse::SkillRequest::Research(crate::browse::ResearchWrite::Started));
    let result = ctx
        .in_page(ORIGIN, &path, EDITOR, json!({"create":true,"editorTiming":true}))
        .map_err(|err| format!("{err} Creation is uncertain. Check recent files before creating another spreadsheet."))?;
    let (mut doc, gid) = sheet_of(result.get("url"))?;
    if doc.uid.is_some_and(|account| account != uid) {
        return Err("The editor opened a different account.".into());
    }
    doc.uid = Some(uid);
    write(ctx, doc, gid.unwrap_or_else(|| "0".into()), data, Write { created: Some(path), ..Write::default() })
}

pub(super) fn write_range(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    validate_target(args.first())?;
    let (doc, from_url) = sheet_of(args.first())?;
    let (named, first) = read::split(text_arg(args.get(1), "first cell")?);
    // A range is named by its first cell: the rows say how far it goes.
    let data = prepare(ctx, first.split(':').next().unwrap_or(first), args.get(2))?;
    let overwrite = args.get(3).and_then(Value::as_bool) == Some(true);
    if let Err(why) = ctx.change() {
        ctx.diagnostic(json!({"phase":"sheets.permission","ok":false,
            "failure":if ctx.held {"approval_pending"} else {"read_only"}}));
        return Err(why);
    }
    let named = named.or_else(|| args.first().filter(|target| target.is_object()).and_then(|target| sheet_named(Some(target))));
    // With no sheet named anywhere it is the first one there is, whose id is mostly 0 and not always.
    let gid = gid_of(ctx, &doc, named, from_url)?;
    let _ = ctx.native(crate::browse::SkillRequest::Research(crate::browse::ResearchWrite::Started));
    write(ctx, doc, gid, data, Write { overwrite, ..Write::default() })
}

/// How a table is written: over what stands there; into the file whose address made it; and what was just read of the sheet, which
/// saves the look before the write.
#[derive(Default)]
pub(super) struct Write {
    pub(super) overwrite: bool,
    pub(super) created: Option<String>,
    pub(super) seen: Option<Vec<Vec<String>>>,
}

pub(super) fn write(ctx: &mut Ctx<'_>, doc: Doc, gid: String, data: Table, how: Write) -> Result<Value, String> {
    let Write { overwrite, created, seen } = how;
    let first = data.cell(0, 0);
    let url = format!("{}#gid={gid}&range={first}", address(KIND, &doc, "edit"));
    let path = created.unwrap_or_else(|| url[ORIGIN.len()..].to_owned());
    let verify = |ctx: &mut Ctx<'_>, attempt: u32| {
        let started = Instant::now();
        let response = fetch(ctx, &doc, &format!("export?format=csv&gid={gid}&sidCheck={attempt}"));
        ctx.diagnostic(
            json!({"phase":"sheets.csv","attempt":attempt,"elapsedMs":started.elapsed().as_millis(),
            "ok":response.is_ok(),"failure":response.as_ref().err().map(|e|crate::conduct::diagnostics::reason(e)),"bytes":response.as_ref().ok().map(String::len)}),
        );
        let csv = response?;
        if csv.trim_start().starts_with('<') && csv.to_ascii_lowercase().contains("<html") {
            return Err("Expected a CSV export.".to_owned());
        }
        let read = read::csv(&csv);
        let comparison = data.compare(&read);
        ctx.diagnostic(json!({"phase":"sheets.compare","attempt":attempt,
            "firstMismatch":comparison.0,"firstConflict":comparison.1}));
        Ok((comparison.0, comparison.1, data.other_forms(&read)))
    };
    let verified = |ctx: &mut Ctx<'_>, changed: bool, forms: Map<String, Value>| {
        let mut told = data.verified(ctx, &url, changed, "session");
        if !forms.is_empty() {
            told["shownAs"] = json!(forms);
        }
        told
    };
    let mut initial = match &seen {
        Some(seen) => {
            let (differs, occupied) = data.compare(seen);
            Ok((differs, occupied, data.other_forms(seen)))
        }
        None => verify(ctx, 0),
    };
    if let Err(error) = &initial && crate::conduct::diagnostics::reason(error) == "rate_limited" {
        ctx.diagnostic(json!({"phase":"sheets.csv.retry","failure":"rate_limited","delayMs":1000}));
        thread::sleep(Duration::from_secs(1));
        initial = verify(ctx, 1);
    }
    let (different, conflict, forms) = initial.map_err(|err| format!("{url} could not be checked before writing. {err}"))?;
    if different.is_none() {
        return Ok(verified(ctx, false, forms));
    }
    if let Some(cell) = conflict
        && !overwrite
    {
        return Err(format!(
            "{url} already has a different value at {cell}. Read it before intentional replacement."
        ));
    }
    let result = ctx.in_page(
        ORIGIN,
        &path,
        EDITOR,
        json!({"id":doc.id,"gid":gid,"first":first,"rows":data.rows.iter().map(|row| row.iter().map(|cell| pasted(cell)).collect()).collect::<Vec<Vec<String>>>(),
            "singleDispatch":true,"editorTiming":true}),
    );
    if let Err(why) = &result
        && why.contains("No paste sent")
    {
        return Err(format!("{url} {why} Use this file and sid.finalTable for recovery."));
    }
    // A lost acknowledgement can follow a successful paste. Only retry the read.
    let uncertainty = match &result {
        Ok(answer) if answer["sent"] == true => String::new(),
        Ok(_) => "No paste acknowledgement.".into(),
        Err(error) => error.clone(),
    };
    let mut last = String::new();
    for i in 1..=6 {
        thread::sleep(Duration::from_millis(100 << (i - 1)));
        match verify(ctx, i) {
            Ok((None, _, forms)) => return Ok(verified(ctx, true, forms)),
            Ok((Some(cell), ..)) => last = format!("value differs at {cell}"),
            Err(why) => last = why,
        }
    }
    Err(format!(
        "{url} save unverified ({last}). {uncertainty} Check the existing file. Do not create or paste again."
    ))
}

fn prepare(ctx: &mut Ctx<'_>, start: &str, rows: Option<&Value>) -> Result<Table, String> {
    let data = Table::new(start, rows);
    ctx.diagnostic(json!({"phase":"sheets.validate","ok":data.is_ok(),
    "rows":rows.and_then(Value::as_array).map(Vec::len),
    "columns":data.as_ref().ok().map(|table|table.rows[0].len()),
    "failure":data.as_ref().err().map(|_|"shape")}));
    data
}

// Never silently turn a malformed account or sheet selector into the default.
pub(super) fn validate_target(target: Option<&Value>) -> Result<(), String> {
    let invalid = "Invalid Google Sheets destination. Check the account and sheet id.";
    let valid = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()) && s.parse::<u64>().is_ok();
    if let Some(Value::String(s)) = target
        && let Ok(url) = url::Url::parse(s)
    {
        if url.origin().ascii_serialization() != ORIGIN || !url.username().is_empty() || url.password().is_some() {
            return Err(invalid.into());
        }
        let segments: Vec<_> = url.path_segments().ok_or(invalid)?.collect();
        match segments.as_slice() {
            ["spreadsheets", "u", uid, "d", ..] if valid(uid) => {}
            ["spreadsheets", "d", ..] => {}
            _ => return Err(invalid.into()),
        }
        let mut sheet = None;
        for (key, value) in url
            .query_pairs()
            .chain(url::form_urlencoded::parse(url.fragment().unwrap_or("").as_bytes()))
        {
            if key == "gid" {
                if !valid(&value) || sheet.as_ref().is_some_and(|id| id != &value) {
                    return Err(invalid.into());
                }
                sheet = Some(value);
            }
        }
    }
    if let Some(Value::Object(fields)) = target {
        for name in ["uid", "gid"] {
            if let Some(v) = fields.get(name)
                && !v.is_null()
                && !v.is_u64()
                && !v.as_str().is_some_and(valid)
            {
                return Err(invalid.into());
            }
        }
    }
    Ok(())
}
