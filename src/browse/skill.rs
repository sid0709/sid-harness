//! Native skill operations have no JavaScript binding. Only the built-in skill can
//! select the endpoint. Credentials and arbitrary URLs never cross this interface.
use serde_json::Value;

#[derive(Clone)]
pub enum SheetRequest {
    Available,
    Linked {
        email: String,
    },
    Create {
        email: String,
        body: Value,
    },
    Read {
        email: String,
        id: String,
        body: Value,
    },
    Update {
        email: String,
        id: String,
        body: Value,
    },
}

pub type SheetProvider = Box<dyn Fn(&SheetRequest) -> Result<Value, String> + Send + Sync>;

/// Only the built-in writer can issue this event. Invalidate before dispatch so
/// a later uncertain edit cannot leave an earlier verification in force.
#[derive(Clone, Debug)]
pub enum ResearchWrite {
    Started,
    Verified {
        url: String,
        rows: Vec<Vec<String>>,
        company: usize,
        gaps: Vec<Value>,
    },
}

#[derive(Clone)]
pub enum SkillRequest {
    Sheets(SheetRequest),
    Diagnostic(Value),
    Research(ResearchWrite),
}
