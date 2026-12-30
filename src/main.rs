mod cdio;
mod disc_id;
mod models;
mod musicbrainz;
mod ripper;
mod tags;
mod ui;
mod utils;

use crate::models::{AlbumMetadata, TrackMetadata};
use crate::ui::input;
use crate::utils::config::Config;
use anyhow::Result;
use owo_colors::OwoColorize;

const RIPPY_VERSION: &str = env!("CARGO_PKG_VERSION");

fn print_help() -> ! {
    println!("rippy - CDDA to FLAC ripper [v{}]", RIPPY_VERSION);
    println!();
    println!("Usage: rippy [OPTIONS]");
    println!();
    println!("Options:");
    println!("  -d, --device <PATH>  CD drive device path (overrides config and autodetect)");
    println!("  -h, --help           Show this help message");
    println!("  -V, --version        Show version");
    std::process::exit(0);
}

fn print_version() -> ! {
    println!("rippy {}", RIPPY_VERSION);
    std::process::exit(0);
}

#[derive(Debug, Default, PartialEq, Eq)]
struct CliOptions {
    device: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
enum CliAction {
    Run(CliOptions),
    Help,
    Version,
}

fn parse_args<I, S>(args: I) -> Result<CliAction>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut opts = CliOptions::default();
    let mut iter = args.into_iter();

    while let Some(arg) = iter.next() {
        let arg = arg.as_ref();
        match arg {
            "-h" | "--help" => return Ok(CliAction::Help),
            "-V" | "--version" => return Ok(CliAction::Version),
            "-d" | "--device" => {
                let value = iter
                    .next()
                    .ok_or_else(|| anyhow::anyhow!("Option '{}' requires a device path.", arg))?;
                let trimmed = value.as_ref().trim();
                if trimmed.is_empty() {
                    return Err(anyhow::anyhow!("Option '{}' requires a non-empty device path.", arg));
                }
                opts.device = Some(trimmed.to_string());
            }
            _ if arg.starts_with("--device=") => {
                let trimmed = arg.trim_start_matches("--device=").trim();
                if trimmed.is_empty() {
                    return Err(anyhow::anyhow!("Option '--device' requires a non-empty device path."));
                }
                opts.device = Some(trimmed.to_string());
            }
            _ => return Err(anyhow::anyhow!("Unknown option: {}", arg)),
        }
    }

    Ok(CliAction::Run(opts))
}

fn main() {
    let cli = match parse_args(std::env::args().skip(1)) {
        Ok(CliAction::Run(opts)) => opts,
        Ok(CliAction::Help) => print_help(),
        Ok(CliAction::Version) => print_version(),
        Err(e) => {
            eprintln!("{}", e);
            std::process::exit(2);
        }
    };

    let config = Config::load().unwrap_or_else(|e| {
        print_error_and_exit(&format!("Failed to load configuration: {:#}", e))
    });

    println!();
    for line in [
        "█▀▄ █ █▀█ █▀█ █ █ █",
        "█▀▄ █ █▀▀ █▀▀ █▄█ ▀",
        "▀ ▀ ▀ ▀   ▀    ▀  ▀",
    ] {
        println!("  {}", line.cyan().bold());
    }
    println!(
        "  {}\n",
        format!("CDDA to FLAC ripper [v{}]", RIPPY_VERSION).dimmed()
    );

    let selected_device = config.effective_device(cli.device.as_deref());
    let drive_label = match selected_device {
        Some(path) => format!("Opening {path} and reading disc TOC..."),
        None => "Detecting CD drive and reading disc TOC...".to_string(),
    };
    let (drive_path, mut device, first_track, total_tracks, has_trailing_data, disc_info) =
        ui::spinner::with_spinner(&drive_label, || -> Result<_> {
            let drive = cdio::CdDrive::open_or_autodetect(selected_device)?;
            let path = drive.get_path().to_string();
            let mut dev = cdio::CdDevice::from_drive(drive);
            let (first, total, trailing) = dev.audio_track_info()?;
            let info = disc_id::compute(&mut dev, first, total, trailing)?;
            Ok((path, dev, first, total, trailing, info))
        })
        .unwrap_or_else(|e| print_error_and_exit(&format!("{:#}", e)));

    let plural = if total_tracks == 1 { "" } else { "s" };
    let extra = if has_trailing_data {
        " · Enhanced CD"
    } else {
        ""
    };
    status_ok!(
        "Drive ready — {} · {} audio track{} ({}){}",
        drive_path.dimmed(),
        total_tracks.to_string().cyan().bold(),
        plural,
        ui::summary::format_duration(disc_info.total_duration_secs).dimmed(),
        extra.dimmed(),
    );

    let lookup = ui::spinner::with_spinner("Looking up disc on MusicBrainz...", || {
        musicbrainz::fetch_album_metadata(&disc_info.id)
    });
    let metadata = match lookup {
        Ok(musicbrainz::LookupResult::Releases(albums)) => {
            if albums.len() == 1 {
                status_ok!("MusicBrainz match found");
            } else if albums.len() > 1 {
                status_ok!("Found {} matching MusicBrainz releases", albums.len());
            }
            match select_album(albums) {
                Ok(Some(meta)) => Some(meta),
                Ok(None) => {
                    status!(
                        "!",
                        yellow,
                        "No matching release found in MusicBrainz — continuing with default tags."
                    );
                    println!("  Submit this CD: {}", disc_info.submission_url.cyan());
                    None
                }
                Err(e) => print_error_and_exit(&format!("{:#}", e)),
            }
        }
        Ok(musicbrainz::LookupResult::CdStub(stub)) => {
            status!(
                "!",
                yellow,
                "Only a MusicBrainz CDStub was found (not a full release) — using basic tags."
            );
            println!(
                "  Add this CD to MusicBrainz: {}",
                disc_info.submission_url.cyan()
            );
            Some(*stub)
        }
        Ok(musicbrainz::LookupResult::NotFound) => {
            status!(
                "!",
                yellow,
                "No matching release found in MusicBrainz — continuing with default tags."
            );
            println!(
                "  Add this CD to MusicBrainz: {}",
                disc_info.submission_url.cyan()
            );
            None
        }
        Err(e) => {
            status!("!", yellow, "{:#} — continuing with default tags.", e);
            None
        }
    };

    let mut rip_metadata = metadata.unwrap_or_default();
    if rip_metadata.disc_id.is_empty() {
        rip_metadata.disc_id.clone_from(&disc_info.id);
    }

    ui::summary::print_disc_summary(&rip_metadata, total_tracks, &disc_info, &config.base_path);
    println!();

    let existing = ripper::find_existing_targets(
        first_track,
        total_tracks,
        &rip_metadata,
        &config.base_path,
    );
    let prompt = if existing.is_empty() {
        "Ready to rip?"
    } else {
        let dir = existing[0]
            .parent()
            .map(|p| p.display().to_string())
            .unwrap_or_default();
        let file_word = if existing.len() == 1 { "file" } else { "files" };
        status!(
            "!",
            yellow,
            "{} target {file_word} already exist in {}:",
            existing.len(),
            dir
        );
        const MAX_LISTED: usize = 5;
        for path in existing.iter().take(MAX_LISTED) {
            if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                println!("    {}", name.dimmed());
            }
        }
        if existing.len() > MAX_LISTED {
            println!(
                "    {}",
                format!("... and {} more", existing.len() - MAX_LISTED).dimmed()
            );
        }
        println!();
        "Overwrite existing files and rip?"
    };

    if !input::confirm(prompt).unwrap_or(false) {
        abort();
    }
    println!();

    // Initialize Ctrl+C handler before starting the long-running rip process.
    utils::signal::init_handler();

    let rip_start = std::time::Instant::now();
    match rip_tracks(
        &mut device,
        first_track,
        total_tracks,
        has_trailing_data,
        &rip_metadata,
        &config.base_path,
    ) {
        Ok(reports) => ui::summary::print_rip_summary(&reports, rip_start.elapsed()),
        Err(e) if e.downcast_ref::<ripper::UserInterrupted>().is_some() => {
            abort();
        }
        Err(e) => print_error_and_exit(&format!("{:#}", e)),
    }
}

/// Prompt the user to select an album (or auto-select if only one match).
fn select_album(albums: Vec<AlbumMetadata>) -> Result<Option<AlbumMetadata>> {
    match albums.len() {
        0 => Ok(None),
        1 => Ok(Some(albums.into_iter().next().unwrap())),
        _ => {
            println!();
            for (i, album) in albums.iter().enumerate() {
                println!(
                    "  {} {}",
                    format!("[{}]", i + 1).cyan().bold(),
                    ui::summary::format_release_option(album),
                );
            }
            println!();

            let metadata = input::choose("Which release would you like to use?", albums)?;
            Ok(Some(metadata))
        }
    }
}

/// Rip all tracks on the disc, returning per-track paranoia statistics.
fn rip_tracks(
    device: &mut cdio::CdDevice,
    first_track: u32,
    total_tracks: u32,
    has_trailing_data: bool,
    metadata: &AlbumMetadata,
    base_path: &std::path::Path,
) -> Result<Vec<ripper::TrackRipReport>> {
    let mut reports = Vec::with_capacity(total_tracks as usize);
    let last_audio_track = first_track + total_tracks - 1;
    for track_idx in first_track..first_track + total_tracks {
        let track_meta = TrackMetadata::from_album(track_idx, first_track, metadata);
        let is_last_audio_before_data = has_trailing_data && track_idx == last_audio_track;
        let stats = ripper::rip_and_encode_track(
            device,
            track_idx,
            total_tracks,
            &track_meta,
            metadata,
            base_path,
            is_last_audio_before_data,
        )?;
        reports.push(ripper::TrackRipReport {
            number: track_meta.number,
            title: track_meta.title,
            stats,
        });
    }
    Ok(reports)
}

/// Print a bold red error message and exit with a non-zero status.
fn print_error_and_exit(message: &str) -> ! {
    status_err!("{}", message);
    std::process::exit(1);
}

fn abort() -> ! {
    status!("!", yellow, "Aborted.");
    std::process::exit(1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_args_handles_defaults_help_and_version() {
        assert_eq!(
            parse_args::<_, &str>([]).unwrap(),
            CliAction::Run(CliOptions { device: None })
        );
        assert_eq!(parse_args(["--help"]).unwrap(), CliAction::Help);
        assert_eq!(parse_args(["-h"]).unwrap(), CliAction::Help);
        assert_eq!(parse_args(["--version"]).unwrap(), CliAction::Version);
        assert_eq!(parse_args(["-V"]).unwrap(), CliAction::Version);
    }

    #[test]
    fn parse_args_handles_device_flag_variants() {
        assert_eq!(
            parse_args(["--device", "/dev/sr1"]).unwrap(),
            CliAction::Run(CliOptions {
                device: Some("/dev/sr1".to_string())
            })
        );
        assert_eq!(
            parse_args(["-d", "/dev/sr0"]).unwrap(),
            CliAction::Run(CliOptions {
                device: Some("/dev/sr0".to_string())
            })
        );
        assert_eq!(
            parse_args(["--device=/dev/cdrom"]).unwrap(),
            CliAction::Run(CliOptions {
                device: Some("/dev/cdrom".to_string())
            })
        );
    }

    #[test]
    fn parse_args_rejects_missing_empty_or_unknown_options() {
        assert!(parse_args(["--device"]).is_err());
        assert!(parse_args(["-d"]).is_err());
        assert!(parse_args(["--device", "   "]).is_err());
        assert!(parse_args(["--device="]).is_err());
        assert!(parse_args(["--unknown"]).is_err());
    }
}
