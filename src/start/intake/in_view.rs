//! The page the person has open as they ask (`understand_in_view`). The sheet is told of it and starts on it, as it is, by
//! giving its address back: a request about a site the person is signed in to then runs where they are signed in, on the
//! address the site uses for them. A run that loaded a site's best-known address in the person's tab instead ended on the
//! site's marketing page, signed out, and the page the person had open was gone.

/// The address of the page as the sheet is shown it: without what follows a "?" or a "#", which can hold what is the
/// person's alone (a search, a token, an email address).
pub(super) fn shown(address: &str) -> &str {
    address.split(['?', '#']).next().unwrap_or(address).trim()
}

/// What the sheet is told of the page: its title, when it has one, and its address.
pub(in crate::start) fn text(address: &str, title: &str) -> String {
    match title.trim() {
        "" => format!("Address: {}", shown(address)),
        title => format!("Title: {title}\nAddress: {}", shown(address)),
    }
}

/// Whether the sheet starts on the page: its start is the address it was shown, with or without a closing slash, in any
/// case.
pub(super) fn starts_on(address: &str, start: &str) -> bool {
    let key = |url: &str| url.trim().trim_end_matches('/').to_ascii_lowercase();
    key(shown(address)) == key(start)
}
