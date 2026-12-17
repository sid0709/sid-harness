//! x-twitter (`twitter`): X with the person's own signed-in session and no tab, as X's web app uses its API: the person's
//! profile, users, posts and threads, the Following timeline, search, bookmarks, direct messages and notifications; and, with
//! the person's leave, posting, replying, deleting, liking, reposting, bookmarking, following, blocking, muting and sending a
//! direct message. Every request is made from a page of x.com kept out of sight (`api`); the session's token stays there.

mod api;
mod parse;

use serde_json::{Value, json};

use api::{graphql, rest};
use super::text::{encode, number_arg, text_arg};
use super::{App, Category, Ctx, Function, Group, SiteSkill};

pub(super) static SKILL: SiteSkill = SiteSkill {
    name: "x-twitter",
    global: "twitter",
    sites: &["https://x.com", "https://abs.twimg.com"],
    pages: &["x.com", "twitter.com", "mobile.twitter.com"],
    sign_in: "https://x.com/i/flow/login",
    changes: Some("post, reply, delete posts, like, repost, bookmark, follow, block, mute and send direct messages on X as you"),
    functions: &[
        Function { name: "getMe", run: get_me },
        Function { name: "getUser", run: get_user },
        Function { name: "getTweet", run: get_tweet },
        Function { name: "getTweetThread", run: get_thread },
        Function { name: "getTimeline", run: get_timeline },
        Function { name: "search", run: search },
        Function { name: "getUserTweets", run: get_user_tweets },
        Function { name: "getBookmarks", run: get_bookmarks },
        Function { name: "getDmInbox", run: get_dm_inbox },
        Function { name: "getDmConversation", run: get_dm_conversation },
        Function { name: "getNotifications", run: get_notifications },
        Function { name: "tweet", run: post },
        Function { name: "reply", run: reply },
        Function { name: "deleteTweet", run: delete_tweet },
        Function { name: "like", run: |ctx, args| on_tweet(ctx, args, "FavoriteTweet", "tweet_id") },
        Function { name: "unlike", run: |ctx, args| on_tweet(ctx, args, "UnfavoriteTweet", "tweet_id") },
        Function { name: "retweet", run: |ctx, args| on_tweet(ctx, args, "CreateRetweet", "tweet_id") },
        Function { name: "unretweet", run: |ctx, args| on_tweet(ctx, args, "DeleteRetweet", "source_tweet_id") },
        Function { name: "bookmark", run: |ctx, args| on_tweet(ctx, args, "CreateBookmark", "tweet_id") },
        Function { name: "unbookmark", run: |ctx, args| on_tweet(ctx, args, "DeleteBookmark", "tweet_id") },
        Function { name: "follow", run: |ctx, args| on_user(ctx, args, "friendships/create") },
        Function { name: "unfollow", run: |ctx, args| on_user(ctx, args, "friendships/destroy") },
        Function { name: "block", run: |ctx, args| on_user(ctx, args, "blocks/create") },
        Function { name: "unblock", run: |ctx, args| on_user(ctx, args, "blocks/destroy") },
        Function { name: "mute", run: |ctx, args| on_user(ctx, args, "mutes/users/create") },
        Function { name: "unmute", run: |ctx, args| on_user(ctx, args, "mutes/users/destroy") },
        Function { name: "sendDm", run: send_dm },
    ],
    prelude: "",
    app: Some(App {
        title: "X",
        summary: "Read and post on X.",
        group: Group::SignedIn,
        category: Category::Chat,
        icon: "https://x.com/",
        signed_in: &[("https://x.com/", "auth_token")],
        account: None,
    }),
};

fn id_arg(value: Option<&Value>, name: &str) -> Result<String, String> {
    let id = match value {
        Some(Value::Number(n)) => n.to_string(),
        other => text_arg(other, name)?.trim_start_matches('@').to_string(),
    };
    if id.chars().all(|c| c.is_ascii_digit()) && !id.is_empty() {
        Ok(id)
    } else {
        Err(format!("{name} must be X's number for it (\"1234567890\"), not {id:?}"))
    }
}

fn count_arg(opts: Option<&Value>) -> Result<u64, String> {
    Ok(number_arg(opts.and_then(|opts| opts.get("count")), "count", 20)?.clamp(1, 100))
}

fn cursor_arg(opts: Option<&Value>) -> Option<String> {
    opts.and_then(|opts| opts.get("cursor")).and_then(Value::as_str).map(str::to_string)
}

fn with_cursor(mut variables: Value, opts: Option<&Value>) -> Value {
    if let Some(cursor) = cursor_arg(opts) {
        variables["cursor"] = json!(cursor);
    }
    variables
}

/// `twitter.getMe()`: the person's own profile.
fn get_me(ctx: &mut Ctx<'_>, _args: &[Value]) -> Result<Value, String> {
    let settings = rest(ctx, "GET", "/i/api/1.1/account/settings.json", None)?;
    let handle = settings.get("screen_name").and_then(Value::as_str).ok_or("X did not say whose session this is")?.to_string();
    user_by_name(ctx, &handle)
}

fn user_by_name(ctx: &mut Ctx<'_>, handle: &str) -> Result<Value, String> {
    let data = graphql(ctx, "UserByScreenName", json!({"screen_name": handle, "withSafetyModeUserFields": true}), false)?;
    let result = data.pointer("/user/result").filter(|result| result.get("rest_id").is_some()).ok_or_else(|| format!("X has no user @{handle}"))?;
    Ok(parse::user(result))
}

/// `twitter.getUser(screenName)`: a profile by its handle.
fn get_user(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let handle = text_arg(args.first(), "the handle")?.trim_start_matches('@').to_string();
    user_by_name(ctx, &handle)
}

/// `twitter.getTweet(tweetId)`: one post.
fn get_tweet(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let id = id_arg(args.first(), "the post's id")?;
    let data = graphql(ctx, "TweetResultByRestId", json!({"tweetId": id, "withCommunity": false, "includePromotedContent": false, "withVoice": false}), false)?;
    data.pointer("/tweetResult/result").and_then(parse::tweet).ok_or_else(|| format!("X shows no post {id} (it may be deleted or protected)"))
}

/// `twitter.getTweetThread(tweetId)`: the post and the same author's posts in its thread, as its page shows them.
fn get_thread(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let id = id_arg(args.first(), "the post's id")?;
    let variables = json!({"focalTweetId": id, "with_rux_injections": false, "rankingMode": "Relevance", "includePromotedContent": false, "withCommunity": true, "withQuickPromoteEligibilityTweetFields": true, "withBirdwatchNotes": true, "withVoice": true});
    let data = graphql(ctx, "TweetDetail", variables, false)?;
    let page = parse::timeline(data.pointer("/threaded_conversation_with_injections_v2/instructions").unwrap_or(&Value::Null));
    let all = page["tweets"].as_array().cloned().unwrap_or_default();
    let author = all.iter().find(|post| post["id"] == id.as_str()).map(|post| post["author"]["id"].clone()).ok_or_else(|| format!("X shows no post {id}"))?;
    let thread: Vec<Value> = all.into_iter().filter(|post| post["author"]["id"] == author).collect();
    Ok(json!({"tweets": thread}))
}

/// `twitter.getTimeline({count, cursor})`: the Following timeline, newest first.
fn get_timeline(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let opts = args.first();
    let variables = with_cursor(json!({"count": count_arg(opts)?, "includePromotedContent": false, "latestControlAvailable": true, "requestContext": "launch", "withCommunity": true}), opts);
    let data = graphql(ctx, "HomeLatestTimeline", variables, true)?;
    Ok(parse::timeline(data.pointer("/home/home_timeline_urt/instructions").unwrap_or(&Value::Null)))
}

/// `twitter.search(query, {count, product, cursor})`: posts (or people) X's search finds.
fn search(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let query = text_arg(args.first(), "the query")?;
    let opts = args.get(1);
    let product = opts.and_then(|opts| opts.get("product")).and_then(Value::as_str).unwrap_or("Latest");
    if !["Latest", "Top", "People", "Photos", "Videos", "Media"].contains(&product) {
        return Err(format!("product is Latest, Top, People, Photos or Videos, not {product:?}"));
    }
    let variables = with_cursor(json!({"rawQuery": query, "count": count_arg(opts)?, "querySource": "typed_query", "product": product}), opts);
    let data = graphql(ctx, "SearchTimeline", variables, false)?;
    Ok(parse::timeline(data.pointer("/search_by_raw_query/search_timeline/timeline/instructions").unwrap_or(&Value::Null)))
}

/// `twitter.getUserTweets(screenName, {count, cursor})`: a user's posts.
fn get_user_tweets(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let handle = text_arg(args.first(), "the handle")?.trim_start_matches('@').to_string();
    let opts = args.get(1);
    let user = user_by_name(ctx, &handle)?;
    let variables = with_cursor(json!({"userId": user["id"], "count": count_arg(opts)?, "includePromotedContent": false, "withQuickPromoteEligibilityTweetFields": true, "withVoice": true}), opts);
    let data = graphql(ctx, "UserTweets", variables, false)?;
    let instructions = data.pointer("/user/result/timeline/timeline/instructions").or_else(|| data.pointer("/user/result/timeline_v2/timeline/instructions"));
    Ok(parse::timeline(instructions.unwrap_or(&Value::Null)))
}

/// `twitter.getBookmarks({count, cursor})`: the person's bookmarks.
fn get_bookmarks(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let opts = args.first();
    let data = graphql(ctx, "Bookmarks", with_cursor(json!({"count": count_arg(opts)?, "includePromotedContent": false}), opts), false)?;
    Ok(parse::timeline(data.pointer("/bookmark_timeline_v2/timeline/instructions").unwrap_or(&Value::Null)))
}

/// `twitter.getDmInbox()`: the conversations, each with its last message.
fn get_dm_inbox(ctx: &mut Ctx<'_>, _args: &[Value]) -> Result<Value, String> {
    let answer = rest(ctx, "GET", "/i/api/1.1/dm/inbox_initial_state.json?nsfw_filtering_enabled=false&filter_low_quality=false&include_quality=all&dm_users=true&include_groups=true&include_inbox_timelines=true&supports_reactions=true", None)?;
    Ok(parse::inbox(answer.get("inbox_initial_state").unwrap_or(&answer)))
}

/// `twitter.getDmConversation(conversationId, {maxId})`: a conversation's messages, newest first, and the cursor to older ones.
fn get_dm_conversation(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let id = text_arg(args.first(), "the conversation's id")?;
    if !id.chars().all(|c| c.is_ascii_digit() || c == '-') {
        return Err(format!("{id:?} is not a conversation's id (\"123-456\")"));
    }
    let older = args.get(1).and_then(|opts| opts.get("maxId")).and_then(Value::as_str).map(|max| format!("&max_id={}", encode(max))).unwrap_or_default();
    let answer = rest(ctx, "GET", &format!("/i/api/1.1/dm/conversation/{id}.json?context=FETCH_DM_CONVERSATION&include_conversation_info=true{older}"), None)?;
    let timeline = answer.get("conversation_timeline").unwrap_or(&answer);
    let messages: Vec<Value> = timeline.get("entries").and_then(Value::as_array).into_iter().flatten().filter_map(|entry| entry.pointer("/message/message_data")).map(parse::message).collect();
    let mut page = json!({"messages": messages});
    if timeline.get("status").and_then(Value::as_str) == Some("HAS_MORE") {
        page["nextCursor"] = timeline.get("min_entry_id").cloned().unwrap_or(Value::Null);
    }
    Ok(page)
}

/// `twitter.getNotifications({count, cursor})`: recent notifications.
fn get_notifications(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let opts = args.first();
    let cursor = cursor_arg(opts).map(|cursor| format!("&cursor={}", encode(&cursor))).unwrap_or_default();
    let answer = rest(ctx, "GET", &format!("/i/api/2/notifications/all.json?count={}&include_entities=1{cursor}", count_arg(opts)?), None)?;
    let mut notifications: Vec<Value> = answer
        .pointer("/globalObjects/notifications")
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|all| all.values())
        .map(|item| {
            let ms = item.get("timestampMs").and_then(|t| t.as_str().and_then(|s| s.parse().ok()).or_else(|| t.as_i64())).unwrap_or(0);
            json!({"id": item.get("id").cloned().unwrap_or(Value::Null), "type": item.pointer("/icon/id").cloned().unwrap_or(Value::Null), "timestamp": parse::iso_of_ms(ms), "message": item.pointer("/message/text").cloned().unwrap_or(Value::Null)})
        })
        .collect();
    notifications.sort_by(|a, b| b["timestamp"].as_str().cmp(&a["timestamp"].as_str()));
    let mut page = json!({"notifications": notifications});
    let mut cursors = Vec::new();
    super::text::every(&answer, "cursor", &mut cursors);
    if let Some(bottom) = cursors.into_iter().find(|cursor| cursor.get("cursorType").and_then(Value::as_str) == Some("Bottom")) {
        page["nextCursor"] = bottom.get("value").cloned().unwrap_or(Value::Null);
    }
    Ok(page)
}

/// `twitter.tweet(text, {mediaIds})`: posts, and gives the post.
fn post(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let words = text_arg(args.first(), "the post's text")?.to_string();
    let media = args.get(1).and_then(|opts| opts.get("mediaIds")).and_then(Value::as_array).cloned().unwrap_or_default();
    create(ctx, words, None, media)
}

/// `twitter.reply(tweetId, text)`: replies to a post, and gives the reply.
fn reply(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let to = id_arg(args.first(), "the post's id")?;
    let words = text_arg(args.get(1), "the reply's text")?.to_string();
    create(ctx, words, Some(to), Vec::new())
}

fn create(ctx: &mut Ctx<'_>, words: String, reply_to: Option<String>, media: Vec<Value>) -> Result<Value, String> {
    ctx.change()?;
    let entities: Vec<Value> = media.iter().map(|id| json!({"media_id": id, "tagged_users": []})).collect();
    let mut variables = json!({"tweet_text": words, "dark_request": false, "media": {"media_entities": entities, "possibly_sensitive": false}, "semantic_annotation_ids": []});
    if let Some(to) = reply_to {
        variables["reply"] = json!({"in_reply_to_tweet_id": to, "exclude_reply_user_ids": []});
    }
    let data = graphql(ctx, "CreateTweet", variables, true)?;
    data.pointer("/create_tweet/tweet_results/result").and_then(parse::tweet).ok_or("X took the post but gave none back: look for it on the profile before posting again".to_string())
}

/// `twitter.deleteTweet(tweetId)`.
fn delete_tweet(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    on_tweet(ctx, args, "DeleteTweet", "tweet_id")
}

/// A change to a post by its id (a like, a repost, a bookmark, a deletion, and their undoing).
fn on_tweet(ctx: &mut Ctx<'_>, args: &[Value], operation: &str, field: &str) -> Result<Value, String> {
    let id = id_arg(args.first(), "the post's id")?;
    ctx.change()?;
    let mut variables = json!({ field: id });
    if matches!(operation, "CreateRetweet" | "DeleteRetweet" | "DeleteTweet") {
        variables["dark_request"] = json!(false);
    }
    graphql(ctx, operation, variables, true)?;
    Ok(json!({"done": operation, "id": id}))
}

/// A change to the person's relation with a user, by the user's id (a follow, a block, a mute, and their undoing).
fn on_user(ctx: &mut Ctx<'_>, args: &[Value], path: &str) -> Result<Value, String> {
    let id = id_arg(args.first(), "the user's id (getUser(handle).id)")?;
    ctx.change()?;
    rest(ctx, "POST", &format!("/i/api/1.1/{path}.json"), Some((format!("user_id={id}"), "application/x-www-form-urlencoded")))?;
    Ok(json!({"done": path, "userId": id}))
}

/// `twitter.sendDm(userId, text, {replyToId})`: sends a direct message in the conversation of the person and that user.
fn send_dm(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let to = id_arg(args.first(), "the user's id")?;
    let words = text_arg(args.get(1), "the message's text")?.to_string();
    ctx.change()?;
    let me = get_me(ctx, &[])?;
    let mine = me["id"].as_str().unwrap_or_default().to_string();
    let (low, high) = if mine.len() < to.len() || (mine.len() == to.len() && mine <= to) { (mine, to) } else { (to, mine) };
    let mut body = json!({"conversation_id": format!("{low}-{high}"), "recipient_ids": false, "request_id": format!("{:x}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)), "text": words, "cards_platform": "Web-12", "include_cards": 1, "include_quote_count": true, "dm_users": false});
    if let Some(reply_to) = args.get(2).and_then(|opts| opts.get("replyToId")).and_then(Value::as_str) {
        body["reply_to_dm_id"] = json!(reply_to);
    }
    let answer = rest(ctx, "POST", "/i/api/1.1/dm/new2.json", Some((body.to_string(), "application/json")))?;
    let sent: Vec<Value> = answer.get("entries").and_then(Value::as_array).into_iter().flatten().filter_map(|entry| entry.pointer("/message/message_data")).map(parse::message).collect();
    Ok(json!({"sent": sent}))
}

#[cfg(test)]
mod tests;
