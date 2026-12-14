//! What X's web API answers, read into the skill's shapes: a user, a post (its words whole, its counts, its media, the post it
//! quotes), a timeline's posts and the cursor to the next page, a direct message, a notification. X answers the same thing in
//! more than one shape (a user's names under `core` or `legacy`, a post wrapped in its visibility): each is read.

use serde_json::{Value, json};

fn text(value: &Value, pointers: &[&str]) -> String {
    pointers.iter().find_map(|pointer| value.pointer(pointer).and_then(Value::as_str)).unwrap_or_default().to_string()
}

fn count(value: &Value, pointers: &[&str]) -> u64 {
    pointers.iter().find_map(|pointer| value.pointer(pointer).and_then(|n| n.as_u64().or_else(|| n.as_str().and_then(|s| s.parse().ok())))).unwrap_or(0)
}

/// X's time (`Wed Oct 10 20:19:24 +0000 2018`) as ISO 8601; as given when it is not in that shape.
pub(super) fn when(given: &str) -> String {
    let parts: Vec<&str> = given.split_whitespace().collect();
    let months = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    match parts.as_slice() {
        [_, month, day, time, offset, year] if offset.len() == 5 => {
            let Some(at) = months.iter().position(|known| known == month) else { return given.to_string() };
            let zone = if *offset == "+0000" { "Z".to_string() } else { format!("{}:{}", &offset[..3], &offset[3..]) };
            format!("{year}-{:02}-{:02}T{time}{zone}", at + 1, day.parse::<u32>().unwrap_or(0))
        }
        _ => given.to_string(),
    }
}

/// A user, from a `user_results.result` or a REST user.
pub(super) fn user(result: &Value) -> Value {
    json!({
        "id": text(result, &["/rest_id", "/id_str"]),
        "screenName": text(result, &["/core/screen_name", "/legacy/screen_name", "/screen_name"]),
        "name": text(result, &["/core/name", "/legacy/name", "/name"]),
        "description": text(result, &["/legacy/description", "/profile_bio/description", "/description"]),
        "followersCount": count(result, &["/legacy/followers_count", "/followers_count"]),
        "followingCount": count(result, &["/legacy/friends_count", "/friends_count"]),
        "tweetCount": count(result, &["/legacy/statuses_count", "/statuses_count"]),
        "profileImageUrl": text(result, &["/avatar/image_url", "/legacy/profile_image_url_https", "/profile_image_url_https"]),
        "isBlueVerified": result.get("is_blue_verified").and_then(Value::as_bool).unwrap_or(false),
    })
}

fn media(legacy: &Value) -> Vec<Value> {
    let listed = legacy.pointer("/extended_entities/media").or_else(|| legacy.pointer("/entities/media"));
    listed
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|item| {
            let best_video = item.pointer("/video_info/variants").and_then(Value::as_array).and_then(|variants| {
                variants.iter().filter(|v| v.get("content_type").and_then(Value::as_str) == Some("video/mp4")).max_by_key(|v| v.get("bitrate").and_then(Value::as_u64).unwrap_or(0)).and_then(|v| v.get("url")).and_then(Value::as_str)
            });
            json!({
                "type": text(item, &["/type"]),
                "url": best_video.map(str::to_string).unwrap_or_else(|| text(item, &["/media_url_https"])),
                "width": count(item, &["/original_info/width"]),
                "height": count(item, &["/original_info/height"]),
            })
        })
        .collect()
}

/// A post, from a `tweet_results.result` (a post wrapped in its visibility, too); none for a post X withholds.
pub(super) fn tweet(result: &Value) -> Option<Value> {
    let result = if result.get("__typename").and_then(Value::as_str) == Some("TweetWithVisibilityResults") { result.get("tweet")? } else { result };
    let legacy = result.get("legacy")?;
    let author = result.pointer("/core/user_results/result").map(user).unwrap_or(Value::Null);
    let words = text(result, &["/note_tweet/note_tweet_results/result/text"]);
    let mut entry = json!({
        "id": text(result, &["/rest_id"]),
        "text": if words.is_empty() { text(legacy, &["/full_text"]) } else { words },
        "author": author,
        "createdAt": when(&text(legacy, &["/created_at"])),
        "likes": count(legacy, &["/favorite_count"]),
        "retweets": count(legacy, &["/retweet_count"]),
        "replies": count(legacy, &["/reply_count"]),
        "bookmarks": count(legacy, &["/bookmark_count"]),
        "views": count(result, &["/views/count"]),
        "media": media(legacy),
    });
    if entry["id"] == "" {
        entry["id"] = json!(text(legacy, &["/id_str"]));
    }
    let reply_to = text(legacy, &["/in_reply_to_status_id_str"]);
    if !reply_to.is_empty() {
        entry["inReplyToId"] = json!(reply_to);
    }
    if let Some(quoted) = result.pointer("/quoted_status_result/result").and_then(tweet) {
        entry["quotedTweet"] = quoted;
    }
    Some(entry)
}

/// The posts of a timeline's instructions, in order, each once, and the cursor of the page after it.
pub(super) fn timeline(instructions: &Value) -> Value {
    let mut tweets: Vec<Value> = Vec::new();
    let mut users: Vec<Value> = Vec::new();
    let mut next = None;
    let mut entries: Vec<&Value> = Vec::new();
    for instruction in instructions.as_array().into_iter().flatten() {
        if let Some(listed) = instruction.get("entries").and_then(Value::as_array) {
            entries.extend(listed);
        }
        if let Some(entry) = instruction.get("entry") {
            entries.push(entry);
        }
    }
    let mut take = |content: &Value| {
        if let Some(result) = content.pointer("/itemContent/tweet_results/result").or_else(|| content.pointer("/item/itemContent/tweet_results/result")) {
            if let Some(post) = tweet(result).filter(|post| !tweets.iter().any(|known| known["id"] == post["id"])) {
                tweets.push(post);
            }
        }
        if let Some(result) = content.pointer("/itemContent/user_results/result").or_else(|| content.pointer("/item/itemContent/user_results/result")) {
            users.push(user(result));
        }
    };
    for entry in entries {
        let content = &entry["content"];
        if content.get("cursorType").and_then(Value::as_str) == Some("Bottom") {
            next = content.get("value").and_then(Value::as_str).map(str::to_string);
        }
        take(content);
        for item in content.get("items").and_then(Value::as_array).into_iter().flatten() {
            take(item);
        }
    }
    let mut page = json!({"tweets": tweets});
    if !users.is_empty() {
        page["users"] = json!(users);
    }
    if let Some(next) = next {
        page["nextCursor"] = json!(next);
    }
    page
}

/// A direct message.
pub(super) fn message(data: &Value) -> Value {
    let mut entry = json!({
        "id": text(data, &["/id"]),
        "text": text(data, &["/text"]),
        "senderId": text(data, &["/sender_id"]),
        "recipientId": text(data, &["/recipient_id"]),
        "createdAt": data.get("time").and_then(Value::as_str).and_then(|ms| ms.parse::<i64>().ok()).map(iso_of_ms).unwrap_or_default(),
    });
    if let Some(media) = data.pointer("/attachment/photo/media_url_https").and_then(Value::as_str) {
        entry["mediaUrl"] = json!(media);
    }
    entry
}

/// Milliseconds since 1970 as ISO 8601 in UTC.
pub(super) fn iso_of_ms(ms: i64) -> String {
    time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(ms) * 1_000_000)
        .ok()
        .and_then(|at| at.format(&time::format_description::well_known::Rfc3339).ok())
        .unwrap_or_default()
}

/// The conversations of the inbox, each with its last message.
pub(super) fn inbox(state: &Value) -> Value {
    let mut last: std::collections::HashMap<String, Value> = std::collections::HashMap::new();
    for entry in state.get("entries").and_then(Value::as_array).into_iter().flatten() {
        if let Some(data) = entry.pointer("/message/message_data") {
            let conversation = text(entry, &["/message/conversation_id"]);
            last.entry(conversation).or_insert_with(|| message(data));
        }
    }
    let conversations: Vec<Value> = state
        .get("conversations")
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|all| all.values())
        .map(|conversation| {
            let id = text(conversation, &["/conversation_id"]);
            let participants: Vec<String> = conversation.get("participants").and_then(Value::as_array).into_iter().flatten().filter_map(|p| p.get("user_id").and_then(Value::as_str).map(str::to_string)).collect();
            let mut entry = json!({"conversationId": id, "participants": participants});
            if let Some(message) = last.get(&id) {
                entry["lastMessage"] = message.clone();
            }
            entry
        })
        .collect();
    json!({"conversations": conversations})
}
