//! What YouTube's pages and its web app's answers hold, read into the skill's shapes: videos, a video's details, its caption
//! tracks and transcript, and its comments. YouTube draws the same thing in more than one shape (a video as a renderer or a
//! view model, a comment as a renderer or an entity): each is read.

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use serde_json::{Value, json};

pub(super) use crate::skillset::text::every;

/// The words of a YouTube text: `{simpleText}`, `{runs: [{text}]}` or `{content}`.
pub(super) fn words(value: &Value) -> String {
    if let Some(text) = value.get("simpleText").and_then(Value::as_str) {
        return text.to_string();
    }
    if let Some(text) = value.get("content").and_then(Value::as_str) {
        return text.to_string();
    }
    value.get("runs").and_then(Value::as_array).map(|runs| runs.iter().filter_map(|run| run.get("text").and_then(Value::as_str)).collect::<String>()).unwrap_or_default()
}

fn last_thumbnail(value: &Value) -> Option<String> {
    value.pointer("/thumbnail/thumbnails").and_then(Value::as_array).and_then(|all| all.last()).and_then(|t| t.get("url")).and_then(Value::as_str).map(str::to_string)
}

fn watch_url(id: &str) -> String {
    format!("https://www.youtube.com/watch?v={id}")
}

/// The videos a search page shows, in its order, each once.
pub(super) fn videos(data: &Value) -> Vec<Value> {
    let mut found: Vec<Value> = Vec::new();
    let mut seen = Vec::new();
    let mut renderers = Vec::new();
    every(data, "videoRenderer", &mut renderers);
    for video in renderers {
        let Some(id) = video.get("videoId").and_then(Value::as_str) else { continue };
        if seen.contains(&id.to_string()) {
            continue;
        }
        seen.push(id.to_string());
        let mut entry = json!({"videoId": id, "url": watch_url(id), "title": words(&video["title"])});
        let channel = words(&video["ownerText"]);
        if !channel.is_empty() {
            entry["channelName"] = json!(channel);
        }
        if let Some(thumbnail) = last_thumbnail(video) {
            entry["thumbnailUrl"] = json!(thumbnail);
        }
        for (field, key) in [("lengthText", "duration"), ("viewCountText", "views"), ("publishedTimeText", "published")] {
            let text = words(&video[field]);
            if !text.is_empty() {
                entry[key] = json!(text);
            }
        }
        found.push(entry);
    }
    let mut lockups = Vec::new();
    every(data, "lockupViewModel", &mut lockups);
    for lockup in lockups {
        let Some(id) = lockup.get("contentId").and_then(Value::as_str) else { continue };
        if lockup.get("contentType").and_then(Value::as_str).is_some_and(|kind| kind != "LOCKUP_CONTENT_TYPE_VIDEO") || seen.contains(&id.to_string()) {
            continue;
        }
        seen.push(id.to_string());
        let title = lockup.pointer("/metadata/lockupMetadataViewModel/title/content").and_then(Value::as_str).unwrap_or_default();
        found.push(json!({"videoId": id, "url": watch_url(id), "title": title}));
    }
    found
}

/// What the watch page's player data says of a video.
pub(super) fn metadata(id: &str, player: &Value) -> Result<Value, String> {
    let details = player.get("videoDetails").ok_or_else(|| {
        let status = player.pointer("/playabilityStatus/reason").and_then(Value::as_str).unwrap_or("it gave no details");
        format!("YouTube gave nothing of video {id}: {status}")
    })?;
    let text = |key: &str| details.get(key).and_then(Value::as_str).map(str::to_string);
    let mut entry = json!({"videoId": id, "url": watch_url(id), "title": text("title").unwrap_or_default()});
    if let Some(channel) = text("author") {
        entry["channelName"] = json!(channel);
    }
    if let Some(thumbnail) = last_thumbnail(details) {
        entry["thumbnailUrl"] = json!(thumbnail);
    }
    if let Some(seconds) = text("lengthSeconds").and_then(|n| n.parse::<u64>().ok()) {
        entry["durationSeconds"] = json!(seconds);
    }
    if let Some(views) = text("viewCount").and_then(|n| n.parse::<u64>().ok()) {
        entry["viewCount"] = json!(views);
    }
    if let Some(description) = text("shortDescription") {
        entry["description"] = json!(description);
    }
    let micro = player.pointer("/microformat/playerMicroformatRenderer");
    if let Some(date) = micro.and_then(|m| m.get("publishDate").or_else(|| m.get("uploadDate"))).and_then(Value::as_str) {
        entry["publishDate"] = json!(date.get(..10).unwrap_or(date));
    }
    if let Some(live) = details.get("isLiveContent").and_then(Value::as_bool) {
        entry["isLiveContent"] = json!(live);
    }
    Ok(entry)
}

/// A caption track the player lists.
pub(super) struct Track {
    /// What YouTube's own pages call the track by: `.en`, or `a.en` for an automatic one.
    pub(super) id: String,
    pub(super) code: String,
    pub(super) name: String,
    pub(super) asr: bool,
    /// The one YouTube shows when none was chosen.
    pub(super) default: bool,
    pub(super) url: String,
}

impl Track {
    pub(super) fn listed(&self) -> Value {
        json!({"languageCode": self.code, "name": self.name, "kind": if self.asr { "asr" } else { "manual" }})
    }
}

pub(super) fn tracks(player: &Value) -> Vec<Track> {
    let listed = &player["captions"]["playerCaptionsTracklistRenderer"];
    let sound = listed["defaultAudioTrackIndex"].as_u64().unwrap_or(0) as usize;
    let default = listed["audioTracks"][sound]["defaultCaptionTrackIndex"].as_u64().map(|at| at as usize);
    player
        .pointer("/captions/playerCaptionsTracklistRenderer/captionTracks")
        .and_then(Value::as_array)
        .map(|tracks| {
            tracks
                .iter()
                .enumerate()
                .filter_map(|(at, track)| {
                    let code = track.get("languageCode")?.as_str()?;
                    let asr = track.get("kind").and_then(Value::as_str) == Some("asr");
                    Some(Track {
                        id: track.get("vssId").and_then(Value::as_str).map_or_else(|| format!("{}.{code}", if asr { "a" } else { "" }), str::to_string),
                        code: code.to_string(),
                        name: words(&track["name"]),
                        asr,
                        default: default == Some(at),
                        url: track.get("baseUrl")?.as_str()?.to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The track asked for: by language and kind, a manual one before the automatic one. With several, the one in the language the
/// video is spoken in comes first, then YouTube's own choice: YouTube lists them by the alphabet, and the first is often a
/// translation.
pub(super) fn choose_track<'t>(tracks: &'t [Track], lang: Option<&str>, kind: Option<&str>) -> Result<&'t Track, String> {
    let fits = |track: &&Track| {
        lang.is_none_or(|lang| track.code.eq_ignore_ascii_case(lang) || track.code.split('-').next().is_some_and(|base| base.eq_ignore_ascii_case(lang)))
            && kind.is_none_or(|kind| (kind == "asr") == track.asr)
    };
    let base = |track: &Track| track.code.split('-').next().unwrap_or_default().to_lowercase();
    // The automatic track is what is said, written down.
    let spoken = tracks.iter().find(|track| track.asr).map(base);
    let mut fitting: Vec<&Track> = tracks.iter().filter(fits).collect();
    fitting.sort_by_key(|track| (track.asr, spoken != Some(base(track)), !track.default));
    fitting.first().copied().ok_or_else(|| {
        let listed: Vec<String> = tracks.iter().map(|track| format!("{} ({}{})", track.name, track.code, if track.asr { ", automatic" } else { "" })).collect();
        format!("There is no such transcript; YouTube lists: {}", listed.join(", "))
    })
}

/// The panel YouTube's watch page shows a transcript in.
pub(super) const PANEL: &str = "PAmodern_transcript_view";

/// What that panel is asked for with: the params the watch page gives its "Show transcript" button, or, with none there, the
/// same made for the video (a message holding its id and the view).
pub(super) fn panel_params(data: &Value, id: &str) -> String {
    let mut shows = Vec::new();
    every(data, "showEngagementPanelEndpoint", &mut shows);
    shows
        .into_iter()
        .filter(|show| show.pointer("/identifier/tag").and_then(Value::as_str) == Some(PANEL))
        .find_map(|show| show.pointer("/globalConfiguration/params").and_then(Value::as_str).map(str::to_string))
        .unwrap_or_else(|| {
            let mut message = vec![0xaa, 0x09, id.len() as u8 + 4, 0x0a, id.len() as u8];
            message.extend_from_slice(id.as_bytes());
            message.extend_from_slice(&[0x18, 0x04]);
            BASE64.encode(message)
        })
}

/// A part of a transcript, with its times.
pub(super) struct Segment {
    pub(super) start_ms: u64,
    pub(super) end_ms: u64,
    pub(super) text: String,
}

/// The parts of the transcript the panel shows. Each says when it begins, and lasts until the next one; the last until the
/// video's end.
pub(super) fn transcript(answer: &Value, video_ms: u64) -> Vec<Segment> {
    let mut items = Vec::new();
    every(answer, "timelineItemViewModel", &mut items);
    let mut parts: Vec<Segment> = items
        .into_iter()
        .filter_map(|item| {
            let start = seconds(item.get("timestamp")?.as_str()?)? * 1000;
            let mut held = Vec::new();
            every(item, "transcriptSegmentViewModel", &mut held);
            let text = held.iter().map(|part| words(part)).filter(|text| !text.is_empty()).collect::<Vec<_>>().join(" ");
            Some(Segment { start_ms: start, end_ms: start, text: text.split_whitespace().collect::<Vec<_>>().join(" ") })
        })
        .collect();
    let ends: Vec<u64> = parts.iter().skip(1).map(|part| part.start_ms).chain([video_ms]).collect();
    for (part, end) in parts.iter_mut().zip(ends) {
        part.end_ms = end.max(part.start_ms);
    }
    parts
}

/// The seconds of a time as YouTube writes it: `4:05`, `1:02:03`.
fn seconds(clock: &str) -> Option<u64> {
    clock.trim().split(':').try_fold(0, |sum, part| Some(sum * 60 + part.parse::<u64>().ok()?))
}

/// The parts of a caption track in YouTube's `json3` form.
pub(super) fn timed_text(answer: &Value) -> Vec<Segment> {
    answer
        .get("events")
        .and_then(Value::as_array)
        .map(|events| {
            events
                .iter()
                .filter_map(|event| {
                    let text: String = event.get("segs")?.as_array()?.iter().filter_map(|seg| seg.get("utf8").and_then(Value::as_str)).collect();
                    let start = event.get("tStartMs").and_then(Value::as_u64).unwrap_or(0);
                    let length = event.get("dDurationMs").and_then(Value::as_u64).unwrap_or(0);
                    Some(Segment { start_ms: start, end_ms: start + length, text: text.replace('\n', " ") })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn clock(ms: u64) -> String {
    let seconds = ms / 1000;
    if seconds >= 3600 {
        format!("{}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60)
    } else {
        format!("{:02}:{:02}", seconds / 60, seconds % 60)
    }
}

/// A line for each part: `[00:00 - 00:04] words`.
pub(super) fn timed_lines(segments: &[&Segment]) -> String {
    segments.iter().map(|s| format!("[{} - {}] {}", clock(s.start_ms), clock(s.end_ms), s.text.trim())).collect::<Vec<_>>().join("\n")
}

/// The parts as running text, a new line after each sentence's end.
pub(super) fn sentences(segments: &[&Segment]) -> String {
    let joined = segments.iter().map(|s| s.text.trim()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ");
    let mut out = String::with_capacity(joined.len());
    let mut chars = joined.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if matches!(c, '.' | '?' | '!' | '。' | '？' | '！') && chars.peek() == Some(&' ') {
            chars.next();
            out.push('\n');
        }
    }
    out
}

/// The token the watch page gives for loading its comments.
pub(super) fn comments_token(data: &Value) -> Option<String> {
    let mut sections = Vec::new();
    every(data, "itemSectionRenderer", &mut sections);
    sections
        .into_iter()
        .filter(|section| section.get("sectionIdentifier").and_then(Value::as_str) == Some("comment-item-section"))
        .find_map(|section| {
            let mut commands = Vec::new();
            every(section, "continuationCommand", &mut commands);
            commands.into_iter().find_map(|command| command.get("token").and_then(Value::as_str).map(str::to_string))
        })
}

/// The comments of one answer of the web app's `next`, and the token for the ones after them.
pub(super) fn comments(answer: &Value, video: &str) -> (Vec<Value>, Option<String>) {
    let mut entities = std::collections::HashMap::new();
    if let Some(mutations) = answer.pointer("/frameworkUpdates/entityBatchUpdate/mutations").and_then(Value::as_array) {
        for mutation in mutations {
            if let (Some(key), Some(payload)) = (mutation.get("entityKey").and_then(Value::as_str), mutation.pointer("/payload/commentEntityPayload")) {
                entities.insert(key.to_string(), payload);
            }
        }
    }
    let mut items = Vec::new();
    every(answer, "continuationItems", &mut items);
    let mut found = Vec::new();
    let mut next = None;
    for item in items.into_iter().filter_map(Value::as_array).flatten() {
        if let Some(thread) = item.get("commentThreadRenderer") {
            let key = thread.pointer("/commentViewModel/commentViewModel/commentKey").and_then(Value::as_str);
            if let Some(entity) = key.and_then(|key| entities.get(key)) {
                found.push(from_entity(entity, video));
            } else if let Some(old) = thread.pointer("/comment/commentRenderer") {
                found.push(from_renderer(old, video));
            }
        }
        let mut commands = Vec::new();
        if item.get("continuationItemRenderer").is_some() {
            every(item, "continuationCommand", &mut commands);
        }
        if let Some(token) = commands.into_iter().find_map(|command| command.get("token").and_then(Value::as_str)) {
            next = Some(token.to_string());
        }
    }
    (found, next)
}

/// A comment's parts as YouTube gives them, read into the skill's shape.
struct Comment {
    id: Option<String>,
    author: String,
    author_url: Option<String>,
    text: String,
    published: String,
    likes: String,
    replies: String,
}

impl Comment {
    fn json(self, video: &str) -> Value {
        let mut entry = json!({"authorName": self.author, "text": self.text});
        if let Some(id) = self.id {
            entry["url"] = json!(format!("https://www.youtube.com/watch?v={video}&lc={id}"));
        }
        for (key, value) in [("authorUrl", self.author_url.unwrap_or_default()), ("publishedAtText", self.published), ("likeCountText", self.likes), ("replyCountText", self.replies)] {
            if !value.is_empty() {
                entry[key] = json!(value);
            }
        }
        entry
    }
}

fn from_entity(entity: &Value, video: &str) -> Value {
    let text = |pointer: &str| entity.pointer(pointer).and_then(Value::as_str).unwrap_or_default().to_string();
    let author_url = entity.pointer("/author/channelCommand/innertubeCommand/commandMetadata/webCommandMetadata/url").and_then(Value::as_str).map(|path| format!("https://www.youtube.com{path}"));
    let replies = text("/toolbar/replyCount");
    let replies = if replies.is_empty() || replies == "0" { String::new() } else { format!("{replies} replies") };
    Comment {
        id: entity.pointer("/properties/commentId").and_then(Value::as_str).map(str::to_string),
        author: text("/author/displayName"),
        author_url,
        text: text("/properties/content/content"),
        published: text("/properties/publishedTime"),
        likes: text("/toolbar/likeCountNotliked"),
        replies,
    }
    .json(video)
}

fn from_renderer(old: &Value, video: &str) -> Value {
    let author_url = old.pointer("/authorEndpoint/commandMetadata/webCommandMetadata/url").and_then(Value::as_str).map(|path| format!("https://www.youtube.com{path}"));
    let replies = old.get("replyCount").and_then(Value::as_u64).map(|n| format!("{n} replies")).unwrap_or_default();
    Comment {
        id: old.get("commentId").and_then(Value::as_str).map(str::to_string),
        author: words(&old["authorText"]),
        author_url,
        text: words(&old["contentText"]),
        published: words(&old["publishedTimeText"]),
        likes: words(&old["voteCount"]),
        replies,
    }
    .json(video)
}
