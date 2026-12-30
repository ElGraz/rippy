use std::path::Path;

use super::spinner::with_spinner;
use super::summary::{format_duration, format_release_option, write_disc_summary};
use crate::disc_id::DiscIdInfo;
use crate::models::{AlbumMetadata, AlbumTrack};

fn sample_disc(id: &str, track_durations: Vec<u32>) -> DiscIdInfo {
    let total_duration_secs = track_durations.iter().sum();
    DiscIdInfo {
        id: id.into(),
        submission_url: format!("https://musicbrainz.org/cdtoc/attach?id={id}"),
        track_durations_secs: track_durations,
        total_duration_secs,
    }
}

#[test]
fn format_duration_handles_minutes_and_hours() {
    assert_eq!(format_duration(0), "0:00");
    assert_eq!(format_duration(5), "0:05");
    assert_eq!(format_duration(222), "3:42");
    assert_eq!(format_duration(3661), "1:01:01");
}

#[test]
fn format_release_option_omits_empty_fields() {
    let sparse = AlbumMetadata {
        title: "Minimal".into(),
        ..Default::default()
    };
    assert_eq!(format_release_option(&sparse), "Minimal");

    let rich = AlbumMetadata {
        title: "Anthology".into(),
        date: "2020-11-15".into(),
        country: "GB".into(),
        media_format: "CD".into(),
        packaging: "Digipak".into(),
        labels: vec!["Fiction".into()],
        catalog_numbers: vec!["FIXCD 22".into()],
        barcode: "5099900000001".into(),
        ..Default::default()
    };
    assert_eq!(
        format_release_option(&rich),
        "Anthology — 2020-11-15 · GB · CD · Digipak · Fiction (FIXCD 22) · Barcode 5099900000001"
    );
}

#[test]
fn print_disc_summary_unknown_shows_tracks_durations_and_output() {
    let summary = AlbumMetadata::default();
    let disc = sample_disc("test-id", vec![180, 205, 190, 210, 240]);
    let mut buf = Vec::new();
    write_disc_summary(&mut buf, &summary, 5, &disc, Some(Path::new("/music"))).unwrap();
    let output = String::from_utf8(buf).unwrap();
    assert!(output.contains("5") && output.contains("Track 5"));
    assert!(output.contains("17:05"));
    assert!(output.contains("4:00"));
    assert!(output.contains("/music"));
}

#[test]
fn print_disc_summary_known_renders_rich_metadata_and_tracks() {
    let summary = AlbumMetadata {
        title: "Test Album".into(),
        artist: "Test Artist".into(),
        date: "2020-05-01".into(),
        original_date: "1994-09-20".into(),
        labels: vec!["Warp".into()],
        catalog_numbers: vec!["WARPCD1".into()],
        genre: vec!["Electronic".into(), "Ambient".into()],
        disc_number: 1,
        disc_count: 1,
        tracks: vec![
            AlbumTrack {
                title: "Track 1".into(),
                recording_id: "id-1".into(),
                ..Default::default()
            },
            AlbumTrack {
                title: "Track 2".into(),
                recording_id: "id-2".into(),
                artist: Some("Guest Artist".into()),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let disc = sample_disc("test-id", vec![222, 185]);
    let mut buf = Vec::new();
    write_disc_summary(&mut buf, &summary, 2, &disc, None).unwrap();
    let output = String::from_utf8(buf).unwrap();

    for expected in [
        "test-id",
        "Test Album",
        "Test Artist",
        "2020-05-01",
        "(orig. 1994)",
        "Warp · WARPCD1",
        "Electronic, Ambient",
        "6:47",
        "Track 1",
        "3:42",
        "Track 2",
        "Guest Artist",
        "3:05",
    ] {
        assert!(output.contains(expected), "missing '{expected}' in:\n{output}");
    }
    assert!(!output.contains("Disc     "));
    assert!(!output.contains("track count mismatch"));
}

#[test]
fn write_disc_summary_shows_disc_number_and_subtitle_for_multi_disc() {
    let summary = AlbumMetadata {
        title: "Box Set".into(),
        artist: "Band".into(),
        disc_number: 2,
        disc_count: 3,
        disc_subtitle: "Paris Concert".into(),
        tracks: vec![AlbumTrack {
            title: "Opening".into(),
            recording_id: "id-1".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let disc = sample_disc("box-id", vec![300]);
    let mut buf = Vec::new();
    write_disc_summary(&mut buf, &summary, 1, &disc, None).unwrap();
    let output = String::from_utf8(buf).unwrap();
    assert!(output.contains("2 of 3 — Paris Concert"));
}

#[test]
fn write_disc_summary_warns_on_track_count_mismatch() {
    let summary = AlbumMetadata {
        title: "Test Album".into(),
        artist: "Test Artist".into(),
        tracks: vec![
            AlbumTrack {
                title: "Song One".into(),
                recording_id: "id-1".into(),
                ..Default::default()
            },
            AlbumTrack {
                title: "Song Two".into(),
                recording_id: "id-2".into(),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let disc = sample_disc("test-id", vec![120, 120, 120]);

    let mut buf = Vec::new();
    write_disc_summary(&mut buf, &summary, 3, &disc, None).unwrap();
    let output = String::from_utf8(buf).unwrap();
    assert!(output.contains("track count mismatch (CD: 3, MusicBrainz: 2)"));
    assert!(output.contains("Track 3"));

    let mut buf2 = Vec::new();
    write_disc_summary(&mut buf2, &summary, 1, &sample_disc("test-id", vec![120]), None).unwrap();
    let output2 = String::from_utf8(buf2).unwrap();
    assert!(output2.contains("track count mismatch (CD: 1, MusicBrainz: 2)"));
}

#[test]
fn with_spinner_returns_closure_result() {
    let val = with_spinner("Testing...", || 42);
    assert_eq!(val, 42);
}

#[test]
fn write_rip_summary_clean_and_with_issues() {
    use super::summary::write_rip_summary;
    use crate::ripper::{ParanoiaStats, TrackRipReport};
    use std::time::Duration;

    let clean = vec![
        TrackRipReport {
            number: 1,
            title: "One".into(),
            stats: ParanoiaStats::default(),
        },
        TrackRipReport {
            number: 2,
            title: "Two".into(),
            stats: ParanoiaStats::default(),
        },
    ];
    let mut buf = Vec::new();
    write_rip_summary(&mut buf, &clean, Duration::from_secs(258)).unwrap();
    let out = String::from_utf8(buf).unwrap();
    assert!(out.contains("All 2 tracks ripped cleanly in 4:18."), "got:\n{out}");

    let mut with_issues = clean;
    with_issues[1].stats = ParanoiaStats {
        jitter_fixes: 2,
        scratches: 1,
        ..Default::default()
    };
    let mut buf2 = Vec::new();
    write_rip_summary(&mut buf2, &with_issues, Duration::from_secs(65)).unwrap();
    let out2 = String::from_utf8(buf2).unwrap();
    assert!(out2.contains("Ripped 2 tracks in 1:05 — 1 track had issues:"), "got:\n{out2}");
    assert!(out2.contains("02.") && out2.contains("Two") && out2.contains("2 jitter fixes, 1 scratch"), "got:\n{out2}");
    assert!(!out2.contains("One"), "clean track should not be listed in issues:\n{out2}");
}
