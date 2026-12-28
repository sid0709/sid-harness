//! The slides as they are given, in Markdown or as a list of them: each with its title, what stands under it, and what its speaker
//! says. In Markdown a heading begins a slide, and so does a line of dashes; `#` with a line or two under it is a title slide.

use serde_json::Value;

use crate::browse::markdown::{Token, tokens};

/// Words of a line that look one way.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Run {
    pub(crate) text: String,
    pub(crate) bold: bool,
    pub(crate) italic: bool,
    pub(crate) code: bool,
    pub(crate) link: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Mark {
    #[default]
    Plain,
    Point,
    Number,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Line {
    pub(crate) level: usize,
    pub(crate) mark: Mark,
    pub(crate) runs: Vec<Run>,
}

impl Line {
    pub(crate) fn words(&self) -> String {
        words(&self.runs)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Slide {
    /// A title slide: its lines are what stands small under the title.
    pub(crate) opening: bool,
    pub(crate) title: String,
    pub(crate) lines: Vec<Line>,
    /// The cells of a table, the header row first.
    pub(crate) table: Vec<Vec<Vec<Run>>>,
    pub(crate) notes: String,
}

impl Slide {
    /// Every line of words the slide shows.
    pub(crate) fn shown(&self) -> Vec<String> {
        let cells = self.table.iter().flatten().map(|cell| words(cell));
        std::iter::once(self.title.clone()).chain(self.lines.iter().map(Line::words)).chain(cells).filter(|words| !words.is_empty()).collect()
    }
}

/// How deep a point may stand under others.
const DEEPEST: usize = 4;
pub(crate) const SHAPES: &str = "Give the slides as Markdown (\"# Title\\nSubtitle\\n\\n## First slide\\n- a point\\n  - under it\\nNotes: what to say\") or as a list of {title, subtitle, points: [\"a point\", [\"under it\"]], text, table: [[\"Head\"], [\"cell\"]], notes}.";
const FIELDS: &[&str] = &["title", "subtitle", "points", "text", "table", "notes"];

/// The slides of `given`: Markdown, one slide or a list of them.
pub(crate) fn slides(given: Option<&Value>) -> Result<Vec<Slide>, String> {
    let slides = match given {
        Some(Value::String(text)) => read(text)?,
        Some(one @ Value::Object(_)) => vec![slide(one)?],
        Some(Value::Array(all)) => all.iter().map(|one| match one {
            Value::String(text) => read(text),
            one => slide(one).map(|slide| vec![slide]),
        }).collect::<Result<Vec<_>, _>>()?.into_iter().flatten().collect(),
        _ => Vec::new(),
    };
    if slides.is_empty() { Err(format!("there is no slide to make. {SHAPES}")) } else { Ok(slides) }
}

/// One slide of a list.
fn slide(given: &Value) -> Result<Slide, String> {
    let fields = given.as_object().ok_or_else(|| format!("a slide is Markdown or an object. {SHAPES}"))?;
    if let Some(other) = fields.keys().find(|key| !FIELDS.contains(&key.as_str())) {
        return Err(format!("a slide has no {other:?}: what is put in here is {}. Pictures, layouts and colours are the editor's.", FIELDS.join(", ")));
    }
    let text = |key: &str| match fields.get(key) {
        None | Some(Value::Null) => Ok(String::new()),
        Some(words) => words.as_str().map(str::to_string).ok_or_else(|| format!("{key} must be text. {SHAPES}")),
    };
    let mut slide = Slide { title: plain(&text("title")?), notes: text("notes")?.trim().to_string(), ..Slide::default() };
    let subtitle = text("subtitle")?;
    slide.opening = !subtitle.trim().is_empty() && ["points", "text", "table"].iter().all(|key| fields.get(*key).is_none_or(Value::is_null));
    let mut body = Body::default();
    for line in subtitle.lines().chain(text("text")?.lines()) {
        body.line(line)?;
    }
    match fields.get("points") {
        None | Some(Value::Null) => {}
        Some(Value::String(points)) => points.lines().try_for_each(|line| body.line(line))?,
        Some(Value::Array(points)) => body.points(points, 0)?,
        Some(_) => return Err(format!("points must be a list. {SHAPES}")),
    }
    slide.lines = body.lines;
    slide.table = body.table;
    if let Some(rows) = fields.get("table").filter(|table| !table.is_null()) {
        let cell = |cell: &Value| runs(&cell.as_str().map_or_else(|| cell.to_string(), str::to_string));
        slide.table = rows.as_array().into_iter().flatten().map(|row| row.as_array().map(|cells| cells.iter().map(cell).collect())).collect::<Option<Vec<_>>>().filter(|rows| !rows.is_empty()).ok_or_else(|| format!("a table is a list of rows, and a row a list of cells. {SHAPES}"))?;
    }
    if slide.shown().is_empty() { Err(format!("a slide of the list holds nothing. {SHAPES}")) } else { Ok(slide) }
}

/// The slides of Markdown.
fn read(markdown: &str) -> Result<Vec<Slide>, String> {
    let mut slides: Vec<(usize, Slide)> = Vec::new();
    let (mut body, mut open, mut noted) = (Body::default(), false, false);
    for line in markdown.lines().chain(["---"]) {
        let trimmed = line.trim();
        let level = trimmed.bytes().take_while(|byte| *byte == b'#').count();
        let heading = trimmed[level..].strip_prefix(' ').filter(|_| level == 1 || level == 2);
        if heading.is_some() || (trimmed.len() >= 3 && trimmed.bytes().all(|byte| byte == b'-')) {
            if open {
                let (level, slide) = slides.last_mut().ok_or("a slide is missing")?;
                let body = std::mem::take(&mut body);
                slide.opening = *level == 1 && body.table.is_empty() && body.lines.len() <= 3 && body.lines.iter().all(|line| line.mark == Mark::Plain);
                (slide.lines, slide.table) = (body.lines, body.table);
                slide.notes = slide.notes.trim().to_string();
            }
            (open, noted) = (heading.is_some(), false);
            if let Some(title) = heading {
                slides.push((level, Slide { title: plain(title), ..Slide::default() }));
            }
            continue;
        }
        if trimmed.is_empty() && !noted {
            continue;
        }
        if !open {
            slides.push((2, Slide::default()));
            open = true;
        }
        let (_, slide) = slides.last_mut().ok_or("a slide is missing")?;
        if let Some(said) = notes(trimmed) {
            noted = true;
            slide.notes.push_str(&said);
        } else if noted {
            slide.notes.push('\n');
            slide.notes.push_str(trimmed);
        } else {
            body.line(line)?;
        }
    }
    Ok(slides.into_iter().map(|(_, slide)| slide).filter(|slide| !slide.shown().is_empty() || !slide.notes.is_empty()).collect())
}

/// What stands behind `Notes:`.
fn notes(line: &str) -> Option<String> {
    let bare = line.trim_start_matches(['*', '_', ' ']);
    let start = ["speaker notes:", "notes:"].into_iter().find(|word| bare.get(..word.len()).is_some_and(|start| start.eq_ignore_ascii_case(word)))?;
    Some(bare[start.len()..].trim_start_matches(['*', '_']).trim().to_string())
}

/// What stands under a title, as it is read line by line.
#[derive(Default)]
struct Body {
    lines: Vec<Line>,
    table: Vec<Vec<Vec<Run>>>,
    /// How far the open points are indented, the outermost first.
    open: Vec<usize>,
}

impl Body {
    fn line(&mut self, line: &str) -> Result<(), String> {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("```") {
            return Ok(());
        }
        if trimmed.contains("![") {
            return Err("a picture cannot be put in here: leave it out, and say that it is still to be added in the editor. Nothing was made.".into());
        }
        if let Some(row) = trimmed.strip_prefix('|') {
            let row = row.strip_suffix('|').unwrap_or(row);
            if !row.chars().all(|c| matches!(c, '-' | ':' | '|' | ' ')) {
                self.table.push(row.split('|').map(|cell| runs(cell.trim())).collect());
            }
            return Ok(());
        }
        let indent = line.chars().take_while(|c| c.is_whitespace()).map(|c| if c == '\t' { 4 } else { 1 }).sum();
        if let Some((mark, words)) = point(trimmed) {
            while self.open.last().is_some_and(|open| indent < *open) {
                self.open.pop();
            }
            if self.open.last().is_none_or(|open| indent > *open) {
                self.open.push(indent);
            }
            self.lines.push(Line { level: (self.open.len() - 1).min(DEEPEST), mark, runs: runs(words) });
        } else if let (true, Some(last)) = (indent > 0 && !self.open.is_empty(), self.lines.last_mut()) {
            // The rest of a point that was written on two lines.
            last.runs.push(Run { text: " ".into(), ..Run::default() });
            last.runs.extend(runs(trimmed));
        } else {
            self.open.clear();
            let small = trimmed.trim_start_matches('#');
            let mut runs = runs(small.trim());
            if small.len() < trimmed.len() && small.starts_with(' ') {
                runs.iter_mut().for_each(|run| run.bold = true);
            }
            self.lines.push(Line { level: 0, mark: Mark::Plain, runs });
        }
        Ok(())
    }

    /// The points of a list: text, or a list of those under the one before.
    fn points(&mut self, points: &[Value], level: usize) -> Result<(), String> {
        for one in points {
            match one {
                Value::String(words) => {
                    let indent = words.chars().take_while(|c| *c == ' ').count() / 2;
                    let (mark, words) = point(words.trim()).unwrap_or((Mark::Point, words.trim()));
                    self.lines.push(Line { level: (level + indent).min(DEEPEST), mark, runs: runs(words) });
                }
                Value::Array(under) => self.points(under, level + 1)?,
                _ => return Err(format!("a point is text. {SHAPES}")),
            }
        }
        Ok(())
    }
}

/// The mark a line begins with, and its words.
fn point(trimmed: &str) -> Option<(Mark, &str)> {
    if let Some(words) = ["- ", "* ", "+ ", "• "].iter().find_map(|mark| trimmed.strip_prefix(mark)) {
        return Some((Mark::Point, words.trim_start_matches("[ ] ").trim()));
    }
    let digits = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    let words = trimmed[digits..].strip_prefix(". ").or_else(|| trimmed[digits..].strip_prefix(") "))?;
    (1..=3).contains(&digits).then_some((Mark::Number, words.trim()))
}

/// A line's words, each with its looks.
fn runs(markdown: &str) -> Vec<Run> {
    fn walk(markdown: &str, depth: usize, looks: &Run, out: &mut Vec<Run>) {
        for token in tokens(markdown, depth) {
            let mut looks = looks.clone();
            let inner = match token {
                Token::Plain(words) | Token::Address(words) => {
                    looks.text = words.replace('\t', " ");
                    if matches!(token, Token::Address(_)) {
                        looks.link = Some(words.to_string());
                    }
                    if !looks.text.is_empty() {
                        out.push(looks);
                    }
                    continue;
                }
                Token::Code(words) => {
                    out.push(Run { text: words.to_string(), code: true, ..looks });
                    continue;
                }
                Token::Strong(inner) => {
                    looks.bold = true;
                    inner
                }
                Token::Em(inner) => {
                    looks.italic = true;
                    inner
                }
                Token::Link { words, address } => {
                    looks.link = Some(address.to_string());
                    words
                }
                Token::Words(inner) => inner,
            };
            walk(inner, depth + 1, &looks, out);
        }
    }
    let mut out = Vec::new();
    walk(markdown, 0, &Run::default(), &mut out);
    out
}

fn words(runs: &[Run]) -> String {
    runs.iter().map(|run| run.text.as_str()).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ")
}

fn plain(markdown: &str) -> String {
    words(&runs(&markdown.replace('\n', " ")))
}
