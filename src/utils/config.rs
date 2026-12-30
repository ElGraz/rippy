use anyhow::{Context, Result, anyhow};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};

use crate::utils::naming::{
    DEFAULT_DISC_PATH_PATTERN, DEFAULT_TRACK_FILENAME_PATTERN, NamingPatterns,
};

#[derive(Debug, Serialize, Deserialize)]
pub struct Config {
    #[serde(default = "default_base_path")]
    pub base_path: PathBuf,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disc_path_pattern: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track_filename_pattern: Option<String>,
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

fn parse_config(raw: &str, home: Option<&Path>) -> Result<Config> {
    let mut config: Config = toml::from_str(raw)?;
    if let Some(base_str) = config.base_path.to_str() {
        config.base_path = expand_tilde(base_str, home);
    }
    config.naming_patterns().validate()?;
    Ok(config)
}

fn prompt_base_path<R: BufRead, W: Write>(
    reader: &mut R,
    writer: &mut W,
    default_path: PathBuf,
    home: Option<&Path>,
) -> Result<PathBuf> {
    write!(
        writer,
        "No config found. Where to save your music? (Default {})\n> ",
        default_path.display()
    )?;
    writer.flush()?;

    let mut input = String::new();
    let bytes_read = reader.read_line(&mut input)?;
    if bytes_read == 0 {
        return Err(anyhow!("Unexpected end of input."));
    }
    let trimmed = input.trim();

    Ok(if trimmed.is_empty() {
        default_path
    } else {
        expand_tilde(trimmed, home)
    })
}

impl Config {
    /// Returns the CD device path to use: CLI override takes precedence over
    /// `config.toml`, and empty/whitespace values fall back to autodetection (`None`).
    #[must_use]
    pub fn effective_device<'a>(&'a self, cli_override: Option<&'a str>) -> Option<&'a str> {
        non_empty_trimmed(cli_override).or_else(|| non_empty_trimmed(self.device.as_deref()))
    }

    /// Returns the effective naming patterns, falling back to the built-in defaults
    /// when `disc_path_pattern` or `track_filename_pattern` is omitted or blank.
    #[must_use]
    pub fn naming_patterns(&self) -> NamingPatterns {
        NamingPatterns {
            disc_path: non_empty_trimmed(self.disc_path_pattern.as_deref())
                .unwrap_or(DEFAULT_DISC_PATH_PATTERN)
                .to_string(),
            track_filename: non_empty_trimmed(self.track_filename_pattern.as_deref())
                .unwrap_or(DEFAULT_TRACK_FILENAME_PATTERN)
                .to_string(),
        }
    }

    pub fn load() -> Result<Self> {
        let dirs = xdg::BaseDirectories::with_prefix("rippy");
        let home = std::env::var_os("HOME").map(PathBuf::from);

        if let Some(path) = dirs.find_config_file("config.toml") {
            let raw = fs::read_to_string(&path)
                .with_context(|| format!("Failed to read {}", path.display()))?;
            return parse_config(&raw, home.as_deref())
                .with_context(|| format!("Failed to parse {}", path.display()));
        }

        let default_path = default_base_path();
        let mut stdin = io::stdin().lock();
        let mut stderr = io::stderr();
        let base_path =
            prompt_base_path(&mut stdin, &mut stderr, default_path, home.as_deref())?;
        let config = Self {
            base_path,
            device: None,
            disc_path_pattern: None,
            track_filename_pattern: None,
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
            disc_path_pattern: Some("{album_artist}/{year} - {album}".to_string()),
            track_filename_pattern: Some("{number:02} {title}".to_string()),
        };
        Config::save(&cfg_path, &cfg).unwrap();

        let raw = fs::read_to_string(&cfg_path).unwrap();
        let parsed: Config = toml::from_str(&raw).unwrap();
        assert_eq!(parsed.base_path, PathBuf::from("/srv/music"));
        assert_eq!(parsed.device.as_deref(), Some("/dev/sr1"));
        assert_eq!(
            parsed.disc_path_pattern.as_deref(),
            Some("{album_artist}/{year} - {album}")
        );
        assert_eq!(
            parsed.track_filename_pattern.as_deref(),
            Some("{number:02} {title}")
        );

        let empty_parsed: Config = toml::from_str("").unwrap();
        assert!(!empty_parsed.base_path.as_os_str().is_empty());
        assert_eq!(empty_parsed.device, None);
        assert_eq!(empty_parsed.naming_patterns(), NamingPatterns::default());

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
            disc_path_pattern: None,
            track_filename_pattern: None,
        };
        assert_eq!(
            with_device.effective_device(Some("/dev/cdrom")),
            Some("/dev/cdrom")
        );
        assert_eq!(with_device.effective_device(Some("  ")), Some("/dev/sr1"));

        let without_device = Config {
            base_path: PathBuf::from("/music"),
            device: None,
            disc_path_pattern: None,
            track_filename_pattern: None,
        };
        assert_eq!(
            without_device.effective_device(Some("/dev/sr0")),
            Some("/dev/sr0")
        );
    }

    #[test]
    fn parse_config_validates_and_resolves_naming_patterns() {
        let valid = parse_config(
            r#"
            base_path = "/music"
            disc_path_pattern = "{genre}/{album_artist}/{year} - {album}"
            track_filename_pattern = "{disc_number}-{number:02} - {title}"
            "#,
            None,
        )
        .unwrap();
        let patterns = valid.naming_patterns();
        assert_eq!(patterns.disc_path, "{genre}/{album_artist}/{year} - {album}");
        assert_eq!(patterns.track_filename, "{disc_number}-{number:02} - {title}");

        // Blank overrides fall back to defaults.
        let blank = parse_config(
            r#"
            base_path = "/music"
            disc_path_pattern = "   "
            track_filename_pattern = ""
            "#,
            None,
        )
        .unwrap();
        assert_eq!(blank.naming_patterns(), NamingPatterns::default());

        // Unknown placeholder fails fast at config load time.
        assert!(
            parse_config(
                r#"
                base_path = "/music"
                disc_path_pattern = "{nonexistent}/{album}"
                "#,
                None,
            )
            .is_err()
        );
        assert!(
            parse_config(
                r#"
                base_path = "/music"
                track_filename_pattern = "{album}/{title}"
                "#,
                None,
            )
            .is_err()
        );
    }

    #[test]
    fn parse_config_expands_tilde_in_base_path() {
        let home = Path::new("/home/alice");

        let with_tilde = parse_config(r#"base_path = "~/Music""#, Some(home)).unwrap();
        assert_eq!(with_tilde.base_path, PathBuf::from("/home/alice/Music"));

        let bare_tilde = parse_config(r#"base_path = "~""#, Some(home)).unwrap();
        assert_eq!(bare_tilde.base_path, PathBuf::from("/home/alice"));

        let absolute = parse_config(r#"base_path = "/srv/music""#, Some(home)).unwrap();
        assert_eq!(absolute.base_path, PathBuf::from("/srv/music"));

        let no_home = parse_config(r#"base_path = "~/Music""#, None).unwrap();
        assert_eq!(no_home.base_path, PathBuf::from("~/Music"));
    }

    #[test]
    fn prompt_base_path_errors_on_eof_and_handles_default_or_tilde() {
        let home = Path::new("/home/alice");
        let default = PathBuf::from("/home/alice/Music");

        // EOF must return an error instead of silently accepting default.
        let mut out = Vec::new();
        let err = prompt_base_path(
            &mut io::Cursor::new(""),
            &mut out,
            default.clone(),
            Some(home),
        )
        .unwrap_err();
        assert!(err.to_string().contains("Unexpected end of input"));

        // Pressing Enter selects the default path.
        let res = prompt_base_path(
            &mut io::Cursor::new("\n"),
            &mut Vec::new(),
            default.clone(),
            Some(home),
        )
        .unwrap();
        assert_eq!(res, default);

        // Entering a tilde path expands against HOME.
        let res = prompt_base_path(
            &mut io::Cursor::new("~/Audio\n"),
            &mut Vec::new(),
            default.clone(),
            Some(home),
        )
        .unwrap();
        assert_eq!(res, PathBuf::from("/home/alice/Audio"));

        // Entering an absolute path preserves it.
        let res = prompt_base_path(
            &mut io::Cursor::new("/mnt/flac\n"),
            &mut Vec::new(),
            default,
            Some(home),
        )
        .unwrap();
        assert_eq!(res, PathBuf::from("/mnt/flac"));
    }
}
