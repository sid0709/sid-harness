//! The run's browser over the platform's page (docs/agent-core.md H3 in the app). The platform gives the page and
//! nothing more (`Page`): it runs the page script, takes a picture, sends real input where it has it, goes where it is
//! told, and keeps the run's tabs. The look at a page is the harness's (`Look`), over this port and at the run's pace
//! (`Pace`), so every platform reads a page alike; the actions on it (H3.4) come next.

mod address;
mod look;
pub mod markdown;
mod pace;
mod port;
#[cfg(test)]
mod tests;

pub use address::{BLANK, web_address};
pub use look::{Look, scroll};
pub use pace::Pace;
pub use port::{FileAsk, FileHandle, Frame, Input, MouseButton, MouseEvent, Navigation, Page, PageError, PageId, SessionFetch, modifiers};
