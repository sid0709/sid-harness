use std::{collections::BTreeMap, sync::Mutex};

use super::*;

/// The platform's store, as a map: what it keeps, and whether it refuses.
#[derive(Default)]
struct Store {
    values: Mutex<BTreeMap<(String, String), String>>,
    refuse: Option<&'static str>,
}

impl KeyValues for Store {
    fn value(&self, name: &str, part: &str) -> Option<Zeroizing<String>> {
        self.values.lock().unwrap().get(&(name.into(), part.into())).cloned().map(Zeroizing::new)
    }
    fn set(&self, name: &str, part: &str, value: &str) -> bool {
        if self.refuse == Some(part) {
            return false;
        }
        self.values.lock().unwrap().insert((name.into(), part.into()), value.into());
        true
    }
    fn delete(&self, name: &str, part: &str) {
        self.values.lock().unwrap().remove(&(name.to_owned(), part.to_owned()));
    }
}

fn card(label: &str, sites: &[&str]) -> NewKey {
    NewKey { label: label.into(), kind: KeyKind::Card, sites: sites.iter().map(|site| site.to_string()).collect(), ..NewKey::default() }
}

fn values(pairs: &[(&str, &str)]) -> Vec<(String, Zeroizing<String>)> {
    pairs.iter().map(|(part, value)| (part.to_string(), Zeroizing::new(value.to_string()))).collect()
}

const VISA: &[(&str, &str)] = &[("number", "4242 4242 4242 4242"), ("expiry", "12/29"), ("cvc", "123"), ("holder", "Jane Doe")];

#[test]
fn an_entry_is_kept_without_its_values_and_its_values_in_the_platform_s_store() {
    let folder = tempfile::tempdir().unwrap();
    let store = Store::default();
    let entry = create(folder.path(), &store, card("Personal Visa", &["https://www.Shop.example/cart"]), &values(VISA), 5).unwrap();
    assert_eq!((entry.name.as_str(), entry.parts.len(), entry.ask), ("personal_visa", 4, KeyAsk::EveryTime));
    assert_eq!(entry.sites, ["www.shop.example"]);
    assert_eq!(store.value("personal_visa", "number").unwrap().as_str(), "4242 4242 4242 4242");
    let file = std::fs::read_to_string(path(folder.path())).unwrap();
    for value in ["4242", "12/29", "\"123\"", "Jane Doe"] {
        assert!(!file.contains(value), "{value} is in {file}");
    }
    let again = create(folder.path(), &store, card("Personal Visa", &[]), &values(VISA), 6).unwrap();
    assert_eq!(again.name, "personal_visa_2", "a key is never taken twice");
    assert_eq!(load(folder.path()).entries.len(), 2);
    delete(folder.path(), &store, "personal_visa").unwrap();
    assert!(store.value("personal_visa", "cvc").is_none() && load(folder.path()).get("personal_visa").is_none());
}

#[test]
fn a_card_that_could_be_none_a_missing_part_or_a_store_that_refuses_keeps_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let store = Store::default();
    let wrong = [("number", "4242 4242 4242 4241"), ("expiry", "12/29"), ("cvc", "123"), ("holder", "Jane")];
    assert!(create(folder.path(), &store, card("Visa", &[]), &values(&wrong), 1).unwrap_err().contains("not one a card could have"));
    assert!(create(folder.path(), &store, card("Visa", &[]), &values(&VISA[..3]), 1).unwrap_err().contains("holder"));
    assert!(create(folder.path(), &store, card("  ", &[]), &values(VISA), 1).is_err(), "a key needs a name");
    assert!(create(folder.path(), &store, card("Visa", &["not a site"]), &values(VISA), 1).is_err());
    let refusing = Store { refuse: Some("cvc"), ..Store::default() };
    assert!(create(folder.path(), &refusing, card("Visa", &[]), &values(VISA), 1).is_err());
    assert!(refusing.values.lock().unwrap().is_empty(), "the parts kept before are taken back out");
    assert!(load(folder.path()).entries.is_empty());
}

#[test]
fn a_key_is_used_on_an_https_page_of_its_sites_and_one_with_no_sites_is_asked_about_each_time() {
    let mut entry = KeyEntry { name: "visa".into(), sites: vec!["shop.example".into()], ask: KeyAsk::Never, ..KeyEntry::default() };
    assert!(entry.allows("https://pay.shop.example/checkout") && entry.allows("https://shop.example/"));
    assert!(!entry.allows("http://shop.example/") && !entry.allows("https://shop.example.evil.example/") && !entry.allows("https://evilshop.example/"));
    assert_eq!(entry.asks(), KeyAsk::Never);
    entry.sites.clear();
    assert!(entry.allows("https://anywhere.example/") && !entry.allows("about:blank"));
    assert_eq!(entry.asks(), KeyAsk::EveryTime, "a key for any site is asked about every time");
    assert_eq!(KeyKind::Token.default_ask(), KeyAsk::OncePerTask);
}

#[test]
fn where_a_key_is_used_and_how_often_it_was_are_kept() {
    let folder = tempfile::tempdir().unwrap();
    let store = Store::default();
    let token = NewKey { label: "Weather API".into(), kind: KeyKind::Token, http: true, ..NewKey::default() };
    let entry = create(folder.path(), &store, token, &values(&[("value", "sk-test")]), 1).unwrap();
    assert!(entry.http && entry.ask == KeyAsk::OncePerTask);
    set_use(folder.path(), "weather_api", &["api.weather.example".into()], KeyAsk::Never, true).unwrap();
    used(folder.path(), "weather_api", 9).unwrap();
    let kept = load(folder.path());
    let kept = kept.get("weather_api").unwrap();
    assert_eq!((kept.sites.clone(), kept.ask, kept.uses, kept.last_used_ms), (vec!["api.weather.example".to_string()], KeyAsk::Never, 1, Some(9)));
    assert!(set_use(folder.path(), "nothing", &[], KeyAsk::Never, false).is_err());
}

#[test]
fn a_key_s_tool_tells_where_and_how_it_types_and_never_its_value() {
    let entry = KeyEntry {
        name: "personal_visa".into(),
        label: "Personal Visa".into(),
        kind: KeyKind::Card,
        parts: KeyKind::Card.parts().iter().map(|part| part.to_string()).collect(),
        sites: vec!["shop.example".into()],
        ..KeyEntry::default()
    };
    let tool = &tools(std::slice::from_ref(&entry))[0];
    assert_eq!((tool.id.as_str(), tool.title.as_str(), tool.kind), ("key-personal_visa", "Key · Personal Visa", crate::resource::ResourceKind::Key));
    assert!(tool.description.contains("on shop.example only") && tool.description.contains("\"number\" | \"expiry\" | \"cvc\" | \"holder\""), "{}", tool.description);
    assert!(tool.description.contains("asked each time"));
    let entries = [entry];
    let used = use_of("key-personal_visa", r#"{"part":"cvc","element":12}"#, &entries).unwrap().unwrap();
    assert_eq!((used.part.as_str(), used.element, used.point), ("cvc", Some(12), None));
    assert!(use_of("key-personal_visa", r#"{"part":"pin","element":12}"#, &entries).unwrap().unwrap_err().contains("number, expiry, cvc, holder"));
    assert!(use_of("key-personal_visa", r#"{"part":"cvc"}"#, &entries).unwrap().is_err(), "a field is named");
    assert!(use_of("gmail-1", "{}", &entries).is_none(), "no key's tool");
    let text = KeyEntry { name: "door".into(), label: "Door code".into(), parts: vec!["value".into()], ..KeyEntry::default() };
    let one = use_of("key-door", r#"{"x":5,"y":7}"#, std::slice::from_ref(&text)).unwrap().unwrap();
    assert_eq!((one.part.as_str(), one.point), ("value", Some((5.0, 7.0))), "an entry of one part needs none named");
    assert_eq!(reference("door", "value"), "key:door.value");
    assert_eq!(parse_reference("key:door.value"), Some(("door", "value")));
}

#[test]
fn a_key_s_value_is_read_from_the_store_when_it_is_typed_and_held_to_be_taken_out_of_the_page() {
    let store = Store::default();
    store.set("door", "value", "4711-secret");
    let secrets = crate::secrets::Secrets::with_keys(std::sync::Arc::new(store));
    assert_eq!(secrets.get("key:door.value").as_deref(), Some("4711-secret"));
    assert_eq!(secrets.get("key:door.other"), None);
    assert_eq!(secrets.scrub_text("The code 4711-secret was typed."), "The code [private] was typed.");
    assert_eq!(format!("{secrets:?}"), "Secrets(1 held)");
}
