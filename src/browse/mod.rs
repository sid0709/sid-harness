//! The run's browser over the platform's page (docs/agent-core.md H3 in the app). The platform gives the page and
//! nothing more (`Page`): it runs the page script, takes a picture, sends real input where it has it, goes where it is
//! told, and keeps the run's tabs. The look at a page (H3.3) and the actions on it (H3.4) are the harness's, over this
//! port, so every platform reads and works a page alike.

mod port;
#[cfg(test)]
mod tests;

pub use port::{FileAsk, FileHandle, Frame, Input, MouseButton, MouseEvent, Navigation, Page, PageError, PageId, SessionFetch};
