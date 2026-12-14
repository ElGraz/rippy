use crate::models::AlbumMetadata;
use owo_colors::OwoColorize;
use std::io::{self, Write};

pub fn print_disc_summary(summary: &AlbumMetadata, total_tracks: u32, disc_id: &str) {
    let _ = write_disc_summary(&mut io::stdout(), summary, total_tracks, disc_id);
}

pub(crate) fn write_disc_summary<W: Write>(
    w: &mut W,
    summary: &AlbumMetadata,
    total_tracks: u32,
    disc_id: &str,
) -> io::Result<()> {
    let width = 54usize;
    let bar = "─".repeat(width);

    // Top border
    writeln!(w, "\n  ┌{}┐", bar.cyan().bold())?;

    // Disc ID Row
    writeln!(w, "  {}  {}   {}", "│".cyan().bold(), "ID".dimmed(), disc_id)?;

    // Optional Disc Count Row
    if summary.disc_count > 1 {
        writeln!(
            w,
            "  {}  {} {} of {}",
            "│".cyan().bold(),
            "Disc:".dimmed(),
            summary.disc_number,
            summary.disc_count
        )?;
    }

    if summary.tracks.is_empty() {
        // Warning Row
        writeln!(
            w,
            "  {}  {}",
            "│".cyan().bold(),
            "No MusicBrainz match — unknown disc".yellow().bold()
        )?;

        write_row(w, "Tracks", &total_tracks.to_string())?;

        // Dummy Track List
        for i in 1..=total_tracks {
            writeln!(w, "  {}  {:>2}. Track {}", "│".cyan().bold(), i.dimmed(), i)?;
        }
    } else {
        // Metadata Rows
        write_row(w, "Album", &summary.title)?;
        write_row(w, "Artist", &summary.artist)?;

        let mb_tracks = summary.tracks.len();
        let cd_tracks = total_tracks as usize;
        if mb_tracks != cd_tracks {
            write_row(w, "Tracks", &format!("{} (CD has {})", mb_tracks, cd_tracks))?;
            writeln!(
                w,
                "  {}  {}",
                "│".cyan().bold(),
                format!(
                    "Warning: track count mismatch (CD: {}, MusicBrainz: {})",
                    cd_tracks, mb_tracks
                )
                .yellow()
                .bold()
            )?;
        } else {
            write_row(w, "Tracks", &mb_tracks.to_string())?;
        }

        write_divider(w, width)?;

        // Populated Track List (plus fallback labels if the CD has more tracks)
        let display_count = mb_tracks.max(cd_tracks);
        for i in 0..display_count {
            let title = summary
                .tracks
                .get(i)
                .map(|(t, _)| t.as_str())
                .unwrap_or("");
            if title.is_empty() {
                writeln!(
                    w,
                    "  {}  {:>2}. Track {}",
                    "│".cyan().bold(),
                    (i + 1).dimmed(),
                    i + 1
                )?;
            } else {
                writeln!(
                    w,
                    "  {}  {:>2}. {}",
                    "│".cyan().bold(),
                    (i + 1).dimmed(),
                    title
                )?;
            }
        }
    }

    // Bottom border
    writeln!(w, "  └{}┘", bar.cyan().bold())
}

fn write_row<W: Write>(w: &mut W, label: &str, value: &str) -> io::Result<()> {
    writeln!(w, "  {}  {:<6} {}", "│".cyan().bold(), label.dimmed(), value)
}

fn write_divider<W: Write>(w: &mut W, width: usize) -> io::Result<()> {
    let divider = "─".repeat(width);
    writeln!(w, "  ├{}┤", divider.cyan().bold())
}
