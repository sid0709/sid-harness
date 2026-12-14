//! A mission: what the person asked, the runs that work on it, and what every view of it shows. A host numbers
//! each change (`MissionEvent`), every view draws the same `MissionSnapshot` that `apply` builds from them, and
//! what the person does comes back as an `Intent` that `intend` turns into what the run is told. The desktop's
//! panel and Full Agent and the phone's simple and full views are views of the same missions
//! (docs/agent-core.md in the app).

mod intend;
mod protocol;
mod reduce;
#[cfg(test)]
mod tests;

pub use intend::{DetailReply, Effects, KeptDetail, KeptFact, MissionVault, Refusal, intend};
pub use protocol::*;
