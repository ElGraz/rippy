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

    let rippy_art = r#"
     █▀▄ █ █▀█ █▀█ █ █ █
     █▀▄ █ █▀▀ █▀▀ █▄█ ▀
     ▀ ▀ ▀ ▀   ▀    ▀  ▀
    "#;
    println!(
        "\n  {}\n{}",
        rippy_art.cyan().bold(),
        format!("CDDA to FLAC ripper [v{}]", RIPPY_VERSION).dimmed()
    );
    println!();

    let selected_device = config.effective_device(cli.device.as_deref());
    let drive = match cdio::CdDrive::open_or_autodetect(selected_device) {
        Ok(d) => d,
        Err(e) => print_error_and_exit(&format!("{:#}", e)),
    };
    println!("  {} {}", "Reading from".dimmed(), drive.get_path());

    let mut device = cdio::CdDevice::from_drive(drive);
    let (first_track, total_tracks, has_trailing_data) = match device.audio_track_info() {
        Ok(info) => info,
        Err(e) => print_error_and_exit(&format!("{:#}", e)),
    };

    status_ok!(
        "Drive ready — {} audio track{} detected",
        total_tracks.to_string().cyan().bold(),
        if total_tracks == 1 { "" } else { "s" }
    );

    let disc_info =
        match disc_id::compute(&mut device, first_track, total_tracks, has_trailing_data) {
            Ok(info) => info,
            Err(e) => print_error_and_exit(&format!("{:#}", e)),
        };
    println!("  ID: {}", disc_info.id.bold().dimmed());

    let metadata = match musicbrainz::fetch_album_metadata(&disc_info.id) {
        Ok(musicbrainz::LookupResult::Releases(albums)) => match select_album(albums) {
            Ok(Some(meta)) => Some(meta),
            Ok(None) => {
                status!(
                    "!",
                    yellow,
                    "No matching release found in MusicBrainz — continuing with default tags."
                );
                println!("  Submit this CD: {}", disc_info.submission_url.cyan());
                println!();
                None
            }
            Err(e) => print_error_and_exit(&format!("{:#}", e)),
        },
        Ok(musicbrainz::LookupResult::CdStub(stub)) => {
            status!(
                "!",
                yellow,
                "Only a MusicBrainz CDStub was found (not a full release) — using basic tags."
            );
            println!("  Add this CD to MusicBrainz: {}", disc_info.submission_url.cyan());
            println!();
            Some(stub)
        }
        Ok(musicbrainz::LookupResult::NotFound) => {
            status!(
                "!",
                yellow,
                "No matching release found in MusicBrainz — continuing with default tags."
            );
            println!("  Add this CD to MusicBrainz: {}", disc_info.submission_url.cyan());
            println!();
            None
        }
        Err(e) => {
            status!("!", yellow, "{:#} — continuing with default tags.", e);
            println!();
            None
        }
    };

    let summary = metadata.as_ref().cloned().unwrap_or_default();
    ui::summary::print_disc_summary(&summary, total_tracks, &disc_info.id);
    println!();

    if !input::confirm("Ready to rip?").unwrap_or(false) {
        abort();
    }
    println!();

    // Initialize Ctrl+C handler before starting the long-running rip process.
    utils::signal::init_handler();

    let mut rip_metadata = metadata.unwrap_or_default();
    if rip_metadata.disc_id.is_empty() {
        rip_metadata.disc_id.clone_from(&disc_info.id);
    }
    match rip_tracks(
        &mut device,
        first_track,
        total_tracks,
        &rip_metadata,
        &config.base_path,
    ) {
        Ok(()) => status_ok!(
            "All {} track{} ripped successfully.",
            total_tracks,
            if total_tracks == 1 { "" } else { "s" }
        ),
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
            println!("{}", "  Multiple releases found. Please select one:".bold());
            for (i, album) in albums.iter().enumerate() {
                println!(
                    "  {num} {title} ({country})\tBarcode: {barcode}\t{packaging}",
                    num = format!("[{}]", i + 1).bold(),
                    title = album.title.green(),
                    country = album.country,
                    barcode = album.barcode.dimmed(),
                    packaging = album.packaging,
                );
            }
            println!();

            let metadata = input::choose("Which release would you like to use?", albums)?;
            Ok(Some(metadata))
        }
    }
}

/// Rip all tracks on the disc.
fn rip_tracks(
    device: &mut cdio::CdDevice,
    first_track: u32,
    total_tracks: u32,
    metadata: &AlbumMetadata,
    base_path: &std::path::Path,
) -> Result<()> {
    for track_idx in first_track..first_track + total_tracks {
        let track_meta = TrackMetadata::from_album(track_idx, first_track, metadata);
        ripper::rip_and_encode_track(
            device,
            track_idx,
            total_tracks,
            &track_meta,
            metadata,
            base_path,
        )?;
    }
    Ok(())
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
