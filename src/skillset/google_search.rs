//! google-search (`googleSearch`): Google's results and news with Google's own filters, read with the browser profile's session
//! and no tab, from the page Google gives for the search's address. The plain web results are asked for (`udm=14`): ten, with no
//! ads. What Google's full page answers above its results (the weather, a score, its overview) is read from that page when asked.

use serde_json::{Value, json};
use time::{Date, Duration, Month, OffsetDateTime, format_description::well_known::Rfc3339};

use super::text::{decode_entities, encode, html_text, number_arg, text_arg};
use super::{Ctx, Function, SiteSkill};

pub(super) static SKILL: SiteSkill = SiteSkill {
    name: "google-search",
    global: "googleSearch",
    sites: &[ORIGIN],
    pages: &["www.google.com/search"],
    sign_in: "",
    changes: None,
    functions: &[Function { name: "search", run: search }],
    prelude: "",
    app: None,
};

const ORIGIN: &str = "https://www.google.com";
const PAGE: &str = include_str!("google_search_page.js");
/// How much of what Google says above its results a script is given, in characters.
const ANSWER: usize = 1600;
/// Lines of Google's page that are its buttons, not what it says.
const BUTTONS: &[&str] = &["Read more", "Show more", "Show less", "Show all", "Translate this page", "Loading...", "Feedback", "Manage your favorites", "AI Mode replied:", "AI Overview", "About this result", "Web results", "."];

/// A search as it is asked of Google.
struct Asked {
    words: String,
    path: String,
    news: bool,
    answer: bool,
    page: u64,
    limit: usize,
}

/// `googleSearch.search(query, {past, news, country, language, site, exact, after, before, page, limit, answer})`, or all of it as
/// one object: `{count, results: [{title, url, site, snippet, date}], page, hasMore, answer}`.
fn search(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let asked = asked(args)?;
    let address = format!("{ORIGIN}{}", asked.path);
    let reply = ctx.get(&address)?;
    if human_check(reply.status, &reply.text) {
        return Err(checked(&address));
    }
    let mut found = if reply.ok() { read(&reply.text, &asked) } else { Vec::new() };
    let mut answer = asked.answer.then(|| above(&reply.text)).flatten();
    if found.is_empty() && !nothing_matched(&reply.text) {
        // Google may load its page a second time by itself, under the first look at it.
        let mut look = || ctx.in_page(ORIGIN, &asked.path, PAGE, json!({}));
        let page = look().or_else(|_| look())?;
        if page["check"] == true {
            return Err(checked(&address));
        }
        let html = page["html"].as_str().unwrap_or_default();
        found = read(html, &asked);
        answer = answer.or_else(|| asked.answer.then(|| above(html)).flatten());
        if found.is_empty() && answer.is_none() && !nothing_matched(html) {
            let sent = page["elsewhere"].as_str().map(|host| format!(", and sent the page to {host}")).unwrap_or_default();
            return Err(format!("Google gave no results this skill can read for {:?} (HTTP {}{sent}): open {address} in a tab and read it there.", asked.words, reply.status));
        }
    }
    let more = reply.text.contains("id=\"pnnext\"");
    found.truncate(asked.limit);
    let mut out = json!({"count": found.len(), "results": found, "page": asked.page, "hasMore": more});
    if let Some(answer) = answer {
        out["answer"] = json!(answer);
    }
    if out["count"] == 0 {
        out["note"] = json!("Google found nothing for these words: try fewer, or without the filters.");
    }
    Ok(out)
}

fn asked(args: &[Value]) -> Result<Asked, String> {
    let (words, options) = match args.first() {
        Some(options @ Value::Object(_)) => (options.get("query").or_else(|| options.get("q")), options),
        words => (words, args.get(1).unwrap_or(&Value::Null)),
    };
    let words = text_arg(words, "the search words").map_err(|error| format!("{error}: googleSearch.search(\"red panda\", {{ past: \"week\" }})"))?;
    let text = |name: &str| options.get(name).and_then(Value::as_str).map(str::trim).filter(|text| !text.is_empty());
    let set = |name: &str| options.get(name) == Some(&json!(true));
    let mut query = if set("exact") && !words.contains('"') { format!("\"{words}\"") } else { words.to_string() };
    for operator in ["site", "after", "before"] {
        if let Some(value) = text(operator) {
            query.push_str(&format!(" {operator}:{}", value.trim_start_matches("https://").trim_end_matches('/')));
        }
    }
    let (news, answer) = (set("news"), set("answer"));
    let mut path = format!("/search?q={}&hl=en", encode(&query));
    path.push_str(match (news, answer) {
        (true, _) => "&tbm=nws",
        (false, true) => "",
        (false, false) => "&udm=14",
    });
    if let Some(past) = text("past").or_else(|| text("time")) {
        let past = past.to_ascii_lowercase();
        let span = ["hour", "day", "week", "month", "year"].into_iter().find(|span| past.contains(span)).or(if past.contains("24") { Some("day") } else { None });
        let span = span.ok_or_else(|| format!("past is hour, day, week, month or year, not {past:?}; for exact days give after and before, \"2027-01-15\""))?;
        path.push_str(&format!("&tbs=qdr:{}", &span[..1]));
    }
    let code = |name: &str| match text(name) {
        None => Ok(None),
        Some(code) if code.len() == 2 && code.chars().all(|c| c.is_ascii_alphabetic()) => Ok(Some(code.to_ascii_lowercase())),
        Some(other) => Err(format!("{name} is a code of two letters, like \"us\" or \"de\", not {other:?}")),
    };
    if let Some(country) = code("country")? {
        path.push_str(&format!("&gl={country}"));
    }
    if let Some(language) = code("language")? {
        path.push_str(&format!("&lr=lang_{language}"));
    }
    let page = number_arg(options.get("page"), "page", 1)?.max(1);
    if page > 1 {
        path.push_str(&format!("&start={}", (page - 1) * 10));
    }
    let limit = number_arg(options.get("limit"), "limit", 10)?.max(1) as usize;
    Ok(Asked { words: words.to_string(), path, news, answer, page, limit })
}

fn human_check(status: u16, page: &str) -> bool {
    status == 429 || page.contains("id=\"captcha-form\"") || page.contains("detected unusual traffic")
}

fn checked(address: &str) -> String {
    format!("Google asks for a human check before it gives results: search no more with this function in this task. Go on with what you have or with the pages you know, or open {address} in a tab, where the person can answer the check.")
}

fn nothing_matched(page: &str) -> bool {
    page.contains("did not match any")
}

fn read(page: &str, asked: &Asked) -> Vec<Value> {
    let page = visible(page);
    let now = crate::tools::clock::local_now().date();
    let mut found: Vec<Value> = Vec::new();
    for result in if asked.news { news(&page) } else { results(&page, now) } {
        let known = |url: &Value| url.as_str().unwrap_or_default().trim_end_matches('/').to_string();
        if !found.iter().any(|had| known(&had["url"]) == known(&result["url"])) {
            found.push(result);
        }
    }
    found
}

/// A page without its scripts, styles, drawings, comments and what it hides: what is left is what it shows, in its tags. The weather is
/// there in both scales, one of them hidden: read together they were 415 degrees.
fn visible(page: &str) -> String {
    let mut out = String::with_capacity(page.len() / 2);
    let mut rest = page;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let name: &str = &rest[1..1 + rest[1..].find(|c: char| !c.is_ascii_alphanumeric() && c != '-').unwrap_or(0)];
        let end = if rest.starts_with("<!--") {
            rest.find("-->").map(|end| end + 3)
        } else if ["script", "style", "noscript"].contains(&name) {
            // A script may hold the words of a tag: it ends at the first end of one.
            let close = format!("</{name}>");
            Some(rest.find(&close).map_or(rest.len(), |end| end + close.len()))
        } else if name == "svg" {
            Some(closed(rest, name))
        } else if !["", "img", "br", "input", "meta", "link", "hr"].contains(&name) && attribute(rest, "style").is_some_and(|style| style.replace(' ', "").contains("display:none")) {
            Some(closed(rest, name))
        } else {
            None
        };
        match end {
            Some(end) => rest = &rest[end..],
            None => {
                out.push('<');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// Where the element that `html` begins with ends, those of its own kind inside it counted.
fn closed(html: &str, name: &str) -> usize {
    let (open, close) = (format!("<{name}"), format!("</{name}>"));
    let (mut at, mut depth) = (0, 0usize);
    while let Some(next) = html[at..].find('<') {
        at += next;
        if html[at..].starts_with(&close) {
            depth = depth.saturating_sub(1);
            if depth == 0 {
                return at + close.len();
            }
        } else if html[at..].starts_with(&open) && html[at + open.len()..].starts_with([' ', '>', '/']) {
            depth += 1;
        }
        at += 1;
    }
    html.len()
}

/// The value of an attribute in the tag that `html` begins with.
fn attribute(html: &str, name: &str) -> Option<String> {
    let tag = &html[..html.find('>')?];
    let start = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    Some(decode_entities(&tag[start..start + tag[start..].find('"')?]))
}

/// The page a result's link goes to: the address itself, or the one in Google's own link to it.
fn target(href: &str) -> Option<String> {
    let direct = if href.starts_with("/url?") {
        let own = url::Url::parse(&format!("{ORIGIN}{href}")).ok()?;
        own.query_pairs().find(|(key, _)| key == "url" || key == "q").map(|(_, to)| to.into_owned())?
    } else {
        href.to_string()
    };
    direct.starts_with("http").then(|| direct.split("#:~:text=").next().unwrap_or_default().to_string())
}

/// The lines a part of the page says, without its buttons' words.
fn said(html: &str) -> Vec<String> {
    // A part may begin and end inside a tag.
    let html = if html.find('>').is_some_and(|end| html.find('<').is_none_or(|start| end < start)) { &html[html.find('>').map_or(0, |end| end + 1)..] } else { html };
    let html = html.rfind('<').filter(|start| !html[*start..].contains('>')).map_or(html, |start| &html[..start]);
    let text = html_text(html).replace("[Highlight start]", "").replace("[Highlight end]", "").replace('\u{2060}', "").replace("&deg;", "°");
    text.lines().map(|line| line.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|line| !line.is_empty() && !BUTTONS.contains(&line.as_str())).collect()
}

/// The web results: each a link that holds a heading, the site's name and way under it, and the words of the page after it.
fn results(page: &str, today: Date) -> Vec<Value> {
    let start = page.find("id=\"rso\"").unwrap_or(0);
    let end = ["id=\"botstuff\"", "id=\"bottomads\""].iter().filter_map(|mark| page[start..].find(mark)).min().map_or(page.len(), |at| start + at);
    let list = &page[start..end];
    // Where each result's link begins, its heading, and where the link ends. A heading outside of a link is a part of the page's own.
    let links: Vec<(usize, usize, usize)> = list
        .match_indices("<h3")
        .filter_map(|(heading, _)| {
            let link = list[..heading].rfind("<a ")?;
            let closed = list[link..heading].contains("</a>");
            (!closed).then(|| (link, heading, list[heading..].find("</a>").map_or(list.len(), |end| heading + end)))
        })
        .collect();
    let mut found = Vec::new();
    for (index, (link, heading, ends)) in links.iter().copied().enumerate() {
        let Some(url) = attribute(&list[link..], "href").and_then(|href| target(&href)) else { continue };
        let before = &list[links.get(index.wrapping_sub(1)).map_or(0, |(_, _, ends)| *ends)..link];
        if before.contains("data-text-ad") {
            continue;
        }
        let title_end = list[heading..].find("</h3>").map_or(ends, |end| heading + end);
        let about = said(&list[title_end..ends]);
        let rest = &list[ends..links.get(index + 1).map_or(list.len(), |(next, _, _)| *next)];
        // Google marks the words of the page; without its mark they are what is not the site's name and way said again.
        let mut words = match rest.find("data-sncf=\"1\"") {
            Some(at) => said(&rest[at..]),
            None => said(rest).into_iter().filter(|line| !about.contains(line)).collect(),
        };
        words.retain(|line| !line.starts_with("Missing:") && !line.starts_with("Show results with"));
        // The words end at Google's link to more of them.
        let words = words.join(" ");
        let (date, snippet) = dated(words.split("Read more").next().unwrap_or_default().trim(), today);
        let mut result = json!({"title": said(&list[heading..title_end]).join(" "), "url": url, "site": about.first(), "snippet": snippet});
        if let Some(date) = date {
            result["date"] = json!(date);
        }
        found.push(result);
    }
    found
}

/// The news: each its paper, headline, first words and time, which the page holds to the second.
fn news(page: &str) -> Vec<Value> {
    const MARK: &str = "data-news-doc-id=";
    let starts: Vec<usize> = page.match_indices(MARK).map(|(at, _)| at).collect();
    let item = |at: usize, end: usize| -> Option<Value> {
        let part = &page[at..end];
        let link = part.find("<a ")?;
        let url = target(&attribute(&part[link..], "href")?)?;
        let heading = part.find("role=\"heading\"")?;
        let headline = heading + part[heading..].find('>')? + 1;
        let headline_end = headline + part[headline..].find("</div>")?;
        let before = part[..heading].rfind('<')?;
        let time = part.find("data-ts=\"");
        let last = time.map_or(part.len(), |time| part[..time].rfind('<').unwrap_or(time));
        let mut result = json!({
            "title": said(&part[headline..headline_end]).join(" "),
            "url": url,
            "site": said(&part[link..before]).last(),
            "snippet": said(&part[headline_end..last.max(headline_end)]).join(" "),
        });
        let seconds = time.and_then(|time| part[time + 9..].split('"').next()?.parse::<i64>().ok());
        if let Some(when) = seconds.and_then(|seconds| OffsetDateTime::from_unix_timestamp(seconds).ok()).and_then(|when| when.format(&Rfc3339).ok()) {
            result["date"] = json!(when);
        }
        Some(result)
    };
    starts.iter().enumerate().filter_map(|(index, at)| item(*at, starts.get(index + 1).copied().unwrap_or(page.len()))).collect()
}

/// The day a result's words begin with ("Nov 10, 2025 — …", "6 days ago — …"), and the words after it.
fn dated(words: &str, today: Date) -> (Option<String>, String) {
    let Some((day, rest)) = words.split_once(" — ") else { return (None, words.to_string()) };
    let parts: Vec<&str> = day.split([' ', ',']).filter(|part| !part.is_empty()).collect();
    let day = match parts.as_slice() {
        [month, day, year] if year.len() == 4 && month_of(month).is_some() => month_of(month).and_then(|month| Date::from_calendar_date(year.parse().ok()?, month, day.parse().ok()?).ok()),
        [day, month, year] if year.len() == 4 && month_of(month).is_some() => month_of(month).and_then(|month| Date::from_calendar_date(year.parse().ok()?, month, day.parse().ok()?).ok()),
        [count, unit, "ago"] => count.parse::<i64>().ok().and_then(|count| match unit.trim_end_matches('s') {
            "day" => today.checked_sub(Duration::days(count)),
            "hour" | "minute" | "min" => Some(today),
            _ => None,
        }),
        _ => None,
    };
    match day {
        Some(day) => (Some(format!("{:04}-{:02}-{:02}", day.year(), u8::from(day.month()), day.day())), rest.to_string()),
        // "2 months ago" is no day: it stays as Google says it.
        None if parts.last() == Some(&"ago") && parts.len() == 3 => (Some(parts.join(" ")), rest.to_string()),
        None => (None, words.to_string()),
    }
}

fn month_of(name: &str) -> Option<Month> {
    let names = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let at = names.iter().position(|known| name.to_ascii_lowercase().starts_with(known))?;
    Month::try_from(at as u8 + 1).ok()
}

/// What Google's full page says above its first result: a sentence once, and short words and figures, which belong together and may
/// well come twice (the high of two days), side by side.
fn above(page: &str) -> Option<String> {
    let page = visible(page);
    let list = page.find("id=\"rso\"")?;
    let start = page.find("id=\"Odp5De\"").or_else(|| page.find("id=\"center_col\"")).filter(|start| *start < list).unwrap_or(list);
    let end = page[list..].find("<h3").map_or(page.len(), |at| list + at);
    let mut lines: Vec<String> = Vec::new();
    for line in said(&page[start..end]) {
        if line == "People also ask" {
            break;
        }
        // The hours under a chart say nothing without it.
        if line.strip_suffix(" AM").or(line.strip_suffix(" PM")).is_some_and(|hour| hour.parse::<u8>().is_ok()) {
            continue;
        }
        let short = |line: &str| line.chars().count() < 14;
        if short(&line) && lines.last().is_some_and(|last| last.split(" · ").all(short)) {
            let last = lines.last_mut().expect("a line before this one");
            last.push_str(&format!(" · {line}"));
        } else if short(&line) || !lines.contains(&line) {
            lines.push(line);
        }
    }
    let text: String = lines.join("\n").chars().take(ANSWER).collect();
    (text.len() > 20).then_some(text)
}

#[cfg(test)]
mod tests;
