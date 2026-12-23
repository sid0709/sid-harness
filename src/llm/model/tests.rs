use super::*;
use crate::vault::Vault;

fn raw(json: &str) -> RawAction {
    serde_json::from_str(json).unwrap()
}

mod actions;
mod fill;
mod meant;
mod schema;
