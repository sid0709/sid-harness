//! The X skill asks X's web API as its web app does, from X's page: the operations by the ids X's bundle gives, the features
//! X asks for, the shapes it answers in; and a change waits for the person's leave. The ids and words are made up.

use serde_json::{Value, json};

use super::*;
use crate::skillset::testing::{FakeSite, call, call_with};

const BEARER: &str = "AAAAAAAAAAAAAAAAAAAAAtestkey0000000000000000000000000000000000000000000000000000";

fn bundle_text() -> String {
    let ops = ["UserByScreenName", "TweetResultByRestId", "TweetDetail", "HomeLatestTimeline", "SearchTimeline", "UserTweets", "Bookmarks", "CreateTweet", "FavoriteTweet", "DeleteTweet"];
    let listed: String = ops.iter().map(|op| format!("e.exports={{queryId:\"Q-{op}\",operationName:\"{op}\",operationType:\"query\",metadata:{{featureSwitches:[]}}}};")).collect();
    format!("var a=\"Bearer {BEARER}\";{listed}")
}

fn user_result(id: &str, handle: &str) -> Value {
    json!({"__typename": "User", "rest_id": id, "is_blue_verified": true, "core": {"screen_name": handle, "name": "Ana Kim"}, "avatar": {"image_url": "https://pbs.twimg.com/a.jpg"}, "legacy": {"description": "Builder", "followers_count": 10, "friends_count": 5, "statuses_count": 99}})
}

fn tweet_result(id: &str, text: &str, author: &str) -> Value {
    json!({"__typename": "Tweet", "rest_id": id, "core": {"user_results": {"result": user_result(author, &format!("user{author}"))}}, "views": {"count": "1200"}, "legacy": {"full_text": text, "created_at": "Wed Oct 10 20:19:24 +0000 2018", "favorite_count": 3, "retweet_count": 1, "reply_count": 2, "bookmark_count": 0, "id_str": id}})
}

/// X's page answering by the address asked for; every site also has X's page and bundle to read the ids from.
fn x_site(answer: fn(&str, &Value) -> (u64, Value)) -> FakeSite {
    FakeSite::new()
        .get("https://x.com/home", 200, "<script src=\"https://abs.twimg.com/responsive-web/client-web/main.abc123.js\"></script>")
        .get("https://abs.twimg.com/responsive-web/client-web/main.abc123.js", 200, &bundle_text())
        .page(api::ORIGIN, move |call| {
            assert_eq!(call.argument["bearer"], BEARER, "the web app's own key, read from its bundle");
            let (status, body) = answer(call.argument["url"].as_str().unwrap(), &call.argument);
            Ok(json!({"status": status, "text": body.to_string()}))
        })
}

fn variables_of(url: &str) -> Value {
    let query = url.split('?').nth(1).unwrap_or_default();
    let value = url::form_urlencoded::parse(query.as_bytes()).find(|(key, _)| key == "variables").map(|(_, value)| value.into_owned()).unwrap();
    serde_json::from_str(&value).unwrap()
}

#[test]
fn a_user_is_read_by_the_operation_the_bundle_names_with_the_features_x_asks_for() {
    let mut site = x_site(|url, _| {
        assert!(url.starts_with("https://x.com/i/api/graphql/Q-UserByScreenName/UserByScreenName?"), "{url}");
        assert_eq!(variables_of(url)["screen_name"], "ana");
        if !url.contains("brand_new_enabled") {
            return (400, json!({"errors": [{"message": "The following features cannot be null: brand_new_enabled"}]}));
        }
        (200, json!({"data": {"user": {"result": user_result("42", "ana")}}}))
    });
    let user = call(&SKILL, "getUser", &[json!("@ana")], &mut site).unwrap();
    assert_eq!(user, json!({"id": "42", "screenName": "ana", "name": "Ana Kim", "description": "Builder", "followersCount": 10, "followingCount": 5, "tweetCount": 99, "profileImageUrl": "https://pbs.twimg.com/a.jpg", "isBlueVerified": true}));
    let asked: Vec<String> = site.pages_run().iter().map(|call| call.argument["url"].as_str().unwrap().to_string()).collect();
    assert_eq!(asked.len(), 2, "asked again once, with the feature X named");
    assert!(site.pages_run().iter().all(|call| call.origin == "https://x.com" && call.path == "/robots.txt"));
}

#[test]
fn the_following_timeline_gives_its_posts_and_the_cursor_to_the_next_page() {
    let mut site = x_site(|url, argument| {
        assert_eq!((url, argument["method"].as_str()), ("https://x.com/i/api/graphql/Q-HomeLatestTimeline/HomeLatestTimeline", Some("POST")));
        let body: Value = serde_json::from_str(argument["body"].as_str().unwrap()).unwrap();
        assert_eq!((body["queryId"].as_str(), body["variables"]["count"].as_u64(), body["variables"]["cursor"].as_str()), (Some("Q-HomeLatestTimeline"), Some(2), Some("C-0")));
        let mut wrapped = json!({"__typename": "TweetWithVisibilityResults", "tweet": tweet_result("2", "short", "7")});
        wrapped["tweet"]["note_tweet"] = json!({"note_tweet_results": {"result": {"text": "The whole long post"}}});
        let mut with_media = tweet_result("3", "a picture", "8");
        with_media["legacy"]["extended_entities"] = json!({"media": [{"type": "video", "media_url_https": "https://pbs.twimg.com/thumb.jpg", "original_info": {"width": 1280, "height": 720}, "video_info": {"variants": [{"content_type": "video/mp4", "bitrate": 256, "url": "https://video.twimg.com/low.mp4"}, {"content_type": "video/mp4", "bitrate": 2176, "url": "https://video.twimg.com/high.mp4"}]}}]});
        (200, json!({"data": {"home": {"home_timeline_urt": {"instructions": [{"type": "TimelineAddEntries", "entries": [
            {"content": {"entryType": "TimelineTimelineItem", "itemContent": {"tweet_results": {"result": tweet_result("1", "Hello", "7")}}}},
            {"content": {"entryType": "TimelineTimelineModule", "items": [{"item": {"itemContent": {"tweet_results": {"result": wrapped}}}}, {"item": {"itemContent": {"tweet_results": {"result": tweet_result("1", "Hello", "7")}}}}]}},
            {"content": {"entryType": "TimelineTimelineItem", "itemContent": {"tweet_results": {"result": with_media}}}},
            {"content": {"entryType": "TimelineTimelineCursor", "cursorType": "Bottom", "value": "C-1"}},
        ]}]}}}}))
    });
    let page = call(&SKILL, "getTimeline", &[json!({"count": 2, "cursor": "C-0"})], &mut site).unwrap();
    let posts = page["tweets"].as_array().unwrap();
    assert_eq!(posts.iter().map(|post| post["id"].as_str().unwrap()).collect::<Vec<_>>(), ["1", "2", "3"], "each post once, in order");
    assert_eq!((posts[0]["createdAt"].clone(), posts[0]["views"].clone(), posts[0]["author"]["screenName"].clone()), (json!("2018-10-10T20:19:24Z"), json!(1200), json!("user7")));
    assert_eq!(posts[1]["text"], "The whole long post");
    assert_eq!(posts[2]["media"], json!([{"type": "video", "url": "https://video.twimg.com/high.mp4", "width": 1280, "height": 720}]));
    assert_eq!(page["nextCursor"], "C-1");
}

#[test]
fn a_thread_is_the_focal_post_and_its_authors_own_posts() {
    let mut site = x_site(|url, _| {
        assert!(url.contains("/Q-TweetDetail/TweetDetail?"));
        assert_eq!(variables_of(url)["focalTweetId"], "10");
        (200, json!({"data": {"threaded_conversation_with_injections_v2": {"instructions": [{"type": "TimelineAddEntries", "entries": [
            {"content": {"itemContent": {"tweet_results": {"result": tweet_result("10", "1/ a thread", "7")}}}},
            {"content": {"items": [{"item": {"itemContent": {"tweet_results": {"result": tweet_result("11", "2/ more", "7")}}}}, {"item": {"itemContent": {"tweet_results": {"result": tweet_result("12", "nice!", "9")}}}}]}},
        ]}]}}}))
    });
    let thread = call(&SKILL, "getTweetThread", &[json!("10")], &mut site).unwrap();
    assert_eq!(thread["tweets"].as_array().unwrap().iter().map(|post| post["text"].as_str().unwrap()).collect::<Vec<_>>(), ["1/ a thread", "2/ more"]);
}

#[test]
fn a_like_waits_for_leave_and_a_post_and_a_follow_go_with_it() {
    let answer = |url: &str, argument: &Value| -> (u64, Value) {
        if url.ends_with("/FavoriteTweet") {
            return (200, json!({"data": {"favorite_tweet": "Done"}}));
        }
        if url.ends_with("/CreateTweet") {
            let body: Value = serde_json::from_str(argument["body"].as_str().unwrap()).unwrap();
            assert_eq!(body["variables"]["reply"]["in_reply_to_tweet_id"], "10");
            return (200, json!({"data": {"create_tweet": {"tweet_results": {"result": tweet_result("20", body["variables"]["tweet_text"].as_str().unwrap(), "7")}}}}));
        }
        assert_eq!((url, argument["body"].as_str(), argument["contentType"].as_str()), ("https://x.com/i/api/1.1/friendships/create.json", Some("user_id=42"), Some("application/x-www-form-urlencoded")));
        (200, json!({"id_str": "42"}))
    };
    let mut site = x_site(answer);
    let (held, was_held) = call_with(&SKILL, "like", &[json!("10")], &mut site, false, false);
    assert!(held.is_err() && was_held);
    assert!(site.pages_run().is_empty(), "nothing went out");
    assert_eq!(call(&SKILL, "like", &[json!("10")], &mut site).unwrap(), json!({"done": "FavoriteTweet", "id": "10"}));
    let reply = call(&SKILL, "reply", &[json!("10"), json!("Great thread!")], &mut site).unwrap();
    assert_eq!((reply["id"].as_str(), reply["text"].as_str()), (Some("20"), Some("Great thread!")));
    assert_eq!(call(&SKILL, "follow", &[json!(42)], &mut site).unwrap(), json!({"done": "friendships/create", "userId": "42"}));
    assert!(call(&SKILL, "follow", &[json!("ana")], &mut site).unwrap_err().contains("X's number"), "a handle is no id");
}

#[test]
fn a_direct_message_goes_to_the_conversation_of_the_person_and_the_user() {
    let mut site = x_site(|url, argument| {
        if url.ends_with("/account/settings.json") {
            return (200, json!({"screen_name": "me"}));
        }
        if url.contains("/UserByScreenName") {
            return (200, json!({"data": {"user": {"result": user_result("500", "me")}}}));
        }
        assert_eq!(url, "https://x.com/i/api/1.1/dm/new2.json");
        let body: Value = serde_json::from_str(argument["body"].as_str().unwrap()).unwrap();
        assert_eq!((body["conversation_id"].as_str(), body["text"].as_str()), (Some("42-500"), Some("Hello!")));
        (200, json!({"entries": [{"message": {"message_data": {"id": "m1", "text": "Hello!", "sender_id": "500", "recipient_id": "42", "time": "1700000000000"}}}]}))
    });
    let sent = call(&SKILL, "sendDm", &[json!("42"), json!("Hello!")], &mut site).unwrap();
    assert_eq!(sent["sent"][0], json!({"id": "m1", "text": "Hello!", "senderId": "500", "recipientId": "42", "createdAt": "2023-11-14T22:13:20Z"}));
}

#[test]
fn the_bundle_names_the_operations_and_xs_time_is_read() {
    let ops = api::operations(&bundle_text());
    assert_eq!(ops.get("CreateTweet").map(String::as_str), Some("Q-CreateTweet"));
    assert_eq!(api::main_script("<link href='https://abs.twimg.com/responsive-web/client-web/main.9f8e7d6a.js'>").as_deref(), Some("https://abs.twimg.com/responsive-web/client-web/main.9f8e7d6a.js"));
    assert_eq!(parse::when("Sat Dec 14 09:05:00 +0900 2026"), "2026-12-14T09:05:00+09:00");
    assert_eq!(parse::when("yesterday"), "yesterday");
}
