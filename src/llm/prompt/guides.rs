//! The parts of the instruction that only some pages and tasks need: how a form is filled in, how to sign in, how a script is written. Each
//! comes once, with the first look that calls for it (`run::guides`), and stands in the history from there on, past a fold too
//! (`history::kept`). Said to every step of every run they were a third of the instruction, and each helper of a task worked on in parts was
//! told them again.

use super::*;

/// One of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Guide {
    /// A page with fields to fill in: what counts as filled, what is answered without being told, what never is.
    Form,
    /// A page that asks for a sign-in: the ways to make one, in the order to try them.
    SignIn,
    /// Scripts, once a skill or a table calls for one.
    Script,
    /// A table that readers filled in from many pages.
    Table,
    /// Words read off the picture, where the map has nothing for them.
    Seen,
    /// A control the browser could read nothing from.
    Unreadable,
}

impl Guide {
    pub const ALL: [Guide; 6] = [Guide::Form, Guide::SignIn, Guide::Script, Guide::Table, Guide::Seen, Guide::Unreadable];

    /// What a run's state calls it by.
    pub fn name(self) -> &'static str {
        match self {
            Guide::Form => "form",
            Guide::SignIn => "sign-in",
            Guide::Script => "script",
            Guide::Table => "table",
            Guide::Seen => "seen",
            Guide::Unreadable => "unreadable",
        }
    }

    /// Its words for this run, filled in as the standing instruction is.
    pub fn text(self, task: &Task, profile: &Profile, config: &Config) -> String {
        let template = match self {
            Guide::Form => include_str!("../prompts/guides/form.md"),
            Guide::SignIn => include_str!("../prompts/guides/sign-in.md"),
            Guide::Script => include_str!("../prompts/guides/script.md"),
            Guide::Table => include_str!("../prompts/guides/table.md"),
            Guide::Seen => include_str!("../prompts/guides/seen.md"),
            Guide::Unreadable => include_str!("../prompts/guides/unreadable.md"),
        };
        render(template, &values(task, profile, config, false)).trim().to_string()
    }
}
