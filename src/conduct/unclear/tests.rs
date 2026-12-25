use super::does;
use crate::action::Kind;

#[test]
fn going_somewhere_and_looking_is_not_doing() {
    let script = |write: bool, allowed: &[&str]| Kind::Eval {
        origin: "https://example.org".into(),
        source: "1".into(),
        write,
        skills: Vec::new(),
        allowed: allowed.iter().map(|skill| (*skill).to_owned()).collect(),
    };
    let new_tab = Kind::NewTab { url: "https://example.org/".into(), background: false };
    for looks in [Kind::Navigate { url: "https://example.org/".into() }, Kind::Read, Kind::Back, Kind::Wait { ms: 10 }, new_tab, script(false, &[])] {
        assert!(!does(&looks), "{looks:?}");
    }
    for acts in [Kind::Key { keys: "Enter".into() }, Kind::Download { url: "https://example.org/a.pdf".into() }, script(true, &[]), script(false, &["notes"])] {
        assert!(does(&acts), "{acts:?}");
    }
}
