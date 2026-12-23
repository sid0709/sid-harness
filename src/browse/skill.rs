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
}
