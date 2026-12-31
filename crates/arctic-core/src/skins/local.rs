//! Local overrides belong to the launcher profile. Never use stored IDs as paths.
use crate::{
    Result,
    storage::{load_json, save_json},
};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalLook {
    pub skin: Option<String>,
    pub cape: Option<String>,
}

impl LocalLook {
    pub fn load(root: &Path) -> Result<Self> {
        Ok(load_json(&root.join("local-look.json"))?.unwrap_or_default())
    }

    pub fn save(&self, root: &Path) -> Result<()> {
        save_json(&root.join("local-look.json"), self)
    }

    pub(super) fn for_library(dir: &Path) -> Self {
        dir.parent()
            .and_then(|root| Self::load(root).ok())
            .unwrap_or_default()
    }
}
