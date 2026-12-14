//! Which addresses the run works on: a web page (http or https, with a host and no user name in it), or the blank tab a
//! run starts from. The rule is the address bar's in Sid's app (`browser_core::web_address`), kept here for the run's
//! own pages so that every platform's run opens and reads the same ones.

use url::Url;

/// The blank tab's address: a look reads it as a page still loading.
pub const BLANK: &str = "about:blank";

/// `input` as the address the run would open, when it is one the run works on.
pub fn web_address(input: &str) -> Option<String> {
    if input == BLANK {
        return Some(BLANK.into());
    }
    let url = Url::parse(input).ok()?;
    if matches!(url.scheme(), "http" | "https") && url.has_host() && !has_credentials(&url) {
        Some(url.into())
    } else {
        None
    }
}

fn has_credentials(url: &Url) -> bool {
    !url.username().is_empty() || url.password().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_run_works_on_web_pages_and_the_blank_tab_only() {
        assert_eq!(web_address(BLANK).as_deref(), Some(BLANK));
        assert_eq!(web_address("https://example.org").as_deref(), Some("https://example.org/"));
        assert_eq!(web_address("http://example.org/a?b=c").as_deref(), Some("http://example.org/a?b=c"));
        assert!(web_address("file:///private").is_none());
        assert!(web_address("https://name:secret@example.org").is_none());
        assert!(web_address("chrome://settings").is_none());
        assert!(web_address("example.org").is_none());
    }
}
