//! What Sid would remember of what the person said, as a mission shows it until they say yes or no (the app's
//! docs/agent-asks.md §6.3).

use serde::{Deserialize, Serialize};

use crate::memories::{
    Kind,
    suggested::{Op, Waiting, Weighed},
};

/// What the last run left for the person to say yes to, or to be told. It asks nothing of the run and holds nothing up. It
/// stands until it is answered or the next request is sent; what is still open then waits in the Memory Vault.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Suggested {
    pub memories: Vec<SuggestedMemory>,
    /// Something they said looks like a secret, and is not kept as a memory: it belongs in the Key Vault.
    pub secret: bool,
    /// The Memory Vault holds as many memories as it can, and something was left out.
    pub full: bool,
    /// They turned suggestions down three times in a row: they are offered to stop them (`Intent::StopSuggesting`).
    pub stop: bool,
    /// When they last said yes to one of these, in milliseconds since 1970: a view says that it was saved for a moment.
    pub kept_ms: Option<u64>,
}

/// One change that waits for the person's yes: something to keep, a change to a memory, or one to forget (`op`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SuggestedMemory {
    /// What `Intent::Remember` calls it.
    pub id: String,
    pub op: Op,
    pub kind: Kind,
    /// The sentence as it would be kept, or the one to forget.
    pub text: String,
    /// The words that the memory it changes or forgets has now; empty for a new one.
    pub old: String,
    /// The one site it is about; empty when it holds everywhere.
    pub site: String,
    /// The person's words it comes from, cut short.
    pub words: String,
    /// The mission it was said in, and when.
    pub chat: String,
    pub at_ms: u64,
}

impl From<Waiting> for SuggestedMemory {
    fn from(Waiting { suggestion, old }: Waiting) -> Self {
        SuggestedMemory {
            id: suggestion.id,
            op: suggestion.op,
            kind: suggestion.kind,
            text: suggestion.text,
            old,
            site: suggestion.site,
            words: suggestion.words,
            chat: suggestion.chat,
            at_ms: suggestion.at_ms,
        }
    }
}

impl Suggested {
    /// What a run came to, beside what was done at once; none when there is nothing to say.
    pub fn of(weighed: Weighed) -> Option<Suggested> {
        let suggested = Suggested {
            memories: weighed.suggested.into_iter().map(SuggestedMemory::from).collect(),
            secret: weighed.secret,
            full: weighed.full,
            stop: weighed.stop,
            kept_ms: None,
        };
        (!suggested.is_empty()).then_some(suggested)
    }

    /// Whether there is nothing left to ask or to tell.
    pub fn is_empty(&self) -> bool {
        self.memories.is_empty() && !self.secret && !self.full && self.kept_ms.is_none()
    }
}
