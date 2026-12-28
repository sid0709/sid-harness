//! Pages in the shape Google gave them on 2026-12-28, cut to what is read, with made-up words.

use serde_json::{Value, json};

use super::*;
use crate::skillset::testing::{FakeSite, call};

/// A result as the page writes it: the link with its heading, the site's name and way, the same again for the menu beside it, and
/// the words of the page.
fn result(url: &str, title: &str, site: &str, words: &str) -> String {
    format!(
        r##"<div class="MjjYud"><div data-hveid="CA"><div class="yuRUbf"><span><a class="zReHs" href="{url}" ping="/url?sa=t&amp;url={url}"><h3 class="LC20lb">{title}</h3><br><div><span><img src="data:image/png;base64,iVBO"></span><div><span class="VuuXrf">{site}</span></div><div><cite>https://site.example<span> › a › b</span></cite></div></div></a></span><div class="B6fmyf"><div><span class="VuuXrf">{site}</span></div><div><cite>https://site.example<span> › a › b</span></cite></div></div></div><div class="kb0PBd" data-snf="nke7rc" data-sncf="1"><div class="VwiC3b">{words}<a class="vzmbzf" href="{url}#:~:text=x"><span>Read more</span></a></div></div></div></div>"##
    )
}

fn page(top: &str, results: &str) -> String {
    format!(
        r##"<html><head><title>q - Google Search</title><script>var a = "/sorry/index"; if (1 < 2) document.write("<script><h3>no</h3>");</script></head><body><div id="rcnt"><g-bar style="display:none"><div>Copied</div></g-bar><div id="tads"><a href="https://ads.example/"><h3>Sponsored thing</h3></a></div>{top}<div id="center_col"><div id="search"><div id="rso"><h2>Web results</h2>{results}</div></div><div id="botstuff"><a href="https://after.example/"><h3>Below the results</h3></a><a id="pnnext" href="/search?start=10">Next</a></div></div></div></body></html>"##
    )
}

fn sent(site: &FakeSite) -> Vec<&str> {
    site.sent().iter().map(|call| call.url.as_str()).collect()
}

#[test]
fn the_results_are_given_once_each_with_their_day_and_without_ads_or_buttons() {
    let list = [
        result("https://a.example/one", "The first &amp; best", "A Example", "<span><span>Nov 10, 2025</span> — </span><span><em>One</em> was made on October 7, delivering ...</span>"),
        result("https://b.example/two/", "Second", "B Example", "<span>No day here — but a dash. ...</span>"),
        result("https://b.example/two", "Second again", "B Example", "<span>Twice</span>"),
        r##"<div data-text-ad="1"></div>"##.to_string() + &result("https://ad.example/", "An ad", "Ad", "<span>Buy</span>"),
        result("/url?q=https://c.example/three%3Fx%3D1&amp;sa=U", "Third", "C · r/Example", "<span><span>2 months ago</span> — </span>Words"),
        r##"<table><tr><td><h3 class="r"><a href="https://a.example/part">A part of the first</a></h3></td></tr></table>"##.to_string(),
    ];
    let mut site = FakeSite::new().get("https://www.google.com/search?q=one%20two&hl=en&udm=14", 200, &page("", &list.concat()));
    let found = call(&SKILL, "search", &[json!("one two")], &mut site).unwrap();
    assert_eq!(
        found,
        json!({"count": 3, "page": 1, "hasMore": true, "results": [
            {"title": "The first & best", "url": "https://a.example/one", "site": "A Example", "snippet": "One was made on October 7, delivering ...", "date": "2025-11-10"},
            {"title": "Second", "url": "https://b.example/two/", "site": "B Example", "snippet": "No day here — but a dash. ..."},
            {"title": "Third", "url": "https://c.example/three?x=1", "site": "C · r/Example", "snippet": "Words", "date": "2 months ago"},
        ]})
    );
    assert!(site.pages_run().is_empty(), "no page is opened when the request alone gives the results");
    assert_eq!(call(&SKILL, "search", &[json!({"query": "one two", "limit": 1})], &mut site).unwrap()["count"], 1);
}

#[test]
fn googles_filters_go_into_the_address_and_a_wrong_one_is_refused_before_anything_is_sent() {
    let mut site = FakeSite::new().get("https://www.google.com/", 200, &page("", &result("https://a.example/", "A", "A", "a")));
    let ask = |options: Value, site: &mut FakeSite| call(&SKILL, "search", &[json!("red panda"), options], site);
    ask(json!({"past": "week", "country": "DE", "language": "de", "page": 3}), &mut site).unwrap();
    ask(json!({"exact": true, "site": "https://zoo.example/", "after": "2026-01-01"}), &mut site).unwrap();
    assert_eq!(sent(&site), [
        "https://www.google.com/search?q=red%20panda&hl=en&udm=14&tbs=qdr:w&gl=de&lr=lang_de&start=20",
        "https://www.google.com/search?q=%22red%20panda%22%20site%3Azoo.example%20after%3A2026-01-01&hl=en&udm=14",
    ]);
    for (options, why) in [(json!({"past": "decade"}), "past is hour, day, week"), (json!({"country": "Germany"}), "two letters")] {
        assert!(ask(options, &mut site).unwrap_err().contains(why));
    }
    assert!(call(&SKILL, "search", &[json!({"past": "week"})], &mut site).unwrap_err().contains("googleSearch.search(\"red panda\""));
    assert_eq!(site.sent().len(), 2);
}

#[test]
fn the_news_have_their_paper_and_the_time_the_page_holds() {
    let item = |id: &str, url: &str, paper: &str, title: &str, seconds: u64| {
        format!(r##"<div data-hveid="CB"><div data-news-cluster-id="1" data-news-doc-id="{id}" data-hveid="CA"><a jsname="Y" href="{url}"><div><img src="IMG"></div><div><span>{paper}</span></div><div class="n0jPhd" aria-level="3" role="heading" style="x">{title}</div><div class="UqSP2b">The first words of it...</div><span class="wXEDqf">.</span><div><span data-ts="{seconds}">6 days ago</span></div></a></div></div>"##)
    };
    let html = format!(r##"<div id="rso">{}{}</div><div id="botstuff">Next</div>"##, item("x", "https://news.example/1", "The Paper", "Pandas &#39;return&#39;", 1_797_929_685), item("y", "https://news.example/2", "Other", "More", 1_797_900_000));
    let mut site = FakeSite::new().get("https://www.google.com/search?q=pandas&hl=en&tbm=nws&tbs=qdr:w", 200, &html);
    let found = call(&SKILL, "search", &[json!("pandas"), json!({"news": true, "past": "past week"})], &mut site).unwrap();
    assert_eq!(found["results"][0], json!({"title": "Pandas 'return'", "url": "https://news.example/1", "site": "The Paper", "snippet": "The first words of it...", "date": "2026-12-22T08:54:45Z"}));
    assert_eq!((found["count"].as_u64(), &found["results"][1]["site"], &found["hasMore"]), (Some(2), &json!("Other"), &json!(false)));
}

#[test]
fn what_google_answers_above_its_results_comes_when_it_is_asked_for() {
    let top = r##"<div class="x" id="Odp5De"><div>AI Overview</div><style>.a{b:c}</style><p>It was made on [Highlight start]October 7, 2025[Highlight end].</p><span>It is <span style="display:inline">41</span><span style="display: none">5<span>x</span></span>&deg; there.</span><div>Mon</div><div>41°</div><div>12 PM</div><div>3 PM</div><div>Tue</div><div>41°</div><div>Show more</div><p>It was made on October 7, 2025.</p><!-- hidden --></div>"##;
    let list = format!(r##"<div>People also ask</div><div>Is it fast?</div>{}"##, result("https://a.example/", "A", "A", "a"));
    let mut site = FakeSite::new().get("https://www.google.com/search?q=when&hl=en", 200, &page(top, &list));
    let found = call(&SKILL, "search", &[json!("when"), json!({"answer": true})], &mut site).unwrap();
    assert_eq!((found["answer"].as_str(), found["count"].as_u64()), (Some("It was made on October 7, 2025.\nIt is 41° there.\nMon · 41° · Tue · 41°"), Some(1)));
    assert!(call(&SKILL, "search", &[json!("when")], &mut site).unwrap().get("answer").is_none());
}

#[test]
fn a_page_with_no_results_is_opened_out_of_sight_and_a_human_check_is_said_and_left() {
    // Google wants its page's own scripts run: a page out of sight gives the results.
    let shown = page("", &result("https://a.example/", "A", "A", "a"));
    let mut site = FakeSite::new().get("https://www.google.com/search", 200, "<html><noscript>enable javascript</noscript></html>").page("https://www.google.com", {
        let mut looks = 0;
        move |_| {
            looks += 1;
            if looks == 1 { Err("The page changed.".into()) } else { Ok(json!({"html": shown.clone()})) }
        }
    });
    assert_eq!(call(&SKILL, "search", &[json!("a")], &mut site).unwrap()["count"], 1);
    assert_eq!((site.pages_run().len(), site.pages_run()[0].path.as_str()), (2, "/search?q=a&hl=en&udm=14"), "a page that loads itself anew is looked at once more");
    // Nothing matched: that is an answer, and no page is opened for it.
    let mut site = FakeSite::new().get("https://www.google.com/search", 200, "<div id=\"rso\"></div><p>Your search - <b>a</b> - did not match any documents.</p>");
    let found = call(&SKILL, "search", &[json!("a")], &mut site).unwrap();
    assert!(found["count"] == 0 && found["note"].as_str().unwrap().contains("found nothing") && site.pages_run().is_empty(), "{found}");
    // A human check, in the answer or on the page.
    let mut site = FakeSite::new().get("https://www.google.com/search", 429, "Our systems have detected unusual traffic");
    let error = call(&SKILL, "search", &[json!("a")], &mut site).unwrap_err();
    assert!(error.contains("human check") && error.contains("in a tab, where the person") && site.pages_run().is_empty(), "{error}");
    let mut site = FakeSite::new().get("https://www.google.com/search", 200, "<html></html>").page("https://www.google.com", |_| Ok(json!({"check": true})));
    assert!(call(&SKILL, "search", &[json!("a")], &mut site).unwrap_err().contains("human check"));
    let mut site = FakeSite::new().get("https://www.google.com/search", 200, "<html></html>").page("https://www.google.com", |_| Ok(json!({"elsewhere": "consent.google.com"})));
    let error = call(&SKILL, "search", &[json!("a")], &mut site).unwrap_err();
    assert!(error.contains("consent.google.com") && error.contains("open https://www.google.com/search?q=a"), "{error}");
}

#[test]
fn a_day_said_as_days_ago_is_the_day_it_was() {
    let today = Date::from_calendar_date(2026, Month::December, 28).unwrap();
    assert_eq!(dated("6 days ago — Words — more", today), (Some("2026-12-22".into()), "Words — more".into()));
    assert_eq!(dated("3 hours ago — Words", today).0.as_deref(), Some("2026-12-28"));
    assert_eq!(dated("7 Oct 2025 — Words", today).0.as_deref(), Some("2025-10-07"));
    assert_eq!(dated("A name — Words", today), (None, "A name — Words".into()));
}
