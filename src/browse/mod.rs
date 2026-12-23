//! The run's browser over the platform's page (docs/agent-core.md H3 in the app). The platform gives the page and
//! nothing more (`Page`): it runs the page script, takes a picture, sends real input where it has it, goes where it is
//! told, and keeps the run's tabs. The run's browser is the harness's (`Tab`): it looks at the page (`Look`) and works
//! it over this port and at the run's pace (`Pace`), so every platform reads and works a page alike.

mod address;
mod frames;
mod look;
pub mod markdown;
mod pace;
mod port;
mod rest;
mod tab;
#[cfg(test)]
mod tests;

pub use address::{BLANK, web_address};
pub use look::{Look, scroll};
pub use pace::{Hand, Pace};
pub type Diagnostics = std::sync::Arc<dyn Fn(serde_json::Value) + Send + Sync>;
mod skill;
pub use skill::{ResearchWrite, SkillRequest};
pub use port::{Asked, ChildFrame, Download, Fetched, FileAsk, FileHandle, Frame, Input, MouseButton, MouseEvent, Navigation, Page, PageError, PageId, SessionFetch, Shot, SitePage, modifiers};
pub use tab::{Judge, Preview, Previews, Tab};
