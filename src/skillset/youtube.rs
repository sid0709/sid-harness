//! youtube (`youtube`): YouTube's search, a video's details, its transcript and its comments, as YouTube's own web pages get
//! them, with the person's YouTube session and no tab: the search and watch pages' data, and the web app's own calls
//! (`/youtubei/v1/next` for comments, `/youtubei/v1/get_transcript` for a transcript) with the context its pages give. The
//! skill asks as YouTube's web app does and nothing else: what YouTube keeps to its own player stays there, and the skill
//! says so.

mod parse;

use serde_json::{Value, json};

use super::text::{encode, json_after, number_arg, text_arg};
use super::{App, Category, Ctx, Function, Group, SiteSkill};

pub(super) static SKILL: SiteSkill = SiteSkill {
    name: "youtube",
    global: "youtube",
    sites: &["https://www.youtube.com"],
    pages: &["www.youtube.com", "youtube.com", "m.youtube.com", "youtu.be"],
    sign_in: "https://accounts.google.com/ServiceLogin?service=youtube",
    changes: None,
    functions: &[
        Function { name: "search", run: search },
        Function { name: "getMetadata", run: get_metadata },
        Function { name: "listTranscriptLanguages", run: list_transcript_languages },
        Function { name: "getTranscript", run: get_transcript },
        Function { name: "getComments", run: get_comments },
    ],
    prelude: "",
    app: Some(App {
        title: "YouTube",
        summary: "Search videos, and read their transcripts and comments.",
        group: Group::Google,
        category: Category::Google,
        icon: "https://www.youtube.com/",
        signed_in: &[("https://www.youtube.com/", "SAPISID"), ("https://www.youtube.com/", "__Secure-1PSID"), ("https://www.youtube.com/", "LOGIN_INFO")],
        account: None,
    }),
};

const SITE: &str = "https://www.youtube.com";
/// The web app's version, when no page of YouTube's has said its own yet.
const WEB_VERSION: &str = "2.20261214.00.00";

/// A video's id from an id or any of YouTube's addresses for it (watch, youtu.be, shorts, live, embed).
pub(super) fn video_id(given: &str) -> Result<String, String> {
    let given = given.trim();
    let valid = |id: &str| id.len() == 11 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if valid(given) {
        return Ok(given.to_string());
    }
    if let Ok(url) = url::Url::parse(given) {
        if let Some((_, v)) = url.query_pairs().find(|(key, _)| key == "v")
            && valid(&v)
        {
            return Ok(v.into_owned());
        }
        let segments: Vec<&str> = url.path_segments().map(|s| s.filter(|part| !part.is_empty()).collect()).unwrap_or_default();
        let candidate = match (url.host_str().unwrap_or_default(), segments.as_slice()) {
            (host, [id, ..]) if host.ends_with("youtu.be") => Some(*id),
            (_, ["shorts" | "live" | "embed" | "v", id, ..]) => Some(*id),
            _ => None,
        };
        if let Some(id) = candidate.filter(|id| valid(id)) {
            return Ok(id.to_string());
        }
    }
    Err(format!("{given:?} is not a YouTube video's id or address"))
}

/// The options of a call: the language and region YouTube is asked in.
fn locale(opts: Option<&Value>) -> (String, String) {
    let field = |name: &str, default: &str| opts.and_then(|opts| opts.get(name)).and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| default.to_string());
    (field("lang", "en"), field("region", "US"))
}

/// A page of YouTube's, with the data it sets in its scripts.
struct Page {
    data: Value,
    player: Value,
    version: String,
}

fn page(ctx: &mut Ctx<'_>, url: &str) -> Result<Page, String> {
    let reply = ctx.get(url)?.expect_ok("YouTube's page")?;
    let data = json_after(&reply.text, "var ytInitialData = ").or_else(|| json_after(&reply.text, "window[\"ytInitialData\"] = ")).unwrap_or(Value::Null);
    let player = json_after(&reply.text, "var ytInitialPlayerResponse = ").unwrap_or(Value::Null);
    let version = reply
        .text
        .split("\"INNERTUBE_CLIENT_VERSION\":\"")
        .nth(1)
        .and_then(|rest| rest.split('"').next())
        .filter(|version| !version.is_empty() && version.len() < 40)
        .unwrap_or(WEB_VERSION)
        .to_string();
    if data.is_null() && player.is_null() {
        return Err("YouTube's page held none of its data: it may have asked for a sign-in or a check. Open the page in a tab instead.".into());
    }
    Ok(Page { data, player, version })
}

fn watch(ctx: &mut Ctx<'_>, id: &str, lang: &str, region: &str) -> Result<Page, String> {
    page(ctx, &format!("{SITE}/watch?v={id}&hl={}&gl={}", encode(lang), encode(region)))
}

/// A call of YouTube's web app (`/youtubei/v1/<name>`), with the context its pages give.
fn innertube(ctx: &mut Ctx<'_>, name: &str, version: &str, lang: &str, region: &str, mut body: Value) -> Result<Value, String> {
    body["context"] = json!({"client": {"clientName": "WEB", "clientVersion": version, "hl": lang, "gl": region}});
    let headers = [("Content-Type", "application/json"), ("X-Youtube-Client-Name", "1"), ("X-Youtube-Client-Version", version)];
    let reply = ctx.request("POST", &format!("{SITE}/youtubei/v1/{name}?prettyPrint=false"), &headers, body.to_string())?;
    reply.expect_ok(&format!("YouTube's {name}"))?.json()
}

/// `youtube.search(query, {limit, lang, region})`: the videos YouTube's search page shows, as far as `limit` (10).
fn search(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let query = text_arg(args.first(), "the query")?;
    let limit = number_arg(args.get(1).and_then(|opts| opts.get("limit")), "limit", 10)? as usize;
    let (lang, region) = locale(args.get(1));
    // `sp=EgIQAQ%3D%3D` is the page's own filter for videos.
    let url = format!("{SITE}/results?search_query={}&sp=EgIQAQ%253D%253D&hl={}&gl={}", encode(query), encode(&lang), encode(&region));
    let found = page(ctx, &url)?;
    let mut videos = parse::videos(&found.data);
    videos.truncate(limit);
    Ok(Value::Array(videos))
}

/// `youtube.getMetadata(videoIdOrUrl, {lang, region})`: what YouTube's watch page says of a video.
fn get_metadata(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let id = video_id(text_arg(args.first(), "the video")?)?;
    let (lang, region) = locale(args.get(1));
    let watched = watch(ctx, &id, &lang, &region)?;
    parse::metadata(&id, &watched.player)
}

/// `youtube.listTranscriptLanguages(videoIdOrUrl)`: the caption tracks YouTube lists for a video.
fn list_transcript_languages(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let id = video_id(text_arg(args.first(), "the video")?)?;
    let watched = watch(ctx, &id, "en", "US")?;
    Ok(Value::Array(parse::tracks(&watched.player).into_iter().map(|track| track.listed()).collect()))
}

/// `youtube.getTranscript(videoIdOrUrl, {lang, kind, includeTimestamp})`: the transcript as YouTube's watch page shows it
/// ("Show transcript"), as sentences, or a line for each part with its times.
fn get_transcript(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let id = video_id(text_arg(args.first(), "the video")?)?;
    let opts = args.get(1);
    let want_lang = opts.and_then(|opts| opts.get("lang")).and_then(Value::as_str).map(str::to_string);
    let want_kind = opts.and_then(|opts| opts.get("kind")).and_then(Value::as_str).map(str::to_string);
    let timestamps = opts.and_then(|opts| opts.get("includeTimestamp")).and_then(Value::as_bool).unwrap_or(false);
    let watched = watch(ctx, &id, "en", "US")?;
    let tracks = parse::tracks(&watched.player);
    if tracks.is_empty() {
        return Err("YouTube lists no transcript for this video.".into());
    }
    let track = parse::choose_track(&tracks, want_lang.as_deref(), want_kind.as_deref())?;
    let mut segments = Vec::new();
    let mut refused = String::new();
    if let Some(params) = parse::transcript_params(&watched.data) {
        let asked = innertube(ctx, "get_transcript", &watched.version, "en", "US", json!({"params": params}));
        match asked {
            Ok(answer) => {
                let (found, languages) = parse::transcript(&answer);
                segments = found;
                // The panel shows its default language: another is asked for through its menu, as the page does.
                if let Some(other) = languages.iter().find(|language| !language.selected && language.title == track.name)
                    && let Ok(answer) = innertube(ctx, "get_transcript", &watched.version, "en", "US", json!({"params": other.params}))
                {
                    segments = parse::transcript(&answer).0;
                }
            }
            Err(error) => refused = error,
        }
    }
    if segments.is_empty() {
        let reply = ctx.get(&format!("{}&fmt=json3", track.url))?;
        if reply.ok() && !reply.text.trim().is_empty() {
            segments = parse::timed_text(&reply.json()?);
        }
    }
    let readable: Vec<&parse::Segment> = segments.iter().filter(|segment| segment.text.chars().any(char::is_alphanumeric)).collect();
    if readable.is_empty() {
        let why = if refused.is_empty() { String::new() } else { format!(" ({refused})") };
        return Err(format!(
            "YouTube did not give the {} transcript outside its own player{why}. Open the video in a tab and read it with \"Show transcript\" (the youtube skill says how).",
            track.name
        ));
    }
    Ok(Value::String(if timestamps { parse::timed_lines(&readable) } else { parse::sentences(&readable) }))
}

/// `youtube.getComments(videoIdOrUrl, {limit, continuation, lang, region})`: the top comments, as the watch page loads them.
fn get_comments(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let id = video_id(text_arg(args.first(), "the video")?)?;
    let opts = args.get(1);
    let limit = number_arg(opts.and_then(|opts| opts.get("limit")), "limit", 20)? as usize;
    let (lang, region) = locale(opts);
    let given = opts.and_then(|opts| opts.get("continuation")).and_then(Value::as_str).map(str::to_string);
    let (mut token, version) = match given {
        Some(token) => (token, WEB_VERSION.to_string()),
        None => {
            let watched = watch(ctx, &id, &lang, &region)?;
            let token = parse::comments_token(&watched.data).ok_or("YouTube shows no comments for this video (they may be turned off).")?;
            (token, watched.version)
        }
    };
    let mut comments = Vec::new();
    let mut next = None;
    for _ in 0..5 {
        let answer = innertube(ctx, "next", &version, &lang, &region, json!({"continuation": token}))?;
        let (found, more) = parse::comments(&answer, &id);
        comments.extend(found);
        next = more;
        match &next {
            Some(more) if comments.len() < limit => token = more.clone(),
            _ => break,
        }
    }
    let has_more = next.is_some() || comments.len() > limit;
    comments.truncate(limit);
    Ok(json!({"videoId": id, "comments": comments, "hasMore": has_more, "continuation": next}))
}

#[cfg(test)]
mod tests;
