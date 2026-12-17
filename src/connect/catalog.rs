//! The apps Connected Apps offers to connect through their own MCP servers (`catalog.json`):
//! each with its server's address, its name, a line and its group, as data. An entry is added only
//! after its server was checked: it answers a request with no token by 401, names its sign-in, does
//! PKCE with S256 and registers Sid by itself (dynamically, or by Sid's client document). The date
//! of that check is kept with the entry. An app Sid reaches with a skill of its own is not here.

use std::sync::OnceLock;

use serde::Deserialize;

/// One app of the catalog.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CatalogApp {
    pub id: String,
    pub title: String,
    /// One line, for the person, of what the app holds.
    pub summary: String,
    /// What the page's chips sort it by: `work`, `chat`, `developer` or `design`.
    pub category: String,
    /// The address of its MCP server.
    pub server: String,
    /// The page whose favicon is its icon.
    pub icon: String,
    /// A client registered for Sid by hand, for a server that registers none by itself.
    #[serde(default)]
    pub client: Option<String>,
    /// Every call that is no read is asked about, each time (an app that moves money).
    #[serde(default)]
    pub ask_each: bool,
    /// When its server was last checked.
    pub checked: String,
}

/// Every app of the catalog, in its order.
pub fn catalog() -> &'static [CatalogApp] {
    static CATALOG: OnceLock<Vec<CatalogApp>> = OnceLock::new();
    CATALOG.get_or_init(|| serde_json::from_str(include_str!("catalog.json")).expect("the catalog is the JSON it should be"))
}

/// The app of this id.
pub fn by_id(id: &str) -> Option<&'static CatalogApp> {
    catalog().iter().find(|app| app.id == id)
}

/// The app whose server is at this address, as a server kept by the platform names it: the same
/// address, but for a slash at its end.
pub fn for_address(address: &str) -> Option<&'static CatalogApp> {
    let address = address.trim().trim_end_matches('/');
    catalog().iter().find(|app| app.server.trim_end_matches('/').eq_ignore_ascii_case(address))
}
