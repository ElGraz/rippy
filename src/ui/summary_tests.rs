use super::summary::write_disc_summary;
use crate::models::AlbumMetadata;

#[test]
fn print_disc_summary_unknown_does_not_panic() {
    let summary = AlbumMetadata::default();
    let mut buf = Vec::new();
    write_disc_summary(&mut buf, &summary, 5, "test-id").unwrap();
    let output = String::from_utf8(buf).unwrap();
    assert!(
        output.contains("5") && output.contains("Track 5"),
        "expected unknown disc summary to display total_tracks=5, got:\n{output}"
    );
}

#[test]
fn print_disc_summary_known_renders_metadata_and_tracks() {
    let summary = AlbumMetadata {
        title: "Test Album".into(),
        artist: "Test Artist".into(),
        disc_number: 1,
        disc_count: 1,
        tracks: vec![
            ("Track 1".into(), "id-1".into()),
            ("Track 2".into(), "id-2".into()),
        ],
        ..Default::default()
    };
    let mut buf = Vec::new();
    write_disc_summary(&mut buf, &summary, 2, "test-id").unwrap();
    let output = String::from_utf8(buf).unwrap();
    assert!(output.contains("test-id"));
    assert!(output.contains("Test Album"));
    assert!(output.contains("Test Artist"));
    assert!(output.contains("Track 1"));
    assert!(output.contains("Track 2"));
    assert!(!output.contains("Disc:"));
    assert!(!output.contains("track count mismatch"));
}

#[test]
fn write_disc_summary_shows_disc_number_for_multi_disc_releases() {
    let summary = AlbumMetadata {
        title: "Box Set".into(),
        artist: "Band".into(),
        disc_number: 2,
        disc_count: 3,
        tracks: vec![("Opening".into(), "id-1".into())],
        ..Default::default()
    };
    let mut buf = Vec::new();
    write_disc_summary(&mut buf, &summary, 1, "box-id").unwrap();
    let output = String::from_utf8(buf).unwrap();
    assert!(output.contains("Disc:"));
    assert!(output.contains("2 of 3"));
}

#[test]
fn write_disc_summary_warns_on_track_count_mismatch() {
    let summary = AlbumMetadata {
        title: "Test Album".into(),
        artist: "Test Artist".into(),
        tracks: vec![
            ("Song One".into(), "id-1".into()),
            ("Song Two".into(), "id-2".into()),
        ],
        ..Default::default()
    };

    let mut buf = Vec::new();
    write_disc_summary(&mut buf, &summary, 3, "test-id").unwrap();
    let output = String::from_utf8(buf).unwrap();
    assert!(
        output.contains("track count mismatch (CD: 3, MusicBrainz: 2)"),
        "expected mismatch warning, got:\n{output}"
    );
    assert!(
        output.contains("Track 3"),
        "expected fallback Track 3 label, got:\n{output}"
    );

    let mut buf2 = Vec::new();
    write_disc_summary(&mut buf2, &summary, 1, "test-id").unwrap();
    let output2 = String::from_utf8(buf2).unwrap();
    assert!(output2.contains("track count mismatch (CD: 1, MusicBrainz: 2)"));
}
