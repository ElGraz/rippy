use anyhow::{Result, anyhow};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use sha1::{Digest, Sha1};
use std::fmt::Write;

use crate::cdio::CdDevice;

/// The MusicBrainz spec stores offsets as physical TOC frame numbers, which include
/// the 150-sector lead-in pregap. libcdio returns LBA values starting at 0, so we
/// must add 150 to every offset to match what the spec expects.
const PREGAP_OFFSET: i32 = 150;
const MAX_AUDIO_TRACKS: u32 = 99;

/// On multisession / Enhanced CDs (CD-Extra), the MusicBrainz Disc ID spec
/// subtracts 11,400 sectors (lead-out + lead-in + pregap between sessions)
/// from the lead-out position of the last audio track.
pub(crate) const MULTISESSION_OFFSET: i32 = 11_400;

pub(crate) fn lead_out_offset(
    last_audio_last_sector: i32,
    has_trailing_data: bool,
) -> Result<i32> {
    let base = last_audio_last_sector
        .checked_add(1)
        .and_then(|v| v.checked_add(PREGAP_OFFSET))
        .ok_or_else(|| anyhow!("Lead-out LBA overflow: {}", last_audio_last_sector))?;
    if has_trailing_data {
        base.checked_sub(MULTISESSION_OFFSET)
            .ok_or_else(|| anyhow!("Multisession lead-out LBA underflow: {}", base))
    } else {
        Ok(base)
    }
}

/// CDDA audio frames per second (75 sectors = 1 second).
const SECTORS_PER_SEC: i32 = 75;

/// Computed MusicBrainz Disc ID along with its submission URL and TOC durations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscIdInfo {
    pub id: String,
    pub submission_url: String,
    pub track_durations_secs: Vec<u32>,
    pub total_duration_secs: u32,
}

/// Compute a MusicBrainz Disc ID and submission URL from raw TOC offsets.
///
/// `track_lbas` must contain one starting LBA per track from `first_track..=last_track`.
pub(crate) fn compute_from_offsets(
    first_track: u32,
    last_track: u32,
    lead_out_lba: i32,
    track_lbas: &[i32],
    has_trailing_data: bool,
) -> Result<DiscIdInfo> {
    if first_track == 0 || last_track < first_track || last_track > MAX_AUDIO_TRACKS {
        return Err(anyhow!(
            "Invalid CD TOC track range: first_track={}, last_track={} (must be within 1..={})",
            first_track,
            last_track,
            MAX_AUDIO_TRACKS
        ));
    }

    let expected_tracks = (last_track - first_track + 1) as usize;
    if track_lbas.len() != expected_tracks {
        return Err(anyhow!(
            "Track offset count mismatch: expected {}, got {}",
            expected_tracks,
            track_lbas.len()
        ));
    }

    // Build per-track sector offsets (as expected by the MusicBrainz spec).
    // offsets[0] = lead-out position; offsets[1..=99] = per-track (unused slots stay 0).
    let mut offsets = [0i32; 100];
    offsets[0] = lead_out_offset(lead_out_lba, has_trailing_data)?;

    for (i, &lba) in track_lbas.iter().enumerate() {
        let track_num = first_track as usize + i;
        offsets[track_num] = lba
            .checked_add(PREGAP_OFFSET)
            .ok_or_else(|| anyhow!("Track {} LBA overflow: {}", track_num, lba))?;
    }

    // Hash input: first_track(2) + last_track(2) + 100 offset slots (each 8), all uppercase hex.
    // Pre-allocate capacity: 2 + 2 + (100 * 8) = 804 chars.
    let mut hash_input = String::with_capacity(804);
    write!(hash_input, "{:02X}{:02X}", first_track, last_track).unwrap();
    for &offset in &offsets {
        write!(hash_input, "{:08X}", offset).unwrap();
    }

    // SHA-1 → standard Base64, then MusicBrainz substitutions: + → .  / → _  = → -
    let digest = Sha1::digest(hash_input.as_bytes());
    let b64 = STANDARD.encode(digest);
    let id = b64.replace('+', ".").replace('/', "_").replace('=', "-");

    // MusicBrainz CD TOC submission URL (matches libdiscid's discid_get_submission_url):
    // https://musicbrainz.org/cdtoc/attach?id=<id>&tracks=<count>&toc=<first>+<last>+<leadout>+<t1>+...
    let mut toc = format!("{}+{}+{}", first_track, last_track, offsets[0]);
    for t in first_track..=last_track {
        write!(toc, "+{}", offsets[t as usize]).unwrap();
    }
    let submission_url = format!(
        "https://musicbrainz.org/cdtoc/attach?id={id}&tracks={expected_tracks}&toc={toc}"
    );

    // Derive per-track and total audio durations (in seconds) from TOC offsets.
    let track_durations_secs = (first_track..=last_track)
        .map(|t| {
            let start = offsets[t as usize];
            let end = if t == last_track {
                offsets[0]
            } else {
                offsets[t as usize + 1]
            };
            (end.saturating_sub(start).max(0) / SECTORS_PER_SEC) as u32
        })
        .collect();
    let total_duration_secs =
        (offsets[0].saturating_sub(offsets[first_track as usize]).max(0) / SECTORS_PER_SEC) as u32;

    Ok(DiscIdInfo {
        id,
        submission_url,
        track_durations_secs,
        total_duration_secs,
    })
}

/// Compute a MusicBrainz Disc ID and submission URL from the CD's TOC data.
#[must_use]
pub fn compute(
    device: &mut CdDevice,
    first_track: u32,
    total_tracks: u32,
    has_trailing_data: bool,
) -> Result<DiscIdInfo> {
    if total_tracks == 0 {
        return Err(anyhow!("Cannot compute Disc ID for a disc with 0 tracks."));
    }
    let last_track = first_track
        .checked_add(total_tracks - 1)
        .ok_or_else(|| anyhow!("Track count overflow"))?;
    if first_track == 0 || last_track > MAX_AUDIO_TRACKS {
        return Err(anyhow!(
            "Invalid CD TOC track range: first_track={}, last_track={} (must be within 1..={})",
            first_track,
            last_track,
            MAX_AUDIO_TRACKS
        ));
    }

    let lead_out_lba = device.track_last_sector(last_track as u8)?;
    let needs_multisession_adjust = if has_trailing_data {
        let already_adjusted = device
            .track_first_sector((last_track + 1) as u8)
            .ok()
            .is_some_and(|next_start| lead_out_lba < next_start.saturating_sub(1));
        !already_adjusted
    } else {
        false
    };
    let mut track_lbas = Vec::with_capacity(total_tracks as usize);
    for t in first_track..=last_track {
        track_lbas.push(device.track_first_sector(t as u8)?);
    }

    compute_from_offsets(
        first_track,
        last_track,
        lead_out_lba,
        &track_lbas,
        needs_multisession_adjust,
    )
}

#[cfg(test)]
mod tests;
