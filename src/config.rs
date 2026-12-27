//! Settings, kept in a small TOML file. API keys are never stored: only the
//! name of the environment variable that holds one.

use std::{fs, path::PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// `vendor/model`, such as `ollama/qwen3:8b`.
    pub model: String,
    /// Optional separate model for grading. Empty uses `model`.
    pub judge_model: String,
    /// Optional custom endpoint.
    pub base_url: String,
    /// Optional variable to read the key from, instead of the vendor's own.
    pub api_key_env: String,
    pub max_tokens: u64,
    /// Ring the terminal bell when someone interrupts you.
    pub bell: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            model: String::new(),
            judge_model: String::new(),
            base_url: String::new(),
            api_key_env: String::new(),
            max_tokens: 8000,
            bell: true,
        }
    }
}

impl Config {
    pub fn path() -> Result<PathBuf> {
        if let Some(path) = std::env::var_os("HEISENBUG_CONFIG") {
            return Ok(path.into());
        }
        let dir = dirs::config_dir().context("no config directory on this system")?;
        Ok(dir.join("heisenbug").join("config.toml"))
    }

    pub fn load() -> Result<Self> {
        let path = Self::path()?;
        match fs::read_to_string(&path) {
            Ok(text) => {
                toml::from_str(&text).with_context(|| format!("invalid {}", path.display()))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e).with_context(|| format!("cannot read {}", path.display())),
        }
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::path()?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        fs::write(&path, toml::to_string_pretty(self)?)
            .with_context(|| format!("cannot write {}", path.display()))
    }
}
