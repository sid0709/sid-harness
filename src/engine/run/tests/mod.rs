use super::*;
use crate::observe::Viewport;
use crate::ports::{ModelRequest, ModelResponse};

struct Fixed(&'static str);

impl Model for Fixed {
    fn complete(&self, _request: ModelRequest) -> Result<ModelResponse, Error> {
        Ok(ModelResponse { content: self.0.to_string(), ..Default::default() })
    }
    fn name(&self) -> &str {
        "fixed"
    }
}

fn look() -> Observation {
    Observation {
        screenshot: change::test_screenshot(80, 60, false),
        viewport: Viewport { width: 80, height: 60, ..Default::default() },
        ..Default::default()
    }
}


mod fill;
mod idle;
mod key_vault;
mod keys;
mod limits;
mod misfiled;
mod names;
mod questions;
mod loading;
mod recovery;
mod prefix;
mod provenance;
mod reading;
mod sign_in;
mod vault;

mod verification;
