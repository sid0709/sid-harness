//! X's web API as its web app calls it: GraphQL operations by the ids X's own script bundle gives them (they change; the
//! bundle is read again after a refusal), with the features the API asks for, and the older REST calls. Each request is made
//! from X's page kept out of sight (`x_page.js`).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

use crate::skillset::Ctx;
use crate::skillset::ctx::parse_json;
use crate::skillset::text::encode;

pub(super) const ORIGIN: &str = "https://x.com";
const PATH: &str = "/robots.txt";
const PAGE: &str = include_str!("../x_page.js");
/// The web app's own key, which its bundle carries for every visitor; read from the bundle when it holds one.
const WEB_BEARER: &str = "AAAAAAAAAAAAAAAAAAAAANRILgAAAAAAnNwIzUejRCOuH5E6I8xnZz4puTs%3D1Zv7ttfk8LF81IUq16cHjhLTvJu4FA33AGWWjCpTnA";
/// How long the ids read from the bundle are kept.
const KEPT: Duration = Duration::from_secs(6 * 3600);
/// The ids of the operations that change something, which have stayed the same for years: used when the bundle cannot be read.
const STEADY: &[(&str, &str)] = &[
    ("FavoriteTweet", "lI07N6Otwv1PhnEgXILM7A"),
    ("UnfavoriteTweet", "ZYKSe-w7KEslx3JhSIk5LA"),
    ("CreateRetweet", "ojPdsZsimiJrUGLR1sjUtA"),
    ("DeleteRetweet", "iQtK4dl5hBmXewYZuEOKVw"),
    ("CreateBookmark", "aoDbu3RHznuiSkQ9aNM67Q"),
    ("DeleteBookmark", "Wlmlj2-xzyS1GN3a6cj-mQ"),
    ("DeleteTweet", "VaenaVgh5q5ih7kvyVjgtg"),
];

/// What the bundle said: the operations' ids and the web app's key.
#[derive(Clone)]
pub(super) struct Bundle {
    pub(super) ids: HashMap<String, String>,
    pub(super) bearer: String,
}

static KEPT_BUNDLE: Mutex<Option<(Instant, Bundle)>> = Mutex::new(None);

/// The operations' ids, read from X's main bundle (the one X's own page names), and kept a while.
pub(super) fn bundle(ctx: &mut Ctx<'_>, fresh: bool) -> Bundle {
    if !fresh && let Some((at, kept)) = KEPT_BUNDLE.lock().ok().and_then(|kept| kept.clone()) && at.elapsed() < KEPT {
        return kept;
    }
    let mut ids: HashMap<String, String> = STEADY.iter().map(|(name, id)| ((*name).to_string(), (*id).to_string())).collect();
    let mut bearer = WEB_BEARER.to_string();
    let script = ctx.get(&format!("{ORIGIN}/home")).ok().and_then(|home| main_script(&home.text));
    if let Some(body) = script.and_then(|url| ctx.get(&url).ok()).filter(|reply| reply.ok()) {
        ids.extend(operations(&body.text));
        if let Some(key) = key_in(&body.text) {
            bearer = key;
        }
    }
    let read = Bundle { ids, bearer };
    if let Ok(mut kept) = KEPT_BUNDLE.lock() {
        *kept = Some((Instant::now(), read.clone()));
    }
    read
}

/// The address of X's main bundle in its page: `https://abs.twimg.com/responsive-web/client-web/main.<hash>.js`.
pub(super) fn main_script(page: &str) -> Option<String> {
    let start = page.find("https://abs.twimg.com/responsive-web/client-web")?;
    let rest = &page[start..];
    let end = rest.find(['"', '\'', ' ', '>'])?;
    let url = &rest[..end];
    (url.contains("/main.") && url.ends_with(".js")).then(|| url.to_string())
}

/// The operations a bundle names: `queryId:"<id>",operationName:"<name>"`.
pub(super) fn operations(bundle: &str) -> HashMap<String, String> {
    let mut found = HashMap::new();
    let mut rest = bundle;
    while let Some(at) = rest.find("queryId:\"") {
        rest = &rest[at + "queryId:\"".len()..];
        let Some(id_end) = rest.find('"') else { break };
        let id = &rest[..id_end];
        let near = &rest[id_end..rest.len().min(id_end + 120)];
        if let Some(name_at) = near.find("operationName:\"") {
            let name = &near[name_at + "operationName:\"".len()..];
            if let Some(name_end) = name.find('"') {
                found.insert(name[..name_end].to_string(), id.to_string());
            }
        }
    }
    found
}

fn key_in(bundle: &str) -> Option<String> {
    let at = bundle.find("AAAAAAAAAAAAAAAAAAAAA")?;
    let key: String = bundle[at..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '%').collect();
    (key.len() > 60).then_some(key)
}

/// One request of X's web API from its page: `{status, text}` parsed as X's answer.
fn send(ctx: &mut Ctx<'_>, bearer: &str, method: &str, url: &str, body: Option<(String, &str)>) -> Result<(u64, Value), String> {
    let mut argument = json!({"method": method, "url": url, "bearer": bearer});
    if let Some((body, kind)) = body {
        argument["body"] = json!(body);
        argument["contentType"] = json!(kind);
    }
    let answer = ctx.in_page(ORIGIN, PATH, PAGE, argument)?;
    let status = answer.get("status").and_then(Value::as_u64).unwrap_or(0);
    let text = answer.get("text").and_then(Value::as_str).unwrap_or_default();
    let parsed = if text.trim().is_empty() { Value::Null } else { parse_json(text).unwrap_or_else(|_| json!({"text": text})) };
    Ok((status, parsed))
}

/// The features X said it was missing (`The following features cannot be null: a, b`).
fn missing_features(answer: &Value) -> Vec<String> {
    let mut missing = Vec::new();
    for error in answer.get("errors").and_then(Value::as_array).into_iter().flatten() {
        let message = error.get("message").and_then(Value::as_str).unwrap_or_default();
        if let Some(list) = message.split("cannot be null:").nth(1) {
            missing.extend(list.split(',').map(|name| name.trim().trim_end_matches('.').to_string()).filter(|name| !name.is_empty()));
        }
    }
    missing
}

/// The words of X's refusal.
fn refusal(status: u64, answer: &Value) -> String {
    let said: Vec<String> = answer.get("errors").and_then(Value::as_array).into_iter().flatten().filter_map(|error| error.get("message").and_then(Value::as_str).map(str::to_string)).collect();
    if said.is_empty() { format!("HTTP {status}") } else { format!("HTTP {status}: {}", said.join("; ")) }
}

/// The features every GraphQL call is sent with; X asks for any others by name, and they are sent as false.
fn features() -> Map<String, Value> {
    [
        "rweb_video_screen_enabled", "profile_label_improvements_pcf_label_in_post_enabled", "rweb_tipjar_consumption_enabled", "verified_phone_label_enabled",
        "creator_subscriptions_tweet_preview_api_enabled", "responsive_web_graphql_timeline_navigation_enabled", "responsive_web_graphql_skip_user_profile_image_extensions_enabled",
        "premium_content_api_read_enabled", "communities_web_enable_tweet_community_results_fetch", "c9s_tweet_anatomy_moderator_badge_enabled",
        "responsive_web_grok_analyze_button_fetch_trends_enabled", "articles_preview_enabled", "responsive_web_edit_tweet_api_enabled",
        "graphql_is_translatable_rweb_tweet_is_translatable_enabled", "view_counts_everywhere_api_enabled", "longform_notetweets_consumption_enabled",
        "responsive_web_twitter_article_tweet_consumption_enabled", "tweet_awards_web_tipping_enabled", "freedom_of_speech_not_reach_fetch_enabled",
        "standardized_nudges_misinfo", "tweet_with_visibility_results_prefer_gql_limited_actions_policy_enabled", "longform_notetweets_rich_text_read_enabled",
        "longform_notetweets_inline_media_enabled", "responsive_web_enhance_cards_enabled", "hidden_profile_subscriptions_enabled", "subscriptions_verification_info_is_identity_verified_enabled",
        "subscriptions_verification_info_verified_since_enabled", "highlights_tweets_tab_ui_enabled", "responsive_web_twitter_article_notes_tab_enabled",
        "subscriptions_feature_can_gift_premium", "creator_subscriptions_quote_tweet_preview_enabled",
    ]
    .into_iter()
    .map(|name| (name.to_string(), json!(true)))
    .collect()
}

/// A GraphQL operation, by GET (reads) or POST, its answer's `data`. A refusal of an id X no longer knows reads the bundle
/// again; features X asks for are added.
pub(super) fn graphql(ctx: &mut Ctx<'_>, operation: &str, variables: Value, post: bool) -> Result<Value, String> {
    let mut known = bundle(ctx, false);
    let mut features = features();
    let mut read_again = false;
    for _ in 0..4 {
        let Some(id) = known.ids.get(operation).cloned() else {
            if !read_again {
                read_again = true;
                known = bundle(ctx, true);
                continue;
            }
            return Err(format!("X's page names no {operation} (its bundle could not be read): use X's own pages in a tab"));
        };
        let url = format!("{ORIGIN}/i/api/graphql/{id}/{operation}");
        let (status, answer) = if post {
            let body = json!({"variables": variables, "features": features, "queryId": id}).to_string();
            send(ctx, &known.bearer, "POST", &url, Some((body, "application/json")))?
        } else {
            let query = format!("variables={}&features={}", encode(&variables.to_string()), encode(&Value::Object(features.clone()).to_string()));
            send(ctx, &known.bearer, "GET", &format!("{url}?{query}"), None)?
        };
        let missing = missing_features(&answer);
        if !missing.is_empty() {
            for name in missing {
                features.insert(name, json!(false));
            }
            continue;
        }
        if status == 404 && !read_again {
            read_again = true;
            known = bundle(ctx, true);
            continue;
        }
        if !(200..300).contains(&status) || answer.get("data").is_none() {
            return Err(format!("X's {operation}: {}", refusal(status, &answer)));
        }
        return Ok(answer["data"].clone());
    }
    Err(format!("X's {operation} kept asking for more than the skill sends: use X's own pages in a tab"))
}

/// A call of X's older REST API (`/i/api/1.1/…`, `/i/api/2/…`): GET with a query, or POST with a form or JSON body.
pub(super) fn rest(ctx: &mut Ctx<'_>, method: &str, path: &str, body: Option<(String, &str)>) -> Result<Value, String> {
    let known = bundle(ctx, false);
    let (status, answer) = send(ctx, &known.bearer, method, &format!("{ORIGIN}{path}"), body)?;
    if !(200..300).contains(&status) {
        return Err(format!("X's {}: {}", path.split('?').next().unwrap_or(path), refusal(status, &answer)));
    }
    Ok(answer)
}
