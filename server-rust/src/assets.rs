//! Identity shared by independently exported collision and environment resources.
use crate::CLIENT_BUILD;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct MapIdentity {
    pub client_build: String,
    pub map: String,
}

impl MapIdentity {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.client_build != CLIENT_BUILD {
            return Err("unsupported resource client build");
        }
        if self.map.is_empty()
            || self.map.len() > 96
            || !self
                .map
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
        {
            return Err("invalid resource map identity");
        }
        Ok(())
    }
}
