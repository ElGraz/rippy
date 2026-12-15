use std::io::{self, Write};
use std::path::Path;
use std::time::Duration;

use owo_colors::OwoColorize;

use crate::disc_id::DiscIdInfo;
use crate::models::AlbumMetadata;
use crate::ripper::TrackRipReport;

const RULE_WIDTH: usize = 54;

/// Formats a duration in seconds as `M:SS` (or `H:MM:SS` for >= 1 hour).
#[must_use]
pub fn format_duration(secs: u32) -> String {
    let h = secs / 3600;
    let m = (secs % 3600) / 60;
    let s = secs % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Formats a single MusicBrainz release candidate for interactive selection.
#[must_use]
pub fn format_release_option(album: &AlbumMetadata) -> String {
    let mut details: Vec<String> = Vec::new();
    for val in [
        album.date.as_str(),
        album.country.as_str(),
        album.media_format.as_str(),
        album.packaging.as_str(),
    ] {
        if !val.is_empty() {
            details.push(val.to_string());
        }
    }
    if let Some(label) = album.labels.first() {
        let entry = match album.catalog_numbers.first() {
            Some(cat) => format!("{label} ({cat})"),
            None => label.clone(),
        };
        details.push(entry);
    }
    if !album.barcode.is_empty() {
        details.push(format!("Barcode {}", album.barcode));
    }

    if details.is_empty() {
        album.title.clone()
    } else {
        format!("{} — {}", album.title, details.join(" · "))
    }
}

pub fn print_disc_summary(
    summary: &AlbumMetadata,
    total_tracks: u32,
    disc_info: &DiscIdInfo,
    output_dir: &Path,
) {
    let _ = write_disc_summary(
        &mut io::stdout(),
        summary,
        total_tracks,
        disc_info,
        Some(output_dir),
    );
}

pub(crate) fn write_disc_summary<W: Write>(
    w: &mut W,
    summary: &AlbumMetadata,
    total_tracks: u32,
    disc_info: &DiscIdInfo,
    output_dir: Option<&Path>,
) -> io::Result<()> {
    let header_rule = "─".repeat(RULE_WIDTH.saturating_sub(15));
    let full_rule = "─".repeat(RULE_WIDTH);
    let edge = "│".cyan().bold().to_string();

    writeln!(
        w,
        "\n  {} {} {}",
        "┌─".cyan().bold(),
        "Disc Summary".cyan().bold(),
        header_rule.cyan().bold()
    )?;

    if summary.tracks.is_empty() {
        writeln!(
            w,
            "  {edge}  {}",
            "No MusicBrainz match — unknown disc".yellow().bold()
        )?;
        write_tracks_row(w, total_tracks, disc_info.total_duration_secs)?;
        if let Some(dir) = output_dir {
            write_row(w, "Output", &dir.display().to_string())?;
        }
        write_row(w, "Disc ID", &disc_info.id.dimmed().to_string())?;
        writeln!(w, "  {}", format!("├{full_rule}").cyan().bold())?;

        for i in 0..total_tracks as usize {
            write_track_line(
                w,
                i + 1,
                &format!("Track {}", i + 1),
                None,
                disc_info.track_durations_secs.get(i).copied(),
            )?;
        }
    } else {
        write_row(w, "Album", &summary.title.bold().to_string())?;
        write_row(w, "Artist", &summary.artist)?;

        if !summary.date.is_empty() {
            let orig_year = summary.original_date.get(..4).unwrap_or("");
            let rel_year = summary.date.get(..4).unwrap_or("");
            let date_str = if orig_year.len() == 4
                && orig_year.bytes().all(|b| b.is_ascii_digit())
                && orig_year != rel_year
            {
                format!("{} {}", summary.date, format!("(orig. {orig_year})").dimmed())
            } else {
                summary.date.clone()
            };
            write_row(w, "Date", &date_str)?;
        }

        if summary.disc_count > 1 || !summary.disc_subtitle.is_empty() {
            let mut disc_val = if summary.disc_count > 1 {
                format!("{} of {}", summary.disc_number, summary.disc_count)
            } else {
                String::new()
            };
            if !summary.disc_subtitle.is_empty() {
                if !disc_val.is_empty() {
                    disc_val.push_str(" — ");
                }
                disc_val.push_str(&summary.disc_subtitle);
            }
            write_row(w, "Disc", &disc_val)?;
        }

        if !summary.labels.is_empty() || !summary.catalog_numbers.is_empty() {
            let mut parts = Vec::new();
            if !summary.labels.is_empty() {
                parts.push(summary.labels.join(", "));
            }
            if !summary.catalog_numbers.is_empty() {
                parts.push(summary.catalog_numbers.join(", "));
            }
            write_row(w, "Label", &parts.join(" · "))?;
        }

        if !summary.genre.is_empty() {
            write_row(w, "Genre", &summary.genre.join(", "))?;
        }

        let mb_tracks = summary.tracks.len();
        let cd_tracks = total_tracks as usize;
        if mb_tracks != cd_tracks {
            write_row(w, "Tracks", &format!("{mb_tracks} (CD has {cd_tracks})"))?;
            writeln!(
                w,
                "  {edge}  {}",
                format!("Warning: track count mismatch (CD: {cd_tracks}, MusicBrainz: {mb_tracks})")
                    .yellow()
                    .bold()
            )?;
        } else {
            write_tracks_row(w, total_tracks, disc_info.total_duration_secs)?;
        }

        if let Some(dir) = output_dir {
            write_row(w, "Output", &dir.display().to_string())?;
        }
        write_row(w, "Disc ID", &disc_info.id.dimmed().to_string())?;

        writeln!(w, "  {}", format!("├{full_rule}").cyan().bold())?;

        let display_count = mb_tracks.max(cd_tracks);
        for i in 0..display_count {
            let fallback = format!("Track {}", i + 1);
            let title = summary
                .tracks
                .get(i)
                .map(|(t, _)| t.as_str())
                .filter(|t| !t.is_empty())
                .unwrap_or(&fallback);
            let track_artist = summary
                .track_artists
                .get(i)
                .and_then(Option::as_deref)
                .filter(|a| !a.is_empty() && *a != summary.artist);
            write_track_line(
                w,
                i + 1,
                title,
                track_artist,
                disc_info.track_durations_secs.get(i).copied(),
            )?;
        }
    }

    writeln!(w, "  {}", format!("└{full_rule}").cyan().bold())
}

fn write_tracks_row<W: Write>(w: &mut W, total_tracks: u32, total_secs: u32) -> io::Result<()> {
    let val = if total_secs > 0 {
        format!(
            "{total_tracks} {}",
            format!("({})", format_duration(total_secs)).dimmed()
        )
    } else {
        total_tracks.to_string()
    };
    write_row(w, "Tracks", &val)
}

fn write_track_line<W: Write>(
    w: &mut W,
    num: usize,
    title: &str,
    artist: Option<&str>,
    duration: Option<u32>,
) -> io::Result<()> {
    let edge = "│".cyan().bold().to_string();
    write!(w, "  {edge}  {:>2}. {title}", num.dimmed())?;
    if let Some(a) = artist {
        write!(w, " {}", format!("— {a}").dimmed())?;
    }
    if let Some(secs) = duration.filter(|&s| s > 0) {
        write!(w, "  {}", format_duration(secs).dimmed())?;
    }
    writeln!(w)
}

fn write_row<W: Write>(w: &mut W, label: &str, value: &str) -> io::Result<()> {
    writeln!(w, "  {}  {:<8} {value}", "│".cyan().bold(), label.dimmed())
}

pub fn print_rip_summary(reports: &[TrackRipReport], elapsed: Duration) {
    let _ = write_rip_summary(&mut io::stdout(), reports, elapsed);
}

pub(crate) fn write_rip_summary<W: Write>(
    w: &mut W,
    reports: &[TrackRipReport],
    elapsed: Duration,
) -> io::Result<()> {
    let total = reports.len();
    let track_word = if total == 1 { "track" } else { "tracks" };
    let time = format_duration(elapsed.as_secs().min(u32::MAX as u64) as u32);
    let issues: Vec<&TrackRipReport> = reports.iter().filter(|r| r.stats.has_issues()).collect();

    if issues.is_empty() {
        writeln!(
            w,
            "{} {}",
            "✔".green().bold(),
            format!("All {total} {track_word} ripped cleanly in {time}.").bold()
        )
    } else {
        let issue_word = if issues.len() == 1 { "track" } else { "tracks" };
        writeln!(
            w,
            "{} {}",
            "!".yellow().bold(),
            format!(
                "Ripped {total} {track_word} in {time} — {} {issue_word} had issues:",
                issues.len()
            )
            .bold()
        )?;
        for r in issues {
            writeln!(
                w,
                "  {} {} {} {}",
                format!("{:>02}.", r.number).dimmed(),
                r.title,
                "—".dimmed(),
                r.stats.compact_summary().yellow()
            )?;
        }
        Ok(())
    }
}
