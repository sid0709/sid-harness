//! image-search (`imageSearch`): Google Images' results, fetched with the browser profile's cookies and no tab, read from the
//! data its page holds for each picture: the thumbnail and the picture itself with their sizes, the page it is on, its title,
//! the site, and its main colour.

use serde_json::{Value, json};

use super::text::{decode_entities, encode, json_after, number_arg, text_arg};
use super::{Ctx, Function, SiteSkill};

pub(super) static SKILL: SiteSkill = SiteSkill {
    name: "image-search",
    global: "imageSearch",
    sites: &["https://www.google.com"],
    pages: &["images.google.com"],
    sign_in: "",
    changes: None,
    functions: &[Function { name: "search", run: search }],
    prelude: "",
    app: None,
};

/// The search's filters, as Google Images' own address writes them (`tbs`).
fn filters(opts: Option<&Value>) -> Result<(Vec<String>, Option<String>), String> {
    let field = |name: &str| opts.and_then(|opts| opts.get(name)).and_then(Value::as_str);
    let mut tbs = Vec::new();
    match field("size") {
        None => {}
        Some("large") => tbs.push("isz:l".to_string()),
        Some("medium") => tbs.push("isz:m".into()),
        Some("icon") => tbs.push("isz:i".into()),
        Some(other) => return Err(format!("size is large, medium or icon, not {other:?}")),
    }
    match field("color") {
        None => {}
        Some("transparent") => tbs.push("ic:trans".into()),
        Some(color) if ["black", "blue", "brown", "gray", "green", "orange", "pink", "purple", "red", "teal", "white", "yellow"].contains(&color) => tbs.push(format!("ic:specific,isc:{color}")),
        Some(other) => return Err(format!("{other:?} is not a colour Google Images filters by")),
    }
    match field("type") {
        None => {}
        Some(kind @ ("animated" | "clipart" | "lineart")) => tbs.push(format!("itp:{kind}")),
        Some(other) => return Err(format!("type is animated, clipart or lineart, not {other:?}")),
    }
    match field("license") {
        None => {}
        Some("creativeCommons") => tbs.push("il:cl".into()),
        Some("commercial") => tbs.push("il:ol".into()),
        Some(other) => return Err(format!("license is creativeCommons or commercial, not {other:?}")),
    }
    match field("time") {
        None => {}
        Some(time @ ("day" | "week" | "month" | "year")) => tbs.push(format!("qdr:{}", &time[..1])),
        Some(other) => return Err(format!("time is day, week, month or year, not {other:?}")),
    }
    let safe = match field("safeSearch") {
        None => None,
        Some(safe @ ("active" | "off")) => Some(safe.to_string()),
        Some(other) => return Err(format!("safeSearch is active or off, not {other:?}")),
    };
    Ok((tbs, safe))
}

/// `imageSearch.search(query, {limit, safeSearch, size, color, type, license, time})`: `[{title, sourceName, pageUrl, imageUrl,
/// thumbnailUrl, width, height, dominantColor, licensable}]`.
fn search(ctx: &mut Ctx<'_>, args: &[Value]) -> Result<Value, String> {
    let query = text_arg(args.first(), "the query")?;
    let opts = args.get(1);
    let limit = number_arg(opts.and_then(|opts| opts.get("limit")), "limit", 20)? as usize;
    let (tbs, safe) = filters(opts)?;
    let mut url = format!("https://www.google.com/search?q={}&udm=2&hl=en", encode(query));
    if !tbs.is_empty() {
        url.push_str(&format!("&tbs={}", encode(&tbs.join(","))));
    }
    if let Some(safe) = safe {
        url.push_str(&format!("&safe={safe}"));
    }
    let page = ctx.get(&url)?.expect_ok("Google Images")?;
    let licensed = tbs.iter().any(|filter| filter.starts_with("il:"));
    let mut found = results(&page.text, licensed);
    if found.is_empty() {
        let why = if page.text.contains("/sorry/") || page.text.contains("unusual traffic") { "Google asks for a check first" } else { "its page held no picture this skill can read" };
        return Err(format!("Google Images gave nothing for {query:?} ({why}): open https://www.google.com/search?udm=2&q={} in a tab and read it there.", encode(query)));
    }
    found.truncate(limit);
    Ok(Value::Array(found))
}

/// A picture's address as its page writes it in a script: `=` for `=`, `&` for `&`.
fn unescape(address: &str) -> String {
    address.replace("\\u003d", "=").replace("\\u0026", "&").replace("\\/", "/")
}

/// The pictures the page holds: each a thumbnail `["https://encrypted-tbn…",height,width]` with the picture itself right after
/// it, `["https://…",height,width]`, and its page, title and site in the `"2003"` part that follows.
pub(super) fn results(page: &str, licensed: bool) -> Vec<Value> {
    let marker = "[\"https://encrypted-tbn";
    let starts: Vec<usize> = page.match_indices(marker).map(|(at, _)| at).collect();
    let mut found: Vec<Value> = Vec::new();
    for (index, at) in starts.iter().enumerate() {
        let end = starts.get(index + 1).copied().unwrap_or(page.len());
        let part = &page[*at..end];
        let Some(thumb_end) = super::text::closing(part) else { continue };
        let Ok(thumb) = serde_json::from_str::<Value>(&part[..thumb_end]) else { continue };
        let after = part[thumb_end..].trim_start_matches(',');
        let Some(original_end) = super::text::closing(after) else { continue };
        let Ok(original) = serde_json::from_str::<Value>(&after[..original_end]) else { continue };
        let (Some(thumbnail), Some(image)) = (thumb[0].as_str(), original[0].as_str()) else { continue };
        if !image.starts_with("http") {
            continue;
        }
        let about = json_after(part, "\"2003\":").unwrap_or(Value::Null);
        let page_url = about[2].as_str().map(unescape).unwrap_or_default();
        if page_url.is_empty() || found.iter().any(|known| known["imageUrl"] == unescape(image)) {
            continue;
        }
        let mut entry = json!({
            "title": decode_entities(about[3].as_str().unwrap_or_default()),
            "pageUrl": page_url,
            "imageUrl": unescape(image),
            "thumbnailUrl": unescape(thumbnail),
            "width": original[2],
            "height": original[1],
        });
        if let Some(site) = about[12].as_str().filter(|site| !site.is_empty()) {
            entry["sourceName"] = json!(decode_entities(site));
        }
        if let Some(color) = part.find("\"rgb(").and_then(|at| part[at + 1..].split('"').next()) {
            entry["dominantColor"] = json!(color);
        }
        if licensed {
            entry["licensable"] = json!(true);
        }
        found.push(entry);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skillset::testing::{FakeSite, call};

    fn picture(n: u32) -> String {
        format!(
            r#"[1,[0,"doc{n}",["https://encrypted-tbn0.gstatic.com/images?q=tbn:{n}&s",183,275],["https://example.com/pictures/{n}.jpg",1080,1620],null,0,"rgb(192,198,224)",null,0,{{"2003":[null,"t{n}","https://example.com/story/{n}","Picture &amp; story {n}",null,null,null,null,null,null,null,null,"Example News"]}}]]"#
        )
    }

    #[test]
    fn the_pictures_are_read_from_the_data_googles_page_holds_with_the_filters_in_its_address() {
        let page = format!("<html><script>var data=[{},{},{}];</script></html>", picture(1), picture(2), picture(3));
        let mut site = FakeSite::new().get("https://www.google.com/search?q=max%20verstappen&udm=2&hl=en&tbs=isz%3Al%2Cic%3Aspecific%2Cisc%3Ared%2Cil%3Acl&safe=active", 200, &page);
        let found = call(&SKILL, "search", &[json!("max verstappen"), json!({"limit": 2, "size": "large", "color": "red", "license": "creativeCommons", "safeSearch": "active"})], &mut site).unwrap();
        assert_eq!(found[0], json!({"title": "Picture & story 1", "pageUrl": "https://example.com/story/1", "imageUrl": "https://example.com/pictures/1.jpg", "thumbnailUrl": "https://encrypted-tbn0.gstatic.com/images?q=tbn:1&s", "width": 1620, "height": 1080, "sourceName": "Example News", "dominantColor": "rgb(192,198,224)", "licensable": true}));
        assert_eq!(found.as_array().unwrap().len(), 2);
    }

    #[test]
    fn a_page_with_nothing_to_read_or_a_wrong_filter_says_so() {
        let mut site = FakeSite::new().get("https://www.google.com/search", 200, "<html>Our systems have detected unusual traffic</html>");
        assert!(call(&SKILL, "search", &[json!("cats")], &mut site).unwrap_err().contains("asks for a check"));
        assert!(call(&SKILL, "search", &[json!("cats"), json!({"size": "huge"})], &mut site).unwrap_err().contains("size is large"));
    }
}
