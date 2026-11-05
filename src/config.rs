use std::{fs, path::PathBuf};

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};

use crate::theme;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Config {
    #[serde(default)]
    pub theme: Option<String>,
    #[serde(default)]
    pub printer: Option<String>,
    #[serde(default)]
    pub scan_device: Option<String>,
}

impl Config {
    pub fn load() -> Self {
        let path = config_path();
        let Ok(source) = fs::read_to_string(&path) else {
            return Self::default();
        };
        match serde_json::from_str(&source) {
            Ok(config) => config,
            Err(error) => {
                log::warn!("ignoring invalid config at {}: {error}", path.display());
                Self::default()
            }
        }
    }

    pub fn save(&self) -> Result<()> {
        let path = config_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).context("creating config directory")?;
        }
        let source = serde_json::to_string_pretty(self).context("serializing config")?;
        fs::write(path, source).context("writing config")
    }
}

pub fn config_path() -> PathBuf {
    theme::config_root().join("config.json")
}
