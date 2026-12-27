//! A mission: what the person asked, the runs that work on it, and what every view of it shows. A host
//! (`MissionHost`) numbers each change (`MissionEvent`) and keeps it (`MissionStore`); every view draws the same
//! `MissionSnapshot` that `apply` builds from the changes; and what the person does comes back as an `Intent` that
//! `intend` turns into what the run is told. The desktop's panel and Full Agent and the phone's simple and full views
//! are views of the same missions (docs/agent-core.md in the app).

pub mod agenda;
pub mod board;
mod crew;
mod form;
mod guard;
mod host;
mod intend;
pub mod keeper;
mod made;
pub mod picture;
mod protocol;
mod reduce;
mod rounds;
pub mod runs;
mod sources;
mod store;
mod suggested;
pub mod talk;
mod told;
mod unkept;
#[cfg(test)]
mod tests;

pub use crew::{Crew, Piece, PieceId, PieceState};
pub use form::fill_in;
pub use guard::guarded;
pub use host::{MissionHost, MissionListener};
pub use keeper::Keeper;
pub use intend::{DetailReply, Effects, KeptDetail, KeptFact, MissionVault, Refusal, intend};
pub use made::MadeFile;
pub use protocol::*;
pub use store::{MissionStore, MissionSummary};
pub use told::{Teller, Told};
pub use unkept::Unkept;
