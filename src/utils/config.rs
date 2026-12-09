use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Serialize, Deserialize)]
pub struct Config {
    #[serde(default = "default_base_path")]
    pub base_path: PathBuf,
}

fn default_base_path() -> PathBuf {
    std::env::var_os("XDG_MUSIC_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let home = std::env::var_os("HOME").unwrap_or_else(|| "/tmp".into());
            PathBuf::from(home).join("Music")
        })
}

impl Config {
    pub fn load() -> Result<Self> {
        let dirs = xdg::BaseDirectories::with_prefix("rippy");

        if let Some(path) = dirs.find_config_file("config.toml") {
            let raw = fs::read_to_string(&path)
                .with_context(|| format!("Failed to read {}", path.display()))?;
            return toml::from_str(&raw)
                .with_context(|| format!("Failed to parse {}", path.display()));
        }

        let default_path = default_base_path();
        eprint!(
            "No config found. Where to save your music? (Default {})\n> ",
            default_path.display()
        );
        io::stderr().flush()?;

        let mut input = String::new();
        io::stdin().read_line(&mut input)?;
        let trimmed = input.trim();

        let config = Self {
            base_path: if trimmed.is_empty() {
                default_path
            } else {
                PathBuf::from(trimmed)
            },
        };

        let path = dirs.place_config_file("config.toml")?;
        Self::save(&path, &config)?;
        Ok(config)
    }

    fn save(path: &Path, config: &Self) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, toml::to_string_pretty(config)?)?;
        Ok(())
    }
}
