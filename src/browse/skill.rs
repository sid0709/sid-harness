//! Native skill operations have no JavaScript binding. Only the built-in skill can
//! select the endpoint. Credentials and arbitrary URLs never cross this interface.
use serde_json::Value;


/// Only the built-in writer can issue this event. Invalidate before dispatch so
/// a later uncertain edit cannot leave an earlier verification in force.
#[derive(Clone, Debug)]
pub enum ResearchWrite {
    Started,
    Verified {
        url: String,
        rows: Vec<Vec<String>>,
        /// The column that tells the rows from one another.
        identity: usize,
        gaps: Vec<Value>,
    },
}

#[derive(Clone)]
pub enum SkillRequest {
    Diagnostic(Value),
    Research(ResearchWrite),
    /// A file of the chat for the skill to hand to its site, when it has no more than `most` bytes: `{name, media, bytes, data}`, with
    /// what is in it in base64. Where it is on the disk is not said.
    File { name: String, most: u64 },
    /// What a site gave, to be kept among the files of the chat: `{name, line}`, with the name it got.
    Keep { name: String, bytes: Vec<u8>, note: String },
    /// A call of the files tool (`work::tool`), by its arguments, for a script that makes a file and hands it on: what the tool says.
    Files(Value),
    /// A file the browser itself downloads, with its login and no tab, and keeps among the files of the chat: `{name, line, bytes}`; for
    /// a site that gives its files to no page.
    Download { url: String },
}
