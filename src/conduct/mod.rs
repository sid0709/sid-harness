//! One request from the chat, carried out (docs/agent-core.md §3.8 in the app): what the run tells the person, the
//! models it waits on, and the web search it asks while it gets ready. The conductor itself moves in from Sid's
//! desktop with H2.4.4.

pub mod options;
pub mod search;
pub mod watch;
