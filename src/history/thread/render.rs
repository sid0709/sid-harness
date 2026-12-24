use super::*;

/// One message of the person and what came of it.
struct Exchange<'a> {
    /// When its first line was written.
    ts: &'a str,
    /// The run it belongs to, by the folder that run keeps its files in: the run that ended it, or, until one has, the run
    /// that began it.
    run: &'a str,
    /// What the person said: the message that began the run, then what they said while it went on.
    person: Vec<Words<'a>>,
    tools: Vec<&'a Item>,
    agent: Option<&'a Item>,
}

/// A message of the person, with the names of the files handed over with it.
struct Words<'a> {
    text: &'a str,
    via: Via,
    files: &'a [String],
}

impl Words<'_> {
    /// The message as a record tells it, at most `most` characters of its words. Files alone were said by their names, which
    /// are told once.
    fn told(&self, most: usize) -> String {
        let files = self.files.join(", ");
        if self.files.is_empty() {
            clip(self.text, most)
        } else if self.text == files {
            format!("[handed over: {files}]")
        } else {
            format!("{} [handed over: {files}]", clip(self.text, most))
        }
    }
}

/// How much of what messages and events said a record tells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Detail {
    /// What they said, as far as it was kept.
    Full,
    /// Their headers only.
    Headers,
}

/// How much of each text a record tells.
struct Limits {
    person: usize,
    answer: usize,
    said: usize,
}

/// A record told to a run.
const TOLD: Limits = Limits { person: crate::TEXT_CHARS, answer: crate::TEXT_CHARS, said: 65_536 };
/// The turns a summary is written from: told more fully, since little else will be left of them.
const MATERIAL: Limits = Limits { person: crate::TEXT_CHARS, answer: crate::TEXT_CHARS, said: 65_536 };

impl Thread {
    /// Reads a thread from the text of its file. Lines that cannot be read are skipped and counted.
    pub fn parse(id: &str, text: &str) -> Thread {
        let mut thread = Thread { id: id.to_string(), ..Thread::default() };
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            match Line::from_json(line) {
                Ok(line) => thread.lines.push(line),
                Err(_) => thread.skipped += 1,
            }
        }
        thread
    }

    /// Whether anything was said in it.
    pub fn has_turns(&self) -> bool {
        self.lines.iter().any(|line| matches!(line.item, Item::User { .. }))
    }

    /// What it is called: the title it was given, else the first thing the person said.
    pub fn title(&self) -> String {
        let given = self.lines.iter().find_map(|line| match &line.item {
            Item::Meta { title, .. } if !title.trim().is_empty() => Some(title.clone()),
            _ => None,
        });
        let first = || self.lines.iter().find_map(|line| if let Item::User { text, .. } = &line.item { Some(clip_text(&squeeze(text), 60)) } else { None });
        given.or_else(first).unwrap_or_default()
    }

    /// The newest summary, and the lines in force with it: those written before it from the moment it
    /// keeps on, then those written after it. Without a summary, all of them.
    fn in_force(&self) -> (Option<&Item>, Vec<&Line>) {
        let counts = |line: &&Line| !matches!(line.item, Item::Meta { .. } | Item::Summary { .. });
        let Some(at) = self.lines.iter().rposition(|line| matches!(line.item, Item::Summary { .. })) else {
            return (None, self.lines.iter().filter(counts).collect());
        };
        let summary = &self.lines[at].item;
        let keep_from = match summary {
            Item::Summary { keep_from, .. } => keep_from.as_str(),
            _ => "",
        };
        let kept = self.lines[..at].iter().filter(|line| !keep_from.is_empty() && line.ts.as_str() >= keep_from).filter(counts);
        let after = self.lines[at + 1..].iter().filter(counts);
        (Some(summary), kept.chain(after).collect())
    }

    /// The exchanges in force.
    fn exchanges(&self) -> (Option<&Item>, Vec<Exchange<'_>>) {
        let (summary, lines) = self.in_force();
        (summary, exchanges_of(&lines))
    }

    /// The route of the last turn that had one, and how long ago it ended.
    pub fn prior(&self, now_secs: u64) -> Option<Prior> {
        self.lines.iter().rev().find_map(|line| match &line.item {
            Item::Agent { route: Some(route), by, .. } if !route.is_empty() => {
                Some(Prior { route: route.clone(), by: by.clone(), age_secs: now_secs.saturating_sub(line.at().unwrap_or(now_secs)) })
            }
            _ => None,
        })
    }

    /// What the newest turn of the thread stopped to ask the person, when it ended with the run
    /// needing them and nothing was said since: what the run said was in the way and what the
    /// person can do about it, else the words it ended on.
    pub fn waiting(&self) -> Option<String> {
        match &self.lines.iter().rev().find(|line| matches!(line.item, Item::Agent { .. } | Item::User { .. }))?.item {
            Item::Agent { status, text, stop, .. } if status == "need_person" => {
                let from_stop = stop.as_ref().map(|stop| {
                    ["problem", "action"].iter().filter_map(|key| stop.get(*key).and_then(Value::as_str)).map(str::trim).filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ")
                });
                let asked = from_stop.filter(|asked| !asked.is_empty()).unwrap_or_else(|| text.trim().to_string());
                (!asked.is_empty()).then(|| clip(&asked, WAITING_CHARS))
            }
            _ => None,
        }
    }

    /// Whether the last request did not come to its end: the run was stopped or closed before it answered, or it ended
    /// stuck or failed. One that stopped to ask the person did come to an end: they answer it in words.
    pub fn unfinished(&self) -> bool {
        let last = self.lines.iter().rev().find(|line| matches!(line.item, Item::Agent { .. } | Item::User { via: Via::Chat, .. }));
        match last.map(|line| &line.item) {
            Some(Item::User { .. }) => true,
            Some(Item::Agent { status, .. }) => status == "stuck" || status == "failed",
            _ => false,
        }
    }

    /// The task the newest turn was doing, when it ended needing the person and nothing was said since:
    /// the answer goes on with it, and with what the person had allowed for it.
    pub fn carried(&self) -> Option<Carried> {
        self.waiting()?;
        match &self.lines.iter().rev().find(|line| matches!(line.item, Item::Agent { .. } | Item::User { .. }))?.item {
            Item::Agent { carried: Some(carried), .. } if !carried.is_empty() => Some(carried.clone()),
            _ => None,
        }
    }

    /// The conversation as the next run is told it. `now_secs` is the time, for how long ago the
    /// last turn was.
    pub fn render(&self, now_secs: u64) -> Rendered {
        let (summary, exchanges) = self.exchanges();
        if exchanges.is_empty() && summary.is_none() {
            return Rendered::default();
        }
        let waiting = self.waiting();
        let carried = self.carried();
        let task_line = carried.as_ref().map(Carried::line);
        let with_waiting = |text: String| match &waiting {
            Some(asked) => match &task_line {
                Some(task) => format!("{text}\n{}\n{task}", waiting_line(asked)),
                None => format!("{text}\n{}", waiting_line(asked)),
            },
            None => text,
        };
        Rendered {
            full: with_waiting(record(summary, &exchanges, Detail::Full)),
            browser: with_waiting(record(summary, &exchanges, Detail::Headers)),
            brief: brief(&exchanges, waiting.as_deref(), None, BRIEF_PERSON_CHARS, BRIEF_CHARS),
            intake: brief(&exchanges, waiting.as_deref(), task_line.as_deref(), INTAKE_PERSON_CHARS, INTAKE_CHARS),
            prior: self.prior(now_secs),
            waiting,
            carried,
        }
    }

    /// What a summary is to be written from, when the conversation has grown long enough to want
    /// one: more than [`COMPACT_AT`] turns since the last summary, the oldest of them holding enough
    /// to be worth it. All but the newest [`KEEP_EXCHANGES`] stand in the summary, as many as one
    /// summary is written from at a time (the rest wait for the next).
    pub fn compaction(&self) -> Option<Plan> {
        let (summary, exchanges) = self.exchanges();
        if exchanges.len() < COMPACT_AT {
            return None;
        }
        let older = exchanges.len() - KEEP_EXCHANGES;
        let mut unlimited = usize::MAX;
        let mut material = String::new();
        let mut count = 0;
        for exchange in &exchanges[..older] {
            let block = told(exchange, true, Detail::Full, &MATERIAL, &mut unlimited);
            if count > 0 && material.chars().count() + block.chars().count() > MATERIAL_CHARS {
                break;
            }
            material.push_str(&block);
            material.push('\n');
            count += 1;
        }
        if material.chars().count() < COMPACT_MIN_CHARS {
            return None;
        }
        let (prior, before) = match summary {
            Some(Item::Summary { text, covered, .. }) => (Some(text.clone()), *covered),
            _ => (None, 0),
        };
        Some(Plan { prior, material, keep_from: exchanges[count].ts.to_string(), covered: before + count })
    }

    /// The chat the person saw, as entries: what they said and how each run ended. A turn that
    /// has no answer is said to have stopped.
    pub fn transcript(&self) -> Vec<Entry> {
        let mut out = Vec::new();
        let entry = |kind: &str, text: &str| Entry { kind: kind.to_string(), text: text.to_string(), link: String::new(), link_title: String::new(), quotes: Vec::new(), seconds: 0.0, cost: 0.0, run: String::new() };
        // Every line, whatever a summary stands for: the chat the person saw is the whole of what the
        // file holds.
        let all: Vec<&Line> = self.lines.iter().filter(|line| !matches!(line.item, Item::Meta { .. } | Item::Summary { .. })).collect();
        for exchange in exchanges_of(&all) {
            for said in &exchange.person {
                out.push(entry("person", said.text));
            }
            match exchange.agent {
                Some(Item::Agent { status, text, page, quotes, seconds, cost, .. }) => {
                    let mut shown = entry(if status == "done" || status.is_empty() { "done" } else { "problem" }, if text.trim().is_empty() { status } else { text });
                    shown.link = page.url.clone();
                    shown.link_title = page.title.clone();
                    shown.quotes = quotes.clone();
                    shown.seconds = *seconds;
                    shown.cost = *cost;
                    shown.run = exchange.run.to_string();
                    out.push(shown);
                }
                _ if !exchange.person.is_empty() => {
                    let mut unfinished = entry("problem", "This run did not finish.");
                    unfinished.run = exchange.run.to_string();
                    out.push(unfinished);
                }
                _ => {}
            }
        }
        out
    }
}

/// Groups lines into exchanges: what the person said, what was used, how it ended.
fn exchanges_of<'a>(lines: &[&'a Line]) -> Vec<Exchange<'a>> {
    let mut out: Vec<Exchange> = Vec::new();
    for line in lines {
        let ts = line.ts.as_str();
        let run = line.run.as_str();
        match &line.item {
            Item::Meta { .. } | Item::Summary { .. } => {}
            Item::User { via, text, files } => match (via, out.last_mut()) {
                // What was said while a run went on belongs to the exchange that run is.
                (Via::Say, Some(last)) if last.agent.is_none() => last.person.push(Words { text, via: Via::Say, files }),
                _ => out.push(Exchange { ts, run, person: vec![Words { text, via: *via, files }], tools: Vec::new(), agent: None }),
            },
            Item::Tool { .. } => match out.last_mut() {
                Some(last) => last.tools.push(&line.item),
                None => out.push(Exchange { ts, run, person: Vec::new(), tools: vec![&line.item], agent: None }),
            },
            Item::Agent { .. } => match out.last_mut() {
                Some(last) if last.agent.is_none() => {
                    last.agent = Some(&line.item);
                    last.run = run;
                }
                _ => out.push(Exchange { ts, run, person: Vec::new(), tools: Vec::new(), agent: Some(&line.item) }),
            },
        }
    }
    out
}

/// The record: the notice, the summary when there is one, then the exchanges, the newest word for
/// word and the older ones a line each, as many as [`CONTEXT_CHARS`] holds, the oldest left out first.
fn record(summary: Option<&Item>, exchanges: &[Exchange], detail: Detail) -> String {
    let summary_line = match summary {
        Some(Item::Summary { text, .. }) if !text.trim().is_empty() => Some(format!("Earlier in this conversation, as summarized when it grew long: {}", clip(text, SUMMARY_CHARS))),
        _ => None,
    };
    let first_told = exchanges.len().saturating_sub(KEEP_EXCHANGES);
    // The exchanges whose tool results are told: the last few that used a tool.
    let with_results: BTreeSet<usize> = exchanges.iter().enumerate().rev().filter(|(i, e)| *i >= first_told && !e.tools.is_empty()).map(|(i, _)| i).take(KEEP_TOOL_TURNS).collect();

    // Newest first, while the budget allows: the oldest turns are the ones left out. What things said
    // is told newest first too, as far as its own budget goes.
    let mut blocks: Vec<String> = Vec::new();
    let mut used = NOTICE.chars().count() + 1 + MARKER_ROOM + summary_line.as_ref().map_or(0, |line| line.chars().count() + 1);
    let mut said_left = SAID_BUDGET;
    let mut left_out = 0;
    for (i, exchange) in exchanges.iter().enumerate().rev() {
        let block = if i >= first_told { told(exchange, with_results.contains(&i), detail, &TOLD, &mut said_left) } else { old_line(exchange) };
        let length = block.chars().count() + 1;
        if used + length > CONTEXT_CHARS && !blocks.is_empty() {
            left_out = i + 1;
            break;
        }
        used += length;
        blocks.push(block);
    }
    blocks.reverse();
    let mut text = String::from(NOTICE);
    if let Some(line) = summary_line {
        text.push('\n');
        text.push_str(&line);
    }
    if left_out > 0 {
        text.push_str(&format!("\n({left_out} earlier turn{} left out)", if left_out == 1 { "" } else { "s" }));
    }
    for block in blocks {
        text.push('\n');
        text.push_str(&block);
    }
    text
}

/// An exchange word for word, with what the tools returned when `results`, and what the things they
/// found said as far as `said_left` characters allow when `detail` is full.
fn told(exchange: &Exchange, results: bool, detail: Detail, limits: &Limits, said_left: &mut usize) -> String {
    let mut lines: Vec<String> = Vec::new();
    for said in &exchange.person {
        let label = if said.via == Via::Say { "Person (while you worked)" } else { "Person" };
        lines.push(format!("{label}: {}", said.told(limits.person)));
    }
    if results {
        for tool in &exchange.tools {
            if let Item::Tool { name, args, ok, digest, .. } = tool {
                let asked = if args.is_null() || args == &json!({}) { String::new() } else { format!(" {}", clip(&args.to_string(), ARGS_CHARS)) };
                let outcome = if *ok { clip(&digest.what, DIGEST_LINE_CHARS) } else { format!("failed: {}", clip(&digest.what, DIGEST_LINE_CHARS)) };
                lines.push(format!("Used {name}{asked}: {outcome}"));
                for line in digest.lines.iter().take(DIGEST_LINES) {
                    lines.push(format!("  - {}", clip(line, DIGEST_LINE_CHARS)));
                }
                let more = digest.more + digest.lines.len().saturating_sub(DIGEST_LINES);
                if more > 0 {
                    lines.push(format!("  - (and {more} more)"));
                }
                if detail == Detail::Full {
                    for said in digest.says.iter().filter(|said| !said.text.trim().is_empty()) {
                        if *said_left == 0 {
                            break;
                        }
                        let shown = clip(&said.text, limits.said.min(*said_left));
                        *said_left = said_left.saturating_sub(shown.chars().count());
                        let cut = if said.cut || shown.ends_with('…') { " [cut]" } else { "" };
                        lines.push(format!("  - {} says: {shown}{cut}", said.of));
                    }
                }
            }
        }
    } else if !exchange.tools.is_empty() {
        let names: BTreeSet<&str> = exchange.tools.iter().filter_map(|tool| if let Item::Tool { name, .. } = tool { Some(name.as_str()) } else { None }).collect();
        let refs = refs_of(exchange);
        let kept = if refs.is_empty() { String::new() } else { format!("; to read one again: {}", refs.join("; ")) };
        lines.push(format!("Used {} (results not repeated here{kept})", names.into_iter().collect::<Vec<_>>().join(", ")));
    }
    lines.push(match exchange.agent {
        Some(Item::Agent { by, status, text, page, .. }) => {
            let who = match (by.as_str(), status.as_str()) {
                ("", "done" | "") => "Agent".to_string(),
                ("", other) => format!("Agent (stopped: {other})"),
                (by, "done" | "") => format!("Agent ({by})"),
                (by, other) => format!("Agent ({by}, stopped: {other})"),
            };
            let opened = if page.is_empty() { String::new() } else { format!(" [page: {} {}]", clip(&page.title, 80), page.url).replace("  ", " ") };
            format!("{who}: {}{opened}", if text.trim().is_empty() { "(said nothing)".to_string() } else { clip(text, limits.answer) })
        }
        _ => format!("Agent: {STOPPED}"),
    });
    lines.join("\n")
}

/// The references to what an exchange's calls found, the first few: a name and the id to read it by.
fn refs_of(exchange: &Exchange) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for tool in &exchange.tools {
        if let Item::Tool { digest, .. } = tool {
            for reference in &digest.refs {
                if out.len() < REFS_TOLD && !out.contains(reference) {
                    out.push(clip(reference, REF_CHARS));
                }
            }
        }
    }
    out
}

/// An older exchange in one line, with the references to what it found.
fn old_line(exchange: &Exchange) -> String {
    let person = exchange.person.first().map(|said| said.told(OLD_LINE_CHARS)).unwrap_or_default();
    let answer = match exchange.agent {
        Some(Item::Agent { text, .. }) if !text.trim().is_empty() => clip(text, OLD_LINE_CHARS),
        Some(_) => "(said nothing)".to_string(),
        None => STOPPED.to_string(),
    };
    let refs = refs_of(exchange);
    let found = if refs.is_empty() { String::new() } else { format!(" [found: {}]", refs.join("; ")) };
    format!("- Person: {person} -> Agent: {answer}{found}")
}

/// The line that says the newest turn ended asking the person something, so that what they write
/// next is read as the answer to it.
fn waiting_line(asked: &str) -> String {
    format!("The agent stopped there, waiting for the person's answer to: \"{asked}\". What the person says next may be that answer (a yes, a no, a choice, a detail), and then the task it belongs to is still the one being done; it may as well be a new request, and then it is not.")
}

/// The last few exchanges for the router: the person's words, the route and the tool names; and,
/// when the newest ended with the agent asking the person, what it asked, and the task it was doing.
/// The router gets the gist of each message (`person_chars` is short); the sheet of a request gets
/// them almost whole, since what a person allowed or asked for may stand at the end of a long one.
fn brief(exchanges: &[Exchange], waiting: Option<&str>, task: Option<&str>, person_chars: usize, room: usize) -> String {
    if exchanges.is_empty() {
        return String::new();
    }
    let mut lines = vec!["Earlier turns of this conversation, oldest first:".to_string()];
    for exchange in exchanges.iter().rev().take(BRIEF_EXCHANGES).rev() {
        let said = exchange.person.iter().map(|said| said.told(person_chars)).collect::<Vec<_>>().join(" / ");
        let mut tools: Vec<&str> = exchange.tools.iter().filter_map(|tool| if let Item::Tool { name, .. } = tool { Some(name.as_str()) } else { None }).collect();
        tools.dedup();
        let used = if tools.is_empty() { String::new() } else { format!(", used {}", tools.join(", ")) };
        let how = match exchange.agent {
            Some(Item::Agent { route: Some(route), .. }) if !route.is_empty() => format!("handled by the {route} route{used}"),
            Some(Item::Agent { by, .. }) if !by.is_empty() => format!("answered by {by}{used}"),
            Some(_) => format!("answered{used}"),
            None => "no answer (the run stopped)".to_string(),
        };
        lines.push(format!("- Person said: \"{said}\" -> {how}"));
    }
    if let Some(asked) = waiting {
        lines.push(waiting_line(asked));
    }
    if let Some(task) = task {
        lines.push(task.to_string());
    }
    // The newest turns are kept when the lines are too many for the room; what the agent waits
    // for, the last lines, is kept before any.
    let mut text = lines.join("\n");
    while text.chars().count() > room && lines.len() > 2 {
        lines.remove(1);
        text = lines.join("\n");
    }
    clip_text(&text, room)
}

/// One line of a text, cut to `max` characters with an ellipsis when it was longer.
pub(super) fn clip(text: &str, max: usize) -> String {
    let one = squeeze(text);
    if one.chars().count() <= max {
        one
    } else {
        format!("{}…", clip_text(&one, max.saturating_sub(1)).trim_end())
    }
}
