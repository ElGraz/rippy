use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Serialize, Deserialize)]
pub struct Config {
    #[serde(default = "default_base_path")]
    pub base_path: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
}

fn default_base_path() -> PathBuf {
    std::env::var_os("XDG_MUSIC_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            let home = std::env::var_os("HOME").unwrap_or_else(|| "/tmp".into());
            PathBuf::from(home).join("Music")
        })
}

fn expand_tilde(input: &str, home: Option<&Path>) -> PathBuf {
    if let Some(home) = home {
        if input == "~" {
            return home.to_path_buf();
        }
        if let Some(rest) = input.strip_prefix("~/") {
            return home.join(rest);
        }
    }
    PathBuf::from(input)
}

fn non_empty_trimmed(s: Option<&str>) -> Option<&str> {
    s.map(str::trim).filter(|v| !v.is_empty())
}

impl Config {
    /// Returns the CD device path to use: CLI override takes precedence over
    /// `config.toml`, and empty/whitespace values fall back to autodetection (`None`).
    #[must_use]
    pub fn effective_device<'a>(&'a self, cli_override: Option<&'a str>) -> Option<&'a str> {
        non_empty_trimmed(cli_override).or_else(|| non_empty_trimmed(self.device.as_deref()))
    }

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

        let home = std::env::var_os("HOME").map(PathBuf::from);
        let config = Self {
            base_path: if trimmed.is_empty() {
                default_path
            } else {
                expand_tilde(trimmed, home.as_deref())
            },
            device: None,
        };

        let path = dirs
            .place_config_file("config.toml")
            .context("Failed to determine config file location")?;
        Self::save(&path, &config)?;
        Ok(config)
    }

    fn save(path: &Path, config: &Self) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).with_context(|| {
                format!("Failed to create config directory '{}'", parent.display())
            })?;
        }
        let serialized = toml::to_string_pretty(config)
            .context("Failed to serialize configuration to TOML")?;
        fs::write(path, serialized)
            .with_context(|| format!("Failed to write config file '{}'", path.display()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand_tilde_expands_home_prefix() {
        let home = Path::new("/home/alice");
        assert_eq!(expand_tilde("~", Some(home)), PathBuf::from("/home/alice"));
        assert_eq!(
            expand_tilde("~/Music", Some(home)),
            PathBuf::from("/home/alice/Music")
        );
        assert_eq!(
            expand_tilde("/mnt/music", Some(home)),
            PathBuf::from("/mnt/music")
        );
        assert_eq!(
            expand_tilde("~other/music", Some(home)),
            PathBuf::from("~other/music")
        );
        assert_eq!(expand_tilde("~/Music", None), PathBuf::from("~/Music"));
    }

    #[test]
    fn config_save_and_parse_roundtrip() {
        let tmp_dir = std::env::temp_dir().join(format!("rippy_cfg_{}", std::process::id()));
        let cfg_path = tmp_dir.join("nested").join("config.toml");

        let cfg = Config {
            base_path: PathBuf::from("/srv/music"),
            device: Some("/dev/sr1".to_string()),
        };
        Config::save(&cfg_path, &cfg).unwrap();

        let raw = fs::read_to_string(&cfg_path).unwrap();
        let parsed: Config = toml::from_str(&raw).unwrap();
        assert_eq!(parsed.base_path, PathBuf::from("/srv/music"));
        assert_eq!(parsed.device.as_deref(), Some("/dev/sr1"));

        let empty_parsed: Config = toml::from_str("").unwrap();
        assert!(!empty_parsed.base_path.as_os_str().is_empty());
        assert_eq!(empty_parsed.device, None);

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn config_parses_optional_device_field() {
        let without_device: Config = toml::from_str(r#"base_path = "/music""#).unwrap();
        assert_eq!(without_device.device, None);
        assert_eq!(without_device.effective_device(None), None);

        let empty_device: Config = toml::from_str(
            r#"
            base_path = "/music"
            device = "   "
            "#,
        )
        .unwrap();
        assert_eq!(empty_device.effective_device(None), None);

        let with_device: Config = toml::from_str(
            r#"
            base_path = "/music"
            device = "/dev/sr1"
            "#,
        )
        .unwrap();
        assert_eq!(with_device.effective_device(None), Some("/dev/sr1"));
    }

    #[test]
    fn cli_device_overrides_config_and_default() {
        let with_device = Config {
            base_path: PathBuf::from("/music"),
            device: Some("/dev/sr1".to_string()),
        };
        assert_eq!(
            with_device.effective_device(Some("/dev/cdrom")),
            Some("/dev/cdrom")
        );
        assert_eq!(with_device.effective_device(Some("  ")), Some("/dev/sr1"));

        let without_device = Config {
            base_path: PathBuf::from("/music"),
            device: None,
        };
        assert_eq!(
            without_device.effective_device(Some("/dev/sr0")),
            Some("/dev/sr0")
        );
    }
}
