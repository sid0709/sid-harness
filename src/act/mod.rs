//! Doing and checking: what the model may ask the browser to do, and the checks that tell, without a model,
//! whether it worked, what a plan filled in, and what the task still needs.

pub mod action;
pub mod repl;
pub mod ask;
pub mod check;
pub(crate) mod fill;
pub mod keys;
pub mod ledger;
pub mod pasted;
pub mod pointcheck;
pub mod review;
pub mod todo;
pub mod verify;
