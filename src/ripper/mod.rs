use anyhow::{Result, anyhow};
use flac_codec::encode::{FlacSampleWriter, Options};
use libcdio_sys::{cdio_paranoia_read_limited, cdio_paranoia_seek};
use std::cell::{Cell, RefCell};
use std::io::{self, BufRead, Seek, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;

use crate::cdio::CdDevice;
use crate::models::AlbumMetadata;
use crate::models::TrackMetadata;
use crate::tags;
use crate::ui::input;
use crate::ui::progress::{self, ProgressBar, ProgressShared};
use crate::utils::naming::{self, NamingPatterns};
use crate::utils::signal;

const SAMPLES_PER_SECTOR: usize = 1176;
const SECTORS_PER_CHUNK: usize = 8;
const PIPELINE_DEPTH: usize = 16;
const MAX_READ_RETRIES: i32 = 20;
const SEEK_SET: i32 = 0;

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
        // All glyphs are single-codepoint Emoji_Presentation=Yes symbols (2 cells wide)
        // so the progress bar never shifts horizontally as status changes.
        match self {
            Read | Verify => "💿",
            FixupEdge | FixupAtom => "🔧", // jitter corrected
            Scratch => "💥",
            Repair => "🩹",
            Skip => "⏩",
            Drift => "⚡",
            Backoff => "⏪",
            Overlap => "🔗",
            FixupDropped | FixupDuped => "🔄",
            ReadErr => "❌",
        }
    }
}

fn glyph_for_code(code: u8) -> &'static str {
    code.checked_sub(1)
        .and_then(|raw| ParanoiaStatus::from_raw(u32::from(raw)))
        .unwrap_or(ParanoiaStatus::Read)
        .glyph()
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParanoiaStats {
    pub jitter_fixes: u32,
    pub dropped_duped: u32,
    pub skips: u32,
    pub scratches: u32,
    pub read_errors: u32,
}

/// Per-track ripping outcome used for the final post-rip summary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackRipReport {
    pub number: u32,
    pub title: String,
    pub stats: ParanoiaStats,
}

thread_local! {
    static ACTIVE_PROGRESS: RefCell<Option<Arc<ProgressShared>>> = const { RefCell::new(None) };
    static TRACK_STATS: Cell<ParanoiaStats> = Cell::new(ParanoiaStats::default());
}

struct ActiveProgressGuard;

impl ActiveProgressGuard {
    fn new(shared: Arc<ProgressShared>) -> Self {
        ACTIVE_PROGRESS.with(|slot| *slot.borrow_mut() = Some(shared));
        Self
    }
}

impl Drop for ActiveProgressGuard {
    fn drop(&mut self) {
        ACTIVE_PROGRESS.with(|slot| *slot.borrow_mut() = None);
    }
}

impl ParanoiaStats {
    fn record(&mut self, status: ParanoiaStatus) {
        use ParanoiaStatus::*;
        match status {
            FixupEdge | FixupAtom => self.jitter_fixes += 1,
            FixupDropped | FixupDuped => self.dropped_duped += 1,
            Skip => self.skips += 1,
            Scratch => self.scratches += 1,
            ReadErr => self.read_errors += 1,
            Read | Verify | Repair | Drift | Backoff | Overlap => {}
        }
    }

    #[must_use]
    pub fn has_issues(&self) -> bool {
        self.jitter_fixes > 0
            || self.dropped_duped > 0
            || self.skips > 0
            || self.scratches > 0
            || self.read_errors > 0
    }

    pub fn summary(&self) -> String {
        format!(
            "jitter fixes: {}, dropped/duped samples: {}, skips: {}, scratches: {}, read errors: {}",
            self.jitter_fixes, self.dropped_duped, self.skips, self.scratches, self.read_errors,
        )
    }

    /// Concise summary listing only non-zero issue counts.
    #[must_use]
    pub fn compact_summary(&self) -> String {
        let items = [
            (self.jitter_fixes, "jitter fix", "jitter fixes"),
            (self.dropped_duped, "dropped/duped sample", "dropped/duped samples"),
            (self.skips, "skip", "skips"),
            (self.scratches, "scratch", "scratches"),
            (self.read_errors, "read error", "read errors"),
        ];
        items
            .into_iter()
            .filter(|(n, _, _)| *n > 0)
            .map(|(n, singular, plural)| format!("{n} {}", if n == 1 { singular } else { plural }))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// The FFI-visible callback. No user data is available, so it forwards into
/// thread-local state for the current track's issue counters, live sector progress,
/// and paranoia status glyph.
unsafe extern "C" fn read_cb(
    inpos: std::ffi::c_long,
    raw_status: libcdio_sys::paranoia_cb_mode_t,
) {
    // C enum underlying signedness varies across platforms/bindgen targets.
    #[allow(clippy::unnecessary_cast)]
    let raw_u32 = raw_status as u32;
    let Some(status) = ParanoiaStatus::from_raw(raw_u32) else {
        return;
    };
    TRACK_STATS.with(|cell| {
        let mut stats = cell.get();
        stats.record(status);
        cell.set(stats);
    });
    ACTIVE_PROGRESS.with(|slot| {
        let slot = slot.borrow();
        let Some(shared) = slot.as_ref() else {
            return;
        };
        if matches!(status, ParanoiaStatus::Read | ParanoiaStatus::Verify)
            && let Ok(sector) = i32::try_from(inpos / SAMPLES_PER_SECTOR as std::ffi::c_long)
        {
            shared.advance_sector(sector);
        }
        if status.is_noteworthy() {
            shared.set_glyph_code((raw_u32 + 1) as u8);
        }
    });
}

// --- build_save_path ------------------------------------------------------

/// Build the save directory and filename for a track from its metadata and naming patterns.
#[must_use]
pub fn build_save_path(
    base_path: &std::path::Path,
    meta: &TrackMetadata,
    album: &AlbumMetadata,
    patterns: &NamingPatterns,
) -> std::path::PathBuf {
    naming::render_save_path(base_path, meta, album, patterns)
}

/// Returns the target `.flac` paths for this disc that already exist on disk.
#[must_use]
pub fn find_existing_targets(
    first_track: u32,
    total_tracks: u32,
    album: &AlbumMetadata,
    base_path: &std::path::Path,
    patterns: &NamingPatterns,
) -> Vec<std::path::PathBuf> {
    (first_track..first_track + total_tracks)
        .map(|track_idx| {
            let meta = TrackMetadata::from_album(track_idx, first_track, album);
            build_save_path(base_path, &meta, album, patterns)
        })
        .filter(|p| p.exists())
        .collect()
}

/// Typed error returned when the user confirms aborting via Ctrl+C.
#[derive(Debug)]
pub struct UserInterrupted;

impl std::fmt::Display for UserInterrupted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "User interrupted the rip process.")
    }
}

impl std::error::Error for UserInterrupted {}

/// Builds the temporary `.part` path used while a track is being ripped.
fn part_path_for(output_path: &std::path::Path) -> std::path::PathBuf {
    let mut os = output_path.as_os_str().to_os_string();
    os.push(".part");
    std::path::PathBuf::from(os)
}

/// Runs `write_fn` against a temporary `.part` file, renaming it to `output_path`
/// on success or removing the partial file on any error.
fn write_atomically(
    output_path: &std::path::Path,
    write_fn: impl FnOnce(&std::path::Path) -> Result<()>,
) -> Result<()> {
    use anyhow::Context;

    let part_path = part_path_for(output_path);
    match write_fn(&part_path) {
        Ok(()) => {
            std::fs::rename(&part_path, output_path).with_context(|| {
                format!(
                    "Failed to move temporary file '{}' to '{}'",
                    part_path.display(),
                    output_path.display()
                )
            })?;
            Ok(())
        }
        Err(e) => {
            let _ = std::fs::remove_file(&part_path);
            Err(e)
        }
    }
}

/// Prompts the user to confirm aborting on Ctrl+C, clearing the active progress line first.
/// Returns `Ok(true)` on `y`/`yes` or EOF (closed stdin), `Ok(false)` otherwise.
fn confirm_interrupt<R: BufRead, W: Write>(reader: &mut R, writer: &mut W) -> io::Result<bool> {
    write!(writer, "\r\x1b[2K")?;
    Ok(input::confirm_from_opt(
        reader,
        writer,
        "Do you want to stop the rip process and quit?",
    )?
    .unwrap_or(true))
}

/// Pipelines CDDA sector reads with background FLAC encoding over a bounded channel.
/// Uses `thread::scope` so the worker is guaranteed to be joined before returning, and
/// cancels immediately on abort/error without draining queued chunks or finalizing.
fn encode_pipelined<W: Write + Seek + Send>(
    mut encoder: FlacSampleWriter<W>,
    track_num: u32,
    produce: impl FnOnce(&mut dyn FnMut(&[i16]) -> Result<()>) -> Result<()>,
) -> Result<()> {
    let chunk_cap = SAMPLES_PER_SECTOR * SECTORS_PER_CHUNK;
    let cancel = AtomicBool::new(false);

    thread::scope(|s| -> Result<()> {
        let (tx, rx) = mpsc::sync_channel::<Vec<i16>>(PIPELINE_DEPTH);
        let worker = s.spawn(|| -> Result<()> {
            let mut i32_buf = Vec::with_capacity(chunk_cap);
            for chunk in rx {
                if cancel.load(Ordering::Relaxed) {
                    return Ok(());
                }
                i32_buf.clear();
                i32_buf.extend(chunk.into_iter().map(i32::from));
                encoder.write(&i32_buf).map_err(|e| {
                    anyhow!("FLAC encoding failed on track {}: {:?}", track_num, e)
                })?;
            }
            if !cancel.load(Ordering::Relaxed) {
                encoder.finalize().map_err(|e| {
                    anyhow!("Failed to finalize FLAC for track {}: {:?}", track_num, e)
                })?;
            }
            Ok(())
        });

        let mut chunk = Vec::with_capacity(chunk_cap);
        let mut send_failed = false;
        let mut push = |samples: &[i16]| -> Result<()> {
            chunk.extend_from_slice(samples);
            if chunk.len() >= chunk_cap {
                let batch = std::mem::replace(&mut chunk, Vec::with_capacity(chunk_cap));
                if tx.send(batch).is_err() {
                    send_failed = true;
                    return Err(anyhow!("FLAC encoder exited early on track {track_num}"));
                }
            }
            Ok(())
        };

        let read_res = produce(&mut push);
        if read_res.is_ok() && !chunk.is_empty() && tx.send(chunk).is_err() {
            send_failed = true;
        }
        if read_res.is_err() && !send_failed {
            cancel.store(true, Ordering::Relaxed);
        }
        drop(tx);

        let enc_res = worker
            .join()
            .map_err(|_| anyhow!("FLAC encoder thread panicked on track {track_num}"))?;

        if send_failed {
            enc_res?;
            return read_res
                .and_then(|()| Err(anyhow!("FLAC encoder exited early on track {track_num}")));
        }
        read_res?;
        enc_res
    })
}

/// Computes the effective last readable audio sector for a track.
///
/// On multisession / Enhanced CDs (CD-Extra), the TOC places the trailing data
/// track 11,400 sectors (lead-out + lead-in + pregap) after session 1 ends.
/// `libcdio-paranoia` already subtracts this gap in `cdio_cddap_track_lastsector`
/// when `FixupTOC` detects CD-Extra (`raw_end_sector < next_track_first_sector - 1`),
/// but falls back to `next_track_first_sector - 1` when multisession detection is
/// unavailable or for single-audio-track CD-Extra discs. In that fallback case we
/// subtract `MULTISESSION_OFFSET` ourselves so `cdparanoia` does not read into
/// the unreadable inter-session gap.
fn effective_end_sector(
    raw_end_sector: i32,
    next_track_first_sector: Option<i32>,
    is_last_audio_before_data: bool,
) -> Result<i32> {
    if !is_last_audio_before_data {
        return Ok(raw_end_sector);
    }
    let already_adjusted = next_track_first_sector
        .is_some_and(|next_start| raw_end_sector < next_start.saturating_sub(1));
    if already_adjusted {
        return Ok(raw_end_sector);
    }
    raw_end_sector
        .checked_sub(crate::disc_id::MULTISESSION_OFFSET)
        .ok_or_else(|| {
            anyhow!(
                "Multisession end sector underflow: {} - {}",
                raw_end_sector,
                crate::disc_id::MULTISESSION_OFFSET
            )
        })
}

// --- rip_and_encode_track -------------------------------------------------

pub fn rip_and_encode_track(
    device: &mut CdDevice,
    cd_track: u32,
    total_tracks: u32,
    meta: &TrackMetadata,
    album: &AlbumMetadata,
    output_path: &std::path::Path,
    is_last_audio_before_data: bool,
) -> Result<ParanoiaStats> {
    use anyhow::Context;

    if let Some(parent) = output_path.parent() {
        std::fs::create_dir_all(parent).with_context(|| {
            format!("Failed to create output directory '{}'", parent.display())
        })?;
    }
    progress::print_track_header(meta.number, total_tracks, &meta.title, output_path);

    let start_sector = device.track_first_sector(cd_track as u8)?;
    let raw_end_sector = device.track_last_sector(cd_track as u8)?;
    let next_track_first = if is_last_audio_before_data {
        device.track_first_sector((cd_track + 1) as u8).ok()
    } else {
        None
    };
    let end_sector =
        effective_end_sector(raw_end_sector, next_track_first, is_last_audio_before_data)?;
    if end_sector < start_sector {
        return Err(anyhow!(
            "Invalid sector range for track {} (CD track {}): start={}, end={}",
            meta.number,
            cd_track,
            start_sector,
            end_sector
        ));
    }
    let seek_res = unsafe { cdio_paranoia_seek(device.paranoia_ptr(), start_sector, SEEK_SET) };
    if seek_res < 0 {
        return Err(anyhow!(
            "Failed to seek to sector {} for track {} (libcdio error {}).",
            start_sector,
            meta.number,
            seek_res
        ));
    }
    let total_sectors = (i64::from(end_sector) - i64::from(start_sector) + 1) as u32;
    let comments = tags::build_comments(album, meta, total_tracks);

    TRACK_STATS.with(|cell| cell.set(ParanoiaStats::default()));

    write_atomically(output_path, |part_path| {
        let file = std::fs::File::create(part_path).with_context(|| {
            format!("Failed to create temporary file '{}'", part_path.display())
        })?;
        let writer = std::io::BufWriter::new(file);
        let options = Options::best().comment(comments);
        let encoder = FlacSampleWriter::new_cdda(writer, options, None)
            .map_err(|e| anyhow!("Failed to build FLAC encoder for track {}: {:?}", meta.number, e))?;

        let progress_bar = ProgressBar::start(start_sector, total_sectors, glyph_for_code);
        let _progress_guard = ActiveProgressGuard::new(progress_bar.shared());

        encode_pipelined(encoder, meta.number, |push_sector| {
            let mut current_sector = start_sector;
            while current_sector <= end_sector {
                if signal::is_interrupted() {
                    progress_bar.set_paused(true);
                    let mut stdin = io::stdin().lock();
                    let mut stdout = io::stdout().lock();
                    if confirm_interrupt(&mut stdin, &mut stdout)? {
                        return Err(UserInterrupted.into());
                    }
                    signal::reset();
                    progress_bar.set_paused(false);
                }

                let sector_raw_ptr = unsafe {
                    cdio_paranoia_read_limited(
                        device.paranoia_ptr(),
                        Some(read_cb),
                        MAX_READ_RETRIES,
                    )
                };
                if sector_raw_ptr.is_null() {
                    return Err(anyhow!(
                        "Read error on track {} at sector {}.",
                        meta.number,
                        current_sector
                    ));
                }
                let sector_samples: &[i16] = unsafe {
                    std::slice::from_raw_parts(sector_raw_ptr as *const i16, SAMPLES_PER_SECTOR)
                };

                progress_bar.set_sector(current_sector);
                push_sector(sector_samples)?;

                current_sector += 1;
            }
            Ok(())
        })?;

        progress_bar.finish();
        Ok(())
    })?;

    let stats = TRACK_STATS.with(Cell::get);
    if stats.has_issues() {
        progress::print_warning(&stats.summary());
    }
    progress::print_success();
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AlbumTrack, UNKNOWN_ARTIST, UNKNOWN_TITLE};

    #[test]
    fn default_album_metadata_uses_unknown_in_path() {
        // When no MusicBrainz metadata is found, AlbumMetadata::default()
        // should produce "Unknown Artist" / "Unknown Album" in the save path,
        // not empty segments like "_/___/..."
        let album = AlbumMetadata::default();
        let track = TrackMetadata::from_album(1, 1, &album);
        let base = std::path::Path::new("/tmp/music");

        let path = build_save_path(base, &track, &album, &NamingPatterns::default());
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

        let path = build_save_path(base, &track, &album, &NamingPatterns::default());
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

        let path = build_save_path(base, &track, &album, &NamingPatterns::default());
        assert!(path.starts_with(base));
        let parts: Vec<&str> = path
            .components()
            .map(|c| c.as_os_str().to_str().unwrap())
            .collect();

        assert!(parts.contains(&"Disc_1"));
    }

    #[test]
    fn compilation_tracks_stay_under_album_artist_directory() {
        let album = AlbumMetadata {
            title: "Greatest Hits".into(),
            artist: "Various Artists".into(),
            tracks: vec![AlbumTrack {
                title: "Track 1".into(),
                recording_id: "rec-1".into(),
                artist: Some("Featured Artist".into()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let track = TrackMetadata::from_album(1, 1, &album);
        assert_eq!(track.artist, "Featured Artist");

        let base = std::path::Path::new("/tmp/music");
        let path = build_save_path(base, &track, &album, &NamingPatterns::default());
        let parts: Vec<&str> = path
            .components()
            .map(|c| c.as_os_str().to_str().unwrap())
            .collect();
        assert!(parts.contains(&"Various Artists"));
        assert!(!parts.contains(&"Featured Artist"));
    }

    #[test]
    fn read_cb_populates_paranoia_stats() {
        TRACK_STATS.with(|cell| cell.set(ParanoiaStats::default()));
        unsafe {
            read_cb(0, 0); // Read (ignored)
            read_cb(1, 2); // FixupEdge -> jitter_fixes
            read_cb(2, 4); // Scratch -> scratches
            read_cb(3, 6); // Skip -> skips
            read_cb(4, 10); // FixupDropped -> dropped_duped
            read_cb(5, 12); // ReadErr -> read_errors
        }
        let stats = TRACK_STATS.with(Cell::get);
        assert!(stats.has_issues());
        assert_eq!(stats.jitter_fixes, 1);
        assert_eq!(stats.scratches, 1);
        assert_eq!(stats.skips, 1);
        assert_eq!(stats.dropped_duped, 1);
        assert_eq!(stats.read_errors, 1);
    }

    #[test]
    fn part_path_appends_part_extension() {
        let p = std::path::Path::new("/tmp/01 - Song.flac");
        assert_eq!(
            part_path_for(p),
            std::path::PathBuf::from("/tmp/01 - Song.flac.part")
        );
    }

    #[test]
    fn write_atomically_renames_on_success_and_cleans_up_on_error() {
        let tmp_dir = std::env::temp_dir().join(format!("rippy_atomic_{}", std::process::id()));
        std::fs::create_dir_all(&tmp_dir).unwrap();

        let ok_path = tmp_dir.join("01 - Good.flac");
        write_atomically(&ok_path, |part| {
            std::fs::write(part, b"flac-bytes")?;
            assert!(part.exists());
            assert!(!ok_path.exists());
            Ok(())
        })
        .unwrap();
        assert!(ok_path.exists());
        assert!(!part_path_for(&ok_path).exists());
        assert_eq!(std::fs::read(&ok_path).unwrap(), b"flac-bytes");

        let err_path = tmp_dir.join("02 - Aborted.flac");
        let res = write_atomically(&err_path, |part| {
            std::fs::write(part, b"partial-corrupt")?;
            Err(anyhow!("User interrupted the rip process."))
        });
        assert!(res.is_err());
        assert!(!err_path.exists());
        assert!(!part_path_for(&err_path).exists());

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn paranoia_status_from_raw_and_noteworthy() {
        for raw in 0..=12 {
            let st = ParanoiaStatus::from_raw(raw).expect("valid raw status");
            assert_eq!(st.is_noteworthy(), raw >= 2);
            assert!(!st.glyph().is_empty());
        }
        assert!(ParanoiaStatus::from_raw(13).is_none());
        assert!(ParanoiaStatus::from_raw(u32::MAX).is_none());
    }

    #[test]
    fn paranoia_stats_no_issues_and_summary_formatting() {
        let mut stats = ParanoiaStats::default();
        assert!(!stats.has_issues());
        stats.record(ParanoiaStatus::Read);
        stats.record(ParanoiaStatus::Verify);
        stats.record(ParanoiaStatus::Overlap);
        assert!(!stats.has_issues());

        stats.record(ParanoiaStatus::FixupAtom);
        stats.record(ParanoiaStatus::FixupEdge);
        stats.record(ParanoiaStatus::ReadErr);
        assert!(stats.has_issues());
        assert_eq!(
            stats.summary(),
            "jitter fixes: 2, dropped/duped samples: 0, skips: 0, scratches: 0, read errors: 1"
        );
        assert_eq!(stats.compact_summary(), "2 jitter fixes, 1 read error");
    }

    #[test]
    fn build_save_path_sanitizes_names_and_zero_pads_track_numbers() {
        let album = AlbumMetadata {
            title: "Vol. 1: Live/Unplugged".into(),
            artist: "AC/DC".into(),
            tracks: vec![AlbumTrack {
                title: "Back: In Black?".into(),
                recording_id: "rec-1".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let track = TrackMetadata::from_album(1, 1, &album);
        let path = build_save_path(
            std::path::Path::new("/music"),
            &track,
            &album,
            &NamingPatterns::default(),
        );
        assert_eq!(
            path,
            std::path::PathBuf::from("/music/AC_DC/Vol. 1_ Live_Unplugged/01 - Back_ In Black_.flac")
        );
    }

    #[test]
    fn glyph_for_code_maps_codes_and_uses_read_default() {
        assert_eq!(glyph_for_code(0), "💿");
        assert_eq!(glyph_for_code(3), "🔧"); // raw 2 = FixupEdge
        assert_eq!(glyph_for_code(5), "💥"); // raw 4 = Scratch
        assert_eq!(glyph_for_code(13), "❌"); // raw 12 = ReadErr
        assert_eq!(glyph_for_code(255), "💿");

        // All glyphs are single-codepoint Emoji_Presentation=Yes (no U+FE0F) for uniform 2-cell width.
        for raw in 0..=12 {
            let g = ParanoiaStatus::from_raw(raw).unwrap().glyph();
            assert_eq!(g.chars().count(), 1, "glyph {g:?} should be a single codepoint");
        }
    }

    #[test]
    fn user_interrupted_downcasts_even_when_wrapped_with_context() {
        let err: anyhow::Error = anyhow::Error::new(UserInterrupted).context("Ripping track 3");
        assert!(err.downcast_ref::<UserInterrupted>().is_some());
        assert!(format!("{:#}", err).contains("User interrupted"));
    }

    #[test]
    fn write_atomically_rename_error_includes_paths() {
        let missing_dest = std::path::Path::new("/nonexistent/rippy_dir/track.flac");
        let err = write_atomically(missing_dest, |_part| Ok(())).unwrap_err();
        let msg = format!("{:#}", err);
        assert!(msg.contains("track.flac.part"), "missing part path: {msg}");
        assert!(msg.contains("track.flac"), "missing dest path: {msg}");
    }

    #[test]
    fn confirm_interrupt_clears_line_and_handles_yes_no_eof() {
        let mut out = Vec::new();
        assert!(confirm_interrupt(&mut io::Cursor::new("y\n"), &mut out).unwrap());
        let rendered = String::from_utf8(out).unwrap();
        assert!(rendered.starts_with("\r\x1b[2K"));

        assert!(confirm_interrupt(&mut io::Cursor::new("YES\n"), &mut Vec::new()).unwrap());
        assert!(!confirm_interrupt(&mut io::Cursor::new("n\n"), &mut Vec::new()).unwrap());
        assert!(!confirm_interrupt(&mut io::Cursor::new("\n"), &mut Vec::new()).unwrap());
        assert!(confirm_interrupt(&mut io::Cursor::new(""), &mut Vec::new()).unwrap()); // EOF
    }

    #[test]
    fn encode_pipelined_encodes_chunks_and_tail_to_valid_flac() {
        let mut buf = Vec::new();
        let encoder =
            FlacSampleWriter::new_cdda(io::Cursor::new(&mut buf), Options::fast(), None).unwrap();

        let sector = vec![1000i16; SAMPLES_PER_SECTOR];
        // 11 sectors = 1 full 8-sector chunk + 3-sector tail
        encode_pipelined(encoder, 1, |push| {
            for _ in 0..11 {
                push(&sector)?;
            }
            Ok(())
        })
        .unwrap();

        assert!(buf.starts_with(b"fLaC"), "expected valid FLAC magic header");
        assert!(buf.len() > 64, "expected non-empty FLAC payload");
    }

    #[test]
    fn encode_pipelined_cancels_cleanly_on_abort() {
        let mut buf = Vec::new();
        let encoder =
            FlacSampleWriter::new_cdda(io::Cursor::new(&mut buf), Options::fast(), None).unwrap();

        let err = encode_pipelined(encoder, 1, |push| {
            push(&vec![0i16; SAMPLES_PER_SECTOR])?;
            Err(UserInterrupted.into())
        })
        .unwrap_err();
        assert!(err.downcast_ref::<UserInterrupted>().is_some());
    }

    #[test]
    fn read_cb_advances_progress_sector_monotonically() {
        let bar = ProgressBar::start(100, 100, glyph_for_code);
        let shared = bar.shared();
        let _guard = ActiveProgressGuard::new(Arc::clone(&shared));

        unsafe {
            // PARANOIA_CB_READ (0) at sector 125 -> inpos = 125 * 1176
            read_cb(125 * SAMPLES_PER_SECTOR as std::ffi::c_long, 0);
            assert_eq!(shared.current_sector(), 125);

            // PARANOIA_CB_VERIFY (1) at earlier sector 115 -> must not regress
            read_cb(115 * SAMPLES_PER_SECTOR as std::ffi::c_long, 1);
            assert_eq!(shared.current_sector(), 125);

            // PARANOIA_CB_VERIFY (1) at sector 150 -> advances
            read_cb(150 * SAMPLES_PER_SECTOR as std::ffi::c_long, 1);
            assert_eq!(shared.current_sector(), 150);
        }

        bar.finish();
    }

    #[test]
    fn find_existing_targets_detects_existing_flacs() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "rippy_existing_targets_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp_dir);

        let album = AlbumMetadata {
            title: "My Album".into(),
            artist: "My Artist".into(),
            tracks: vec![
                AlbumTrack {
                    title: "First".into(),
                    recording_id: "rec-1".into(),
                    ..Default::default()
                },
                AlbumTrack {
                    title: "Second".into(),
                    recording_id: "rec-2".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };

        let patterns = NamingPatterns::default();

        // Nothing exists yet
        assert!(find_existing_targets(1, 2, &album, &tmp_dir, &patterns).is_empty());

        // Create only track 2's target file (also test non-1 first_track Mixed-Mode CD)
        let t2_meta = TrackMetadata::from_album(3, 2, &album);
        let t2_path = build_save_path(&tmp_dir, &t2_meta, &album, &patterns);
        std::fs::create_dir_all(t2_path.parent().unwrap()).unwrap();
        std::fs::write(&t2_path, b"existing").unwrap();

        let found = find_existing_targets(2, 2, &album, &tmp_dir, &patterns);
        assert_eq!(found, vec![t2_path]);

        // Custom pattern looks in its own target location
        let custom = NamingPatterns {
            disc_path: "{album}".into(),
            track_filename: "{number} - {title}".into(),
        };
        assert!(find_existing_targets(2, 2, &album, &tmp_dir, &custom).is_empty());
        let custom_path = build_save_path(&tmp_dir, &t2_meta, &album, &custom);
        std::fs::create_dir_all(custom_path.parent().unwrap()).unwrap();
        std::fs::write(&custom_path, b"existing-custom").unwrap();
        assert_eq!(
            find_existing_targets(2, 2, &album, &tmp_dir, &custom),
            vec![custom_path]
        );

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn effective_end_sector_handles_normal_and_multisession_tracks() {
        // Non-last audio track (or non-Enhanced CD): never adjusted.
        assert_eq!(effective_end_sector(29_999, Some(30_000), false).unwrap(), 29_999);
        assert_eq!(effective_end_sector(29_999, None, false).unwrap(), 29_999);

        // Last audio track before data when libcdio did NOT subtract the 11,400-sector gap.
        assert_eq!(
            effective_end_sector(29_999, Some(30_000), true).unwrap(),
            29_999 - crate::disc_id::MULTISESSION_OFFSET
        );
        assert_eq!(
            effective_end_sector(29_999, None, true).unwrap(),
            29_999 - crate::disc_id::MULTISESSION_OFFSET
        );

        // Last audio track before data when libcdio ALREADY subtracted the 11,400-sector gap:
        // must NOT double-subtract.
        let already_adjusted = 30_000 - crate::disc_id::MULTISESSION_OFFSET - 1;
        assert_eq!(
            effective_end_sector(already_adjusted, Some(30_000), true).unwrap(),
            already_adjusted
        );

        // Underflow returns an error.
        assert!(effective_end_sector(i32::MIN, None, true).is_err());
    }

    #[test]
    fn encode_pipelined_propagates_encoder_failure_even_when_producer_succeeds() {
        struct FailingWriter {
            written: usize,
            fail: Arc<AtomicBool>,
        }

        impl Write for FailingWriter {
            fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
                if self.fail.load(Ordering::Acquire) {
                    return Err(io::Error::new(io::ErrorKind::BrokenPipe, "disk full"));
                }
                self.written += buf.len();
                Ok(buf.len())
            }

            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }

        impl Seek for FailingWriter {
            fn seek(&mut self, _pos: io::SeekFrom) -> io::Result<u64> {
                Ok(self.written as u64)
            }
        }

        let fail = Arc::new(AtomicBool::new(false));
        let writer = FailingWriter {
            written: 0,
            fail: Arc::clone(&fail),
        };
        let encoder = FlacSampleWriter::new_cdda(writer, Options::fast(), None).unwrap();
        // Trigger I/O errors on all writes after the FLAC header is written.
        fail.store(true, Ordering::Release);

        let sector = vec![1234i16; SAMPLES_PER_SECTOR];
        let res = encode_pipelined(encoder, 3, |push| {
            // Produce enough sectors to fill multiple chunks + a tail chunk.
            for _ in 0..(SECTORS_PER_CHUNK * 4 + 3) {
                if push(&sector).is_err() {
                    break;
                }
            }
            Ok(())
        });

        let err = res.expect_err("encode_pipelined must never return Ok(()) when encoder fails");
        let msg = format!("{:#}", err);
        assert!(
            msg.contains("track 3"),
            "expected track number in error message, got: {msg}"
        );
    }
}
