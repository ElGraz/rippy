use base64::{Engine as _, engine::general_purpose::STANDARD};
use sha1::{Digest, Sha1};

/// Helper that mirrors the hashing logic in compute_disc_id without requiring libcdio.
fn hash_to_disc_id(hash_input: &str) -> String {
    let digest = Sha1::digest(hash_input.as_bytes());
    let b64 = STANDARD.encode(digest);
    b64.replace('+', ".").replace('/', "_").replace('=', "-")
}

#[test]
fn disc_id_format_contains_no_plus_slash_equals() {
    // MusicBrainz disc IDs must only contain [A-Za-z0-9.-_]
    let input = format!(
        "{:02X}{:02X}{}",
        1u8,
        3u8,
        (0..100)
            .map(|_i| format!("{:08X}", 0i32))
            .collect::<String>()
    );

    let disc_id = hash_to_disc_id(&input);

    // Disc IDs are 28 chars of [A-Za-z0-9._-]
    assert_eq!(disc_id.len(), 28);
    for ch in disc_id.chars() {
        assert!(
            ch.is_ascii_alphanumeric() || ch == '.' || ch == '_' || ch == '-',
            "Disc ID should only contain alphanumeric, '.', '_', or '-' (found '{}')",
            ch
        );
    }
}

#[test]
fn disc_id_length_is_consistent() {
    // SHA-1 produces 20 bytes = 160 bits.
    // Base64 of 20 bytes = ceil(160/6) = 28 chars (no padding needed since 20*4/3 = 26.67 → 28 with padding).
    // After replacing '=', disc ID length should be 28.
    let input = format!(
        "{:02X}{:02X}{}",
        1u8,
        3u8,
        (0..100)
            .map(|_i| format!("{:08X}", 0i32))
            .collect::<String>()
    );

    let disc_id = hash_to_disc_id(&input);
    assert_eq!(disc_id.len(), 28, "Disc ID should be exactly 28 characters");
}

#[test]
fn same_input_produces_same_disc_id() {
    let info1 = super::compute_from_offsets(1, 3, 1500, &[0, 500, 1000], false).unwrap();
    let info2 = super::compute_from_offsets(1, 3, 1500, &[0, 500, 1000], false).unwrap();
    assert_eq!(info1, info2);
}

#[test]
fn different_input_produces_different_disc_id() {
    let info1 = super::compute_from_offsets(1, 3, 1500, &[0, 500, 1000], false).unwrap();
    let info2 = super::compute_from_offsets(1, 4, 2000, &[0, 500, 1000, 1500], false).unwrap();
    assert_ne!(
        info1.id, info2.id,
        "Different inputs should produce different disc IDs"
    );
}

#[test]
fn disc_id_with_realistic_offsets() {
    let info = super::compute_from_offsets(1, 3, 1500, &[0, 500, 1000], false).unwrap();
    assert_eq!(info.id.len(), 28);
    assert!(!info.id.contains('+'));
    assert!(!info.id.contains('/'));
    assert!(!info.id.contains('='));
}

#[test]
fn hash_input_format_with_single_track() {
    let info = super::compute_from_offsets(1, 1, 1000, &[0], false).unwrap();
    assert_eq!(info.id.len(), 28);
    assert!(info.submission_url.contains("&tracks=1&toc=1+1+1151+150"));
}

#[test]
fn compute_from_offsets_matches_manual_hash_and_builds_submission_url() {
    let track_lbas = [0, 500, 1000];
    let info = super::compute_from_offsets(1, 3, 1500, &track_lbas, false).unwrap();

    let mut offsets = vec![1651i32, 150, 650, 1150];
    offsets.extend((4..=99).map(|_| 0i32));
    let mut hash_input = format!("{:02X}{:02X}", 1u8, 3u8);
    for offset in &offsets {
        hash_input.push_str(&format!("{:08X}", offset));
    }

    let expected_id = hash_to_disc_id(&hash_input);
    assert_eq!(info.id, expected_id);
    assert_eq!(
        info.submission_url,
        format!(
            "https://musicbrainz.org/cdtoc/attach?id={expected_id}&tracks=3&toc=1+3+1651+150+650+1150"
        )
    );
}

#[test]
fn compute_from_offsets_supports_non_one_first_track() {
    let info = super::compute_from_offsets(2, 3, 2000, &[500, 1000], false).unwrap();
    assert_eq!(info.id.len(), 28);
    assert!(
        info.submission_url
            .ends_with("&tracks=2&toc=2+3+2151+650+1150"),
        "unexpected submission URL: {}",
        info.submission_url
    );
}

#[test]
fn compute_from_offsets_multisession_adjusts_id_and_url() {
    let single = super::compute_from_offsets(1, 2, 20_000, &[0, 10_000], false).unwrap();
    let multi = super::compute_from_offsets(1, 2, 20_000, &[0, 10_000], true).unwrap();
    assert_ne!(single.id, multi.id);
    assert!(
        multi
            .submission_url
            .ends_with(&format!("&tracks=2&toc=1+2+{}+150+10150", 20_151 - 11_400)),
        "unexpected multisession URL: {}",
        multi.submission_url
    );
}

#[test]
fn compute_from_offsets_rejects_invalid_track_bounds() {
    assert!(super::compute_from_offsets(0, 1, 1000, &[0, 500], false).is_err());
    assert!(super::compute_from_offsets(2, 1, 1000, &[], false).is_err());
    assert!(super::compute_from_offsets(1, 100, 1000, &[0; 100], false).is_err());
    assert!(super::compute_from_offsets(1, 3, 1000, &[0, 500], false).is_err());
}

#[test]
fn compute_from_offsets_rejects_lba_overflow() {
    assert!(super::compute_from_offsets(1, 1, i32::MAX, &[0], false).is_err());
    assert!(super::compute_from_offsets(1, 1, 1000, &[i32::MAX], false).is_err());
}

#[test]
fn lead_out_offset_adjusts_for_multisession_and_checks_overflow() {
    assert_eq!(super::lead_out_offset(20_000, false).unwrap(), 20_151);
    assert_eq!(
        super::lead_out_offset(20_000, true).unwrap(),
        20_151 - 11_400
    );
    assert!(super::lead_out_offset(i32::MAX, false).is_err());
    assert!(super::lead_out_offset(i32::MIN, true).is_err());
}

#[test]
fn compute_from_offsets_derives_track_and_total_durations() {
    // Track 1: 0..7500 (100s), Track 2: 7500..22500 (200s), total = 300s
    let info = super::compute_from_offsets(1, 2, 22_499, &[0, 7_500], false).unwrap();
    assert_eq!(info.track_durations_secs, vec![100, 200]);
    assert_eq!(info.total_duration_secs, 300);
}
