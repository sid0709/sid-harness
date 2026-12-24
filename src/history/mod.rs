//! What the run remembers: its own turns, folded behind a handoff summary when they pass the budget, and
//! the conversation of the chat that the next run starts from.

pub mod chat;
pub mod compact;
pub mod fold;
pub mod kept;
pub mod memory;
pub mod resume;
pub mod summary;
pub mod thread;
