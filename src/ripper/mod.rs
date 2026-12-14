use anyhow::{Result, anyhow};
use flac_codec::encode::{FlacSampleWriter, Options};
use libcdio_sys::{cdio_paranoia_read, cdio_paranoia_seek};
use std::cell::Cell;
use std::io::Write;
use std::time::Duration;
use std::time::Instant;

use crate::cdio::CdDevice;
use crate::models::AlbumMetadata;
use crate::models::TrackMetadata;
use crate::tags;
use crate::ui::progress;
use crate::utils::path;
use crate::utils::signal;
use owo_colors::OwoColorize;

const SAMPLES_PER_SECTOR: usize = 1176;
/// Minimum time a noteworthy event glyph stays on screen, so fast events
/// (a single bad sector at high ripping speed) don't flash by unseen.
const GLYPH_HOLD: Duration = Duration::from_millis(750);

/// Mirrors `paranoia_cb_mode_t` from cdio_paranoia.h.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ParanoiaStatus {
    Read,
    Verify,
    FixupEdge,
    FixupAtom,
    Scratch,
    Repair,
    Skip,
    Drift,
    Backoff,
    Overlap,
    FixupDropped,
    FixupDuped,
    ReadErr,
}

impl ParanoiaStatus {
    fn from_raw(v: u32) -> Option<Self> {
        use ParanoiaStatus::*;
        Some(match v {
            0 => Read,
            1 => Verify,
            2 => FixupEdge,
            3 => FixupAtom,
            4 => Scratch,
            5 => Repair,
            6 => Skip,
            7 => Drift,
            8 => Backoff,
            9 => Overlap,
            10 => FixupDropped,
            11 => FixupDuped,
            12 => ReadErr,
            _ => return None,
        })
    }

    /// READ/VERIFY fire on ~every sector; everything else is worth showing.
    fn is_noteworthy(self) -> bool {
        !matches!(self, ParanoiaStatus::Read | ParanoiaStatus::Verify)
    }

    fn glyph(self) -> &'static str {
        use ParanoiaStatus::*;
        match self {
            Read | Verify => "✅",
            FixupEdge | FixupAtom => "🔧", // jitter corrected
            Scratch => "💥",
            Repair => "🩹",
            Skip => "⏭️",
            Drift => "⚠️",
            Backoff => "↩️",
            Overlap => "🔗",
            FixupDropped | FixupDuped => "🔄",
            ReadErr => "❌",
        }
    }
}

#[derive(Default)]
struct ParanoiaStats {
    jitter_fixes: u32,
    dropped_duped: u32,
    skips: u32,
    scratches: u32,
    read_errors: u32,
}

/// The currently-displayed glyph plus when it was set. Read fresh on every
/// `print_progress` call; it naturally reverts to " " once `GLYPH_HOLD`
/// elapses, or is overridden immediately if a new event arrives first.
#[derive(Clone, Copy)]
struct GlyphState {
    glyph: &'static str,
    set_at: Instant,
}

thread_local! {
   static GLYPH_STATE: Cell<GlyphState> = Cell::new(GlyphState {
       glyph: " ",
       set_at: Instant::now(),
   });
}

/// What the progress bar should show *right now*: the last noteworthy
/// event if it's still within its hold window, otherwise blank.
fn current_glyph() -> &'static str {
    GLYPH_STATE.with(|s| {
        let state = s.get();
        if state.glyph != " " && state.set_at.elapsed() < GLYPH_HOLD {
            state.glyph
        } else {
            " "
        }
    })
}

impl ParanoiaStats {
    fn has_issues(&self) -> bool {
        self.jitter_fixes > 0
            || self.dropped_duped > 0
            || self.skips > 0
            || self.scratches > 0
            || self.read_errors > 0
    }

    fn summary(&self) -> String {
        format!(
            "jitter fixes: {}, dropped/duped samples: {}, skips: {}, scratches: {}, read errors: {}",
            self.jitter_fixes, self.dropped_duped, self.skips, self.scratches, self.read_errors,
        )
    }
}

/// The FFI-visible callback. No user data is available, so it just forwards
/// into the thread-local "last event" cell.
unsafe extern "C" fn read_cb(_sector: i64, status: u32) {
    if let Some(status) = ParanoiaStatus::from_raw(status)
        && status.is_noteworthy()
    {
        GLYPH_STATE.with(|s| {
            s.set(GlyphState {
                glyph: status.glyph(),
                set_at: Instant::now(),
            })
        });
    }
}

// --- build_save_path ------------------------------------------------------

/// Build the save directory and filename for a track from its metadata.
/// This is pure logic (no I/O) so it can be unit-tested.
#[must_use]
pub fn build_save_path(
    base_path: &std::path::Path,
    meta: &TrackMetadata,
    album: &AlbumMetadata,
) -> std::path::PathBuf {
    let mut dir = base_path
        .join(path::sanitize(&meta.artist))
        .join(path::sanitize(&meta.album));
    if album.disc_count > 1 {
        dir = dir.join(format!("Disc_{}", album.disc_number));
    }

    dir.join(format!(
        "{:02} - {}.flac",
        meta.number,
        path::sanitize(&meta.title)
    ))
}

// --- rip_and_encode_track -------------------------------------------------

pub fn rip_and_encode_track(
    device: &mut CdDevice,
    track_num: u32,
    total_tracks: u32,
    meta: &TrackMetadata,
    album: &AlbumMetadata,
    base_path: &std::path::Path,
) -> Result<()> {
    let output_path = build_save_path(base_path, meta, album);
    if let Some(parent) = output_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    progress::print_track_header(track_num, total_tracks, &meta.title, &output_path);

    let comments = tags::build_comments(album, meta, total_tracks);
    let file = std::fs::File::create(&output_path)?;
    let writer = std::io::BufWriter::new(file);
    let options = Options::best().comment(comments);
    let mut encoder = FlacSampleWriter::new_cdda(writer, options, None)
        .map_err(|e| anyhow!("Failed to build FLAC encoder: {:?}", e))?;

    let start_sector = device.track_first_sector(track_num as u8)?;
    let end_sector = device.track_last_sector(track_num as u8)?;
    if end_sector < start_sector {
        return Err(anyhow!(
            "Invalid sector range for track {}: start={}, end={}",
            track_num,
            start_sector,
            end_sector
        ));
    }
    let seek_res = unsafe { cdio_paranoia_seek(device.paranoia_ptr(), start_sector, 0) };
    if seek_res < 0 {
        return Err(anyhow!(
            "Failed to seek to sector {} for track {}.",
            start_sector,
            track_num
        ));
    }
    let total_sectors = (i64::from(end_sector) - i64::from(start_sector) + 1) as u32;
    let mut current_sector = start_sector;

    let stats = ParanoiaStats::default();
    let mut i32_samples: Vec<i32> = Vec::with_capacity(SAMPLES_PER_SECTOR);

    while current_sector <= end_sector {
        if signal::is_interrupted() {
            print!(
                "\r  {}",
                "Do you want to stop the rip process and quit? [y/N]".bold()
            );
            std::io::stdout().flush()?;
            let mut answer = String::new();
            std::io::stdin().read_line(&mut answer)?;
            if matches!(answer.trim().to_lowercase().as_str(), "y" | "yes") {
                return Err(anyhow!("User interrupted the rip process."));
            }
        }

        let sector_raw_ptr = unsafe { cdio_paranoia_read(device.paranoia_ptr(), Some(read_cb)) };
        if sector_raw_ptr.is_null() {
            return Err(anyhow!("Read error at sector {}.", current_sector));
        }
        let sector_samples: &[i16] =
            unsafe { std::slice::from_raw_parts(sector_raw_ptr as *const i16, SAMPLES_PER_SECTOR) };

        progress::print_progress(current_sector, start_sector, total_sectors, current_glyph());

        i32_samples.clear();
        i32_samples.extend(sector_samples.iter().map(|&s| s as i32));
        encoder
            .write(&i32_samples)
            .map_err(|e| anyhow!("FLAC encoding failed: {:?}", e))?;

        current_sector += 1;
    }

    encoder
        .finalize()
        .map_err(|e| anyhow!("Failed to finalize FLAC: {:?}", e))?;

    if stats.has_issues() {
        progress::print_warning(&stats.summary());
    }
    progress::print_success();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{UNKNOWN_ARTIST, UNKNOWN_TITLE};

    #[test]
    fn default_album_metadata_uses_unknown_in_path() {
        // When no MusicBrainz metadata is found, AlbumMetadata::default()
        // should produce "Unknown Artist" / "Unknown Album" in the save path,
        // not empty segments like "_/___/..."
        let album = AlbumMetadata::default();
        let track = TrackMetadata::from_album(1, 1, &album);
        let base = std::path::Path::new("/tmp/music");

        let path = build_save_path(base, &track, &album);
        assert!(path.starts_with(base));
        let parts: Vec<&str> = path
            .components()
            .map(|c| c.as_os_str().to_str().unwrap())
            .collect();

        assert!(
            parts.contains(&UNKNOWN_ARTIST),
            "save path should contain 'Unknown Artist', got: {:?}",
            parts
        );
        assert!(
            parts.contains(&UNKNOWN_TITLE),
            "save path should contain 'Unknown Album', got: {:?}",
            parts
        );
    }

    #[test]
    fn real_metadata_uses_real_names() {
        let album = AlbumMetadata {
            title: "Test Album".into(),
            artist: "Test Artist".into(),
            ..Default::default()
        };
        let track = TrackMetadata::from_album(1, 1, &album);
        let base = std::path::Path::new("/tmp/music");

        let path = build_save_path(base, &track, &album);
        assert!(path.starts_with(base));
        let parts: Vec<&str> = path
            .components()
            .map(|c| c.as_os_str().to_str().unwrap())
            .collect();

        assert!(parts.contains(&"Test Artist"));
        assert!(parts.contains(&"Test Album"));
    }

    #[test]
    fn multi_disc_adds_disc_folder() {
        let album = AlbumMetadata {
            title: "Album".into(),
            artist: "Artist".into(),
            disc_count: 2,
            disc_number: 1,
            ..Default::default()
        };
        let track = TrackMetadata::from_album(1, 1, &album);
        let base = std::path::Path::new("/tmp/music");

        let path = build_save_path(base, &track, &album);
        assert!(path.starts_with(base));
        let parts: Vec<&str> = path
            .components()
            .map(|c| c.as_os_str().to_str().unwrap())
            .collect();

        assert!(parts.contains(&"Disc_1"));
    }
}
