use super::summary::{print_disc_summary, write_disc_summary};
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
fn print_disc_summary_known_does_not_panic() {
    let summary = AlbumMetadata {
        title: "Test Album".into(),
        artist: "Test Artist".into(),
        album_id: String::new(),
        barcode: String::new(),
        release_group_id: String::new(),
        media_format: String::new(),
        packaging: String::new(),
        country: String::new(),
        genre: vec![],
        disc_number: 1,
        disc_count: 1,
        tracks: vec![
            ("Track 1".into(), "id-1".into()),
            ("Track 2".into(), "id-2".into()),
        ],
        track_artists: vec![],
        date: String::new(),
        release_status: String::new(),
    };
    print_disc_summary(&summary, 2, "test-id");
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
}
