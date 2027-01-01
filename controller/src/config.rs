use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use anyhow::ensure;

#[derive(Deserialize)]
#[derive(Serialize)]
pub struct Config {
    pub bind_address: String,
    pub update_url: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            bind_address: "[::]:5432".to_string(),
            update_url: "https://spotiled.pl/controller".to_string(),
        }
    }
}

pub fn create_default(path: &Path) -> anyhow::Result<Config> {
    ensure!(!path.exists(), "config already exists");
    let cfg = Config::default();
    fs::write(path, serde_json::to_string(&cfg)?)?;
    Ok(cfg)
}

pub fn load(path: &Path) -> anyhow::Result<Config> {
    if !path.exists() {
        log::warn!("No config file at {}, using defaults", path.display());
        return Ok(Config::default());
    }
    let contents = fs::read_to_string(path)?;
    let config: Config = toml::from_str(&contents)?;
    Ok(config)
}
