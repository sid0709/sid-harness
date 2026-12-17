//! A skill as one of the person's apps, for Settings > Connected Apps (`connect`): what the page calls it, the line under
//! it, where it is listed, the page whose icon is its own, the cookies that show Sid holds a login for its site, and the
//! call that names who is signed in. Each is the skill's own to declare, as its sites are: the agent's logic names no site.

use super::{Ctx, SKILLS, SiteSkill};

/// The part of the page an app is listed in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    /// Google's apps, which one Google sign-in connects.
    Google,
    /// The other sites the browser signs in to.
    SignedIn,
}

/// What the page's chips sort an app by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Google,
    Chat,
    Work,
    Developer,
    Design,
}

impl Category {
    /// The word the snapshot carries for it.
    pub fn id(self) -> &'static str {
        match self {
            Category::Google => "google",
            Category::Chat => "chat",
            Category::Work => "work",
            Category::Developer => "developer",
            Category::Design => "design",
        }
    }
}

/// A call that names who is signed in to a site, with no page. Apps that share a login share one, and it is made once.
pub struct Account {
    /// The skill whose sites the call reaches.
    pub skill: &'static SiteSkill,
    /// Who is signed in, in the words the page shows (an address, a workspace): none when the site says no one is.
    pub run: fn(&mut Ctx<'_>) -> Result<Vec<String>, String>,
}

/// A skill as an app the person connects by signing in to its site.
pub struct App {
    /// What the page calls it.
    pub title: &'static str,
    /// One line, for the person, of what the agent does with it.
    pub summary: &'static str,
    pub group: Group,
    pub category: Category,
    /// The page whose favicon is the app's icon.
    pub icon: &'static str,
    /// The cookies whose presence shows that Sid holds a login: an address the cookie is sent to, and the cookie's name.
    /// Any one of them is enough.
    pub signed_in: &'static [(&'static str, &'static str)],
    /// The call that names who is signed in, where one works with no page: none where only a page could tell.
    pub account: Option<&'static Account>,
}

/// Every skill that is an app, in the order of the skills.
pub fn apps() -> impl Iterator<Item = (&'static SiteSkill, &'static App)> {
    SKILLS.iter().filter_map(|skill| skill.app.as_ref().map(|app| (*skill, app)))
}
