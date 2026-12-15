use crate::action::Kind;

use super::changes_page;

#[test]
fn read_only_runs_reading_and_moving_but_no_keys() {
    assert!(changes_page(&Kind::Key {
        keys: "Enter".into()
    }));
    for reading in [
        Kind::Navigate {
            url: "https://example.org/".into(),
        },
        Kind::Back,
        Kind::Read,
        Kind::Search {
            query: "rust".into(),
        },
        Kind::Wait { ms: 10 },
    ] {
        assert!(!changes_page(&reading));
    }
}
