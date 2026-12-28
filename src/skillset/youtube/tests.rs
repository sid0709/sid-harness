//! The YouTube skill reads what YouTube's own pages and its web app's calls give, in the shapes they have (seen on a public
//! watch page, 2026-12-14): the data the pages set in their scripts, the transcript panel, and the comments as entities. The
//! ids and words are made up.

use serde_json::{Value, json};

use super::*;
use crate::skillset::testing::{FakeSite, call};

const ID: &str = "aB3dE6gH9jK";

/// A page of YouTube's that sets `data` and `player` in its scripts, as the real ones do.
fn page(data: &Value, player: &Value) -> String {
    format!(
        "<html><script>var ytcfg = {{\"INNERTUBE_CLIENT_VERSION\":\"2.20261201.01.00\"}};</script><script>var ytInitialPlayerResponse = {player};var meta = 1;</script><script>var ytInitialData = {data};</script></html>"
    )
}

fn player() -> Value {
    json!({
        "videoDetails": {"videoId": ID, "title": "A talk", "lengthSeconds": "754", "author": "Some Channel", "viewCount": "12345", "shortDescription": "What it is about.", "isLiveContent": false, "thumbnail": {"thumbnails": [{"url": "https://i.ytimg.com/small.jpg"}, {"url": "https://i.ytimg.com/large.jpg"}]}},
        "microformat": {"playerMicroformatRenderer": {"publishDate": "2025-10-06T08:00:00-07:00"}},
        "captions": {"playerCaptionsTracklistRenderer": {"captionTracks": [
            {"baseUrl": "https://www.youtube.com/api/timedtext?v=aB3dE6gH9jK&lang=en", "name": {"simpleText": "English"}, "vssId": ".en", "languageCode": "en"},
            {"baseUrl": "https://www.youtube.com/api/timedtext?v=aB3dE6gH9jK&lang=ja&kind=asr", "name": {"simpleText": "Japanese (auto-generated)"}, "languageCode": "ja", "kind": "asr"},
        ]}},
    })
}

fn watch_data() -> Value {
    json!({
        "contents": {"twoColumnWatchNextResults": {"results": {"results": {"contents": [
            {"videoPrimaryInfoRenderer": {}},
            {"itemSectionRenderer": {"sectionIdentifier": "comment-item-section", "contents": [{"continuationItemRenderer": {"continuationEndpoint": {"continuationCommand": {"token": "COMMENTS-1"}}}}]}},
        ]}}}},
        "engagementPanels": [{"engagementPanelSectionListRenderer": {"content": {"structuredDescriptionContentRenderer": {"items": [
            {"button": {"showEngagementPanelEndpoint": {"identifier": {"tag": "PAanother_view"}, "globalConfiguration": {"params": "ANOTHER"}}}},
            {"button": {"showEngagementPanelEndpoint": {"identifier": {"tag": "PAmodern_transcript_view"}, "globalConfiguration": {"params": "TRANSCRIPT"}}}},
        ]}}}}],
    })
}

fn part(at: &str, text: &str) -> Value {
    json!({"macroMarkersPanelItemViewModel": {"item": {"timelineItemViewModel": {"timestamp": at, "contentItems": [{"transcriptSegmentViewModel": {"simpleText": text, "timestamp": at}}]}}}})
}

/// The panel's answer: its parts under chapters, each with a header of its own.
fn transcript(chapters: Vec<Vec<Value>>) -> Value {
    let sections: Vec<Value> = chapters
        .into_iter()
        .map(|parts| json!({"itemSectionRenderer": {"header": {"macroMarkersPanelItemViewModel": {"item": {"timelineChapterViewModel": {"title": "Chapter 1: Intro"}}}}, "contents": parts}}))
        .collect();
    json!({"content": {"engagementPanelSectionListRenderer": {"content": {"sectionListRenderer": {"contents": sections}}}}})
}

fn watching() -> FakeSite {
    FakeSite::new().get("https://www.youtube.com/watch?v=aB3dE6gH9jK", 200, &page(&watch_data(), &player()))
}

#[test]
fn a_video_is_named_by_its_id_or_any_of_its_addresses() {
    for given in [ID.to_string(), format!("https://www.youtube.com/watch?v={ID}&t=10"), format!("https://youtu.be/{ID}?si=x"), format!("https://www.youtube.com/shorts/{ID}"), format!("https://www.youtube.com/live/{ID}"), format!("https://www.youtube.com/embed/{ID}")] {
        assert_eq!(video_id(&given).unwrap(), ID, "{given}");
    }
    assert!(video_id("https://www.youtube.com/@channel").is_err());
}

#[test]
fn a_search_reads_the_videos_the_results_page_shows_as_far_as_the_limit() {
    let renderer = |id: &str, title: &str| json!({"videoRenderer": {"videoId": id, "title": {"runs": [{"text": title}]}, "ownerText": {"runs": [{"text": "A Channel"}]}, "lengthText": {"simpleText": "12:34"}, "thumbnail": {"thumbnails": [{"url": "https://i.ytimg.com/a.jpg"}]}}});
    let data = json!({"contents": {"twoColumnSearchResultsRenderer": {"primaryContents": {"sectionListRenderer": {"contents": [{"itemSectionRenderer": {"contents": [
        renderer("aaaaaaaaaaa", "First"), {"adSlotRenderer": {}}, renderer("bbbbbbbbbbb", "Second"), renderer("ccccccccccc", "Third"),
        {"lockupViewModel": {"contentId": "ddddddddddd", "contentType": "LOCKUP_CONTENT_TYPE_VIDEO", "metadata": {"lockupMetadataViewModel": {"title": {"content": "Fourth"}}}}},
    ]}}]}}}}});
    let mut site = FakeSite::new().get("https://www.youtube.com/results?search_query=rust%20talk", 200, &format!("<script>var ytInitialData = {data};</script>"));
    let found = call(&SKILL, "search", &[json!("rust talk"), json!({"limit": 2})], &mut site).unwrap();
    assert_eq!(found, json!([
        {"videoId": "aaaaaaaaaaa", "url": "https://www.youtube.com/watch?v=aaaaaaaaaaa", "title": "First", "channelName": "A Channel", "thumbnailUrl": "https://i.ytimg.com/a.jpg", "duration": "12:34"},
        {"videoId": "bbbbbbbbbbb", "url": "https://www.youtube.com/watch?v=bbbbbbbbbbb", "title": "Second", "channelName": "A Channel", "thumbnailUrl": "https://i.ytimg.com/a.jpg", "duration": "12:34"},
    ]));
    let mut site = FakeSite::new().get("https://www.youtube.com/results", 200, &format!("<script>var ytInitialData = {data};</script>"));
    assert_eq!(call(&SKILL, "search", &[json!("x")], &mut site).unwrap().as_array().unwrap().len(), 4);
}

#[test]
fn the_details_and_the_languages_are_the_watch_pages() {
    let mut site = watching();
    let details = call(&SKILL, "getMetadata", &[json!(format!("https://youtu.be/{ID}"))], &mut site).unwrap();
    assert_eq!(details, json!({"videoId": ID, "url": format!("https://www.youtube.com/watch?v={ID}"), "title": "A talk", "channelName": "Some Channel", "thumbnailUrl": "https://i.ytimg.com/large.jpg", "durationSeconds": 754, "viewCount": 12345, "description": "What it is about.", "publishDate": "2025-10-06", "isLiveContent": false}));
    let languages = call(&SKILL, "listTranscriptLanguages", &[json!(ID)], &mut site).unwrap();
    assert_eq!(languages, json!([{"languageCode": "en", "name": "English", "kind": "manual"}, {"languageCode": "ja", "name": "Japanese (auto-generated)", "kind": "asr"}]));
}

#[test]
fn a_transcript_is_the_panels_as_sentences_or_timed_lines_in_the_track_asked_for() {
    let mut site = watching().with(move |call| {
        if !call.url.starts_with("https://www.youtube.com/youtubei/v1/get_panel") {
            return None;
        }
        let body: Value = serde_json::from_str(&call.body).unwrap();
        assert_eq!((body["context"]["client"]["clientName"].as_str(), body["context"]["client"]["clientVersion"].as_str()), (Some("WEB"), Some("2.20261201.01.00")), "the web app's context, from its page");
        assert_eq!((body["panelId"].as_str(), body["params"].as_str()), (Some("PAmodern_transcript_view"), Some("TRANSCRIPT")), "as the page's own button asks");
        let answer = match body["formData"]["timelineViewFormData"]["selectedLanguageCode"].as_str() {
            Some(".en") => transcript(vec![vec![part("0:00", "Hello and welcome."), part("0:04", "Today we\ntalk")], vec![part("0:09", "about Rust. ok?")]]),
            Some("a.ja") => transcript(vec![vec![part("0:00", "こんにちは.")]]),
            other => panic!("{other:?} is no track of the video's"),
        };
        Some(crate::repl::FetchReply { status: 200, text: answer.to_string(), cut: false })
    });
    let text = call(&SKILL, "getTranscript", &[json!(ID)], &mut site).unwrap();
    assert_eq!(text, json!("Hello and welcome.\nToday we talk about Rust.\nok?"));
    let timed = call(&SKILL, "getTranscript", &[json!(ID), json!({"includeTimestamp": true})], &mut site).unwrap();
    assert_eq!(timed, json!("[00:00 - 00:04] Hello and welcome.\n[00:04 - 00:09] Today we talk\n[00:09 - 12:34] about Rust. ok?"), "the last part lasts until the video's end");
    let japanese = call(&SKILL, "getTranscript", &[json!(ID), json!({"lang": "ja"})], &mut site).unwrap();
    assert_eq!(japanese, json!("こんにちは."));
    assert!(call(&SKILL, "getTranscript", &[json!(ID), json!({"lang": "fr"})], &mut site).unwrap_err().contains("YouTube lists: English (en), Japanese (auto-generated) (ja, automatic)"));
}

#[test]
fn the_panel_is_asked_for_by_the_videos_id_when_the_page_has_no_button_for_it() {
    // As YouTube's own page asked for this public video on 2026-12-28.
    assert_eq!(parse::panel_params(&json!({}), "jNQXAC9IVRw"), "qgkPCgtqTlFYQUM5SVZSdxgE");
    let long = parse::transcript(&transcript(vec![vec![part("59:58", "one"), part("1:02:03", "two")]]), 4_000_000);
    assert_eq!(long.iter().map(|part| (part.start_ms, part.end_ms)).collect::<Vec<_>>(), [(3_598_000, 3_723_000), (3_723_000, 4_000_000)]);
}

#[test]
fn with_no_language_asked_for_the_track_is_in_the_one_the_video_is_spoken_in() {
    let track = |id: &str, code: &str| {
        let mut track = json!({"baseUrl": "https://www.youtube.com/api/timedtext", "name": {"simpleText": code}, "vssId": id, "languageCode": code});
        if id.starts_with("a.") {
            track["kind"] = json!("asr");
        }
        track
    };
    let chosen = |tracks: Vec<Value>, default: usize, lang: Option<&str>| {
        let player = json!({"captions": {"playerCaptionsTracklistRenderer": {"captionTracks": tracks, "defaultAudioTrackIndex": 1, "audioTracks": [{}, {"defaultCaptionTrackIndex": default}]}}});
        parse::choose_track(&parse::tracks(&player), lang, None).map(|track| track.id.clone()).unwrap()
    };
    assert_eq!(chosen(vec![track(".ar", "ar"), track(".en-GB", "en-GB"), track("a.en", "en")], 0, None), ".en-GB", "the first of the list is a translation");
    assert_eq!(chosen(vec![track(".ar", "ar"), track(".bg", "bg"), track(".en", "en")], 2, None), ".en", "nothing says what is spoken: YouTube's own choice");
    assert_eq!(chosen(vec![track(".ar", "ar"), track(".en", "en"), track("a.en", "en")], 1, Some("ar")), ".ar");
    assert_eq!(chosen(vec![track(".fr", "fr"), track("a.ko", "ko")], 1, None), ".fr", "one written by a person comes before the automatic one");
    // A script that takes the first of the list gets the same one: a run of 2026-12-28 did, and read an English video in Arabic.
    let player = json!({"captions": {"playerCaptionsTracklistRenderer": {"captionTracks": [track(".ar", "ar"), track(".en", "en"), track("a.en", "en")]}}});
    assert_eq!(parse::tracks(&player).iter().map(|track| track.id.as_str()).collect::<Vec<_>>(), [".en", ".ar", "a.en"]);
}

#[test]
fn a_transcript_youtube_keeps_to_its_player_is_said_so_and_the_track_is_tried_first() {
    let refused = r#"{"error":{"code":400,"message":"Precondition check failed.","status":"FAILED_PRECONDITION"}}"#;
    let mut site = watching().on("POST", "https://www.youtube.com/youtubei/v1/get_panel", 400, refused).get("https://www.youtube.com/api/timedtext", 200, "");
    let error = call(&SKILL, "getTranscript", &[json!(ID)], &mut site).unwrap_err();
    assert!(error.contains("outside its own player") && error.contains("Show transcript") && error.contains("HTTP 400"), "{error}");
    let track = json!({"events": [{"tStartMs": 0, "dDurationMs": 2000, "segs": [{"utf8": "From the "}, {"utf8": "track."}]}, {"tStartMs": 2000, "dDurationMs": 1000, "segs": [{"utf8": "\n"}]}]});
    let mut site = watching().on("POST", "https://www.youtube.com/youtubei/v1/get_panel", 400, refused).get("https://www.youtube.com/api/timedtext?v=aB3dE6gH9jK&lang=en&fmt=json3", 200, &track.to_string());
    assert_eq!(call(&SKILL, "getTranscript", &[json!(ID)], &mut site).unwrap(), json!("From the track."));
}

#[test]
fn comments_come_as_the_watch_page_loads_them_with_the_token_for_more() {
    let entity = |key: &str, id: &str, author: &str, text: &str| json!({"entityKey": key, "payload": {"commentEntityPayload": {"properties": {"commentId": id, "content": {"content": text}, "publishedTime": "2 months ago"}, "author": {"displayName": author}, "toolbar": {"likeCountNotliked": "1.2K", "replyCount": "12"}}}});
    let thread = |key: &str| json!({"commentThreadRenderer": {"commentViewModel": {"commentViewModel": {"commentKey": key}}}});
    let first = json!({
        "onResponseReceivedEndpoints": [{"reloadContinuationItemsCommand": {"continuationItems": [thread("k1"), thread("k2"), {"continuationItemRenderer": {"continuationEndpoint": {"continuationCommand": {"token": "COMMENTS-2"}}}}]}}],
        "frameworkUpdates": {"entityBatchUpdate": {"mutations": [entity("k1", "Ug1", "@ana", "Great talk"), entity("k2", "Ug2", "@bo", "Thanks!")]}},
    });
    let second = json!({
        "onResponseReceivedEndpoints": [{"appendContinuationItemsAction": {"continuationItems": [{"commentThreadRenderer": {"comment": {"commentRenderer": {"commentId": "Ug3", "authorText": {"simpleText": "@cy"}, "contentText": {"runs": [{"text": "Old "}, {"text": "shape"}]}, "publishedTimeText": {"runs": [{"text": "1 year ago"}]}, "voteCount": {"simpleText": "3"}}}}}]}}],
    });
    let mut site = watching().with(move |call| {
        if !call.url.starts_with("https://www.youtube.com/youtubei/v1/next") {
            return None;
        }
        let body: Value = serde_json::from_str(&call.body).unwrap();
        let answer = if body["continuation"] == "COMMENTS-1" { first.clone() } else { second.clone() };
        Some(crate::repl::FetchReply { status: 200, text: answer.to_string(), cut: false })
    });
    let page = call(&SKILL, "getComments", &[json!(ID), json!({"limit": 2})], &mut site).unwrap();
    assert_eq!(page["comments"], json!([
        {"authorName": "@ana", "text": "Great talk", "url": format!("https://www.youtube.com/watch?v={ID}&lc=Ug1"), "publishedAtText": "2 months ago", "likeCountText": "1.2K", "replyCountText": "12 replies"},
        {"authorName": "@bo", "text": "Thanks!", "url": format!("https://www.youtube.com/watch?v={ID}&lc=Ug2"), "publishedAtText": "2 months ago", "likeCountText": "1.2K", "replyCountText": "12 replies"},
    ]));
    assert_eq!((page["hasMore"].clone(), page["continuation"].clone()), (json!(true), json!("COMMENTS-2")));
    let more = call(&SKILL, "getComments", &[json!(ID), json!({"continuation": "COMMENTS-2"})], &mut site).unwrap();
    assert_eq!(more["comments"][0]["text"], "Old shape");
    assert_eq!(more["hasMore"], false);
}
