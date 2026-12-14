use super::{AlbumMetadata, TrackMetadata};

#[test]
fn track_metadata_default_values() {
    let meta = TrackMetadata::default();

    assert_eq!(meta.number, 0);
    assert_eq!(meta.artist, "Unknown Artist");
    assert_eq!(meta.album, "Unknown Album");
}

#[test]
fn track_metadata_custom_values() {
    let meta = TrackMetadata {
        number: 1,
        title: "Test Track".to_string(),
        artist: "Test Artist".to_string(),
        album: "Test Album".to_string(),
        ..TrackMetadata::default()
    };

    assert_eq!(meta.number, 1);
    assert_eq!(meta.title, "Test Track");
    assert_eq!(meta.artist, "Test Artist");
    assert_eq!(meta.album, "Test Album");
}

#[test]
fn track_metadata_no_disc_number() {
    let meta = TrackMetadata {
        number: 3,
        title: "Solo".to_string(),
        artist: "Solo Artist".to_string(),
        album_artist: "Solo Artist".to_string(),
        album: "Solo Album".to_string(),
        disc_number: None,
        date: "2024-01-01".to_string(),
        release_status: "official".to_string(),
        ..Default::default()
    };

    assert_eq!(meta.number, 3);
    assert_eq!(meta.date, "2024-01-01");
}

#[test]
fn album_metadata_construction() {
    let meta = AlbumMetadata {
        title: "Album Title".to_string(),
        artist: "Artist Name".to_string(),
        album_id: "album-uuid".to_string(),
        barcode: "1234567890123".to_string(),
        release_group_id: "rg-uuid".to_string(),
        media_format: "Audio CD".to_string(),
        packaging: "Digipak".to_string(),
        country: "US".to_string(),
        disc_number: 1,
        disc_count: 1,
        tracks: vec![
            ("Track One".to_string(), "track-uuid-1".to_string()),
            ("Track Two".to_string(), "track-uuid-2".to_string()),
        ],
        date: "2024-06-15".to_string(),
        release_status: "official".to_string(),
        ..Default::default()
    };

    assert_eq!(meta.title, "Album Title");
    assert_eq!(meta.artist, "Artist Name");
    assert_eq!(meta.tracks.len(), 2);
    assert_eq!(meta.tracks[0].0, "Track One");
    assert_eq!(meta.disc_number, 1);
}

#[test]
fn track_metadata_debug_output() {
    let meta = TrackMetadata::default();
    let debug_str = format!("{:?}", meta);
    assert!(debug_str.contains("TrackMetadata"));
}

#[test]
fn album_metadata_default_uses_unknown_placeholders() {
    let meta = AlbumMetadata::default();

    assert_eq!(meta.artist, "Unknown Artist");
    assert_eq!(meta.title, "Unknown Album");
}

#[test]
fn album_metadata_debug_output() {
    let meta = AlbumMetadata {
        title: "Test".into(),
        artist: "Artist".into(),
        disc_number: 2,
        disc_count: 3,
        ..Default::default()
    };
    let debug_str = format!("{:?}", meta);
    assert!(debug_str.contains("AlbumMetadata"));
}

#[test]
fn from_album_inherits_album_fields() {
    let album = AlbumMetadata {
        title: "My Album".into(),
        artist: "My Artist".into(),
        disc_number: 1,
        genre: vec!["Rock".to_string()],
        date: "2024-01-01".into(),
        ..Default::default()
    };

    let track = TrackMetadata::from_album(1, 1, &album);
    assert_eq!(track.number, 1);
    assert_eq!(track.artist, "My Artist");
    assert_eq!(track.album_artist, "My Artist");
    assert_eq!(track.album, "My Album");
    assert_eq!(track.date, "2024-01-01");
    assert_eq!(track.genre, vec!["Rock".to_string()]);
}

#[test]
fn from_album_applies_track_overrides() {
    let album = AlbumMetadata {
        title: "My Album".into(),
        artist: "Various Artists".into(),
        disc_number: 1,
        tracks: vec![
            ("Song One".to_string(), "mbid-1".to_string()),
            ("Song Two".to_string(), "mbid-2".to_string()),
        ],
        track_artists: vec![Some("Track One Artist".to_string()), None],
        ..Default::default()
    };

    let track1 = TrackMetadata::from_album(1, 1, &album);
    assert_eq!(track1.title, "Song One");
    assert_eq!(track1.track_id, "mbid-1");
    assert_eq!(track1.artist, "Track One Artist");
    assert_eq!(track1.album_artist, "Various Artists");

    let track2 = TrackMetadata::from_album(2, 1, &album);
    assert_eq!(track2.title, "Song Two");
    assert_eq!(track2.track_id, "mbid-2");
    assert_eq!(track2.artist, "Various Artists");
    assert_eq!(track2.album_artist, "Various Artists");
}

#[test]
fn from_album_falls_back_to_defaults() {
    let album = AlbumMetadata {
        title: "My Album".into(),
        artist: "My Artist".into(),
        disc_number: 1,
        tracks: vec![], // no track entries
        ..Default::default()
    };

    let track = TrackMetadata::from_album(3, 1, &album);
    assert_eq!(track.number, 3);
    assert_eq!(track.title, "Track 3"); // fallback title
    assert!(track.track_id.is_empty());
}

#[test]
fn from_album_handles_non_one_first_track_and_empty_track_artist() {
    let album = AlbumMetadata {
        title: "Mixed Mode".into(),
        artist: "Album Artist".into(),
        tracks: vec![
            ("First Audio".into(), "rec-2".into()),
            ("Second Audio".into(), "rec-3".into()),
        ],
        track_artists: vec![Some(String::new()), Some("Guest".into())],
        ..Default::default()
    };

    let t2 = TrackMetadata::from_album(2, 2, &album);
    assert_eq!(t2.number, 2);
    assert_eq!(t2.title, "First Audio");
    assert_eq!(t2.artist, "Album Artist"); // empty override ignored

    let t3 = TrackMetadata::from_album(3, 2, &album);
    assert_eq!(t3.number, 3);
    assert_eq!(t3.title, "Second Audio");
    assert_eq!(t3.artist, "Guest");
}

#[test]
fn from_album_propagates_and_overrides_rich_metadata() {
    let album = AlbumMetadata {
        title: "Greatest Hits".into(),
        artist: "The Band".into(),
        album_artist_sort: "Band, The".into(),
        disc_id: "DISC_ID_XYZ".into(),
        album_artist_ids: vec!["aa-1".into()],
        disc_subtitle: "Bonus Live Disc".into(),
        original_date: "1991-05-10".into(),
        original_year: "1991".into(),
        release_types: vec!["album".into(), "compilation".into()],
        is_compilation: true,
        labels: vec!["Sub Pop".into()],
        catalog_numbers: vec!["SP 100".into()],
        asin: "B000002UB3".into(),
        script: "Latn".into(),
        language: "eng".into(),
        tracks: vec![
            ("Track A".into(), "rec-a".into()),
            ("Track B".into(), "rec-b".into()),
        ],
        release_track_ids: vec!["rel-trk-a".into(), "rel-trk-b".into()],
        track_artists: vec![Some("Guest Star".into()), None],
        track_artist_sorts: vec![Some("Star, Guest".into()), None],
        track_artist_ids: vec![vec!["guest-1".into(), "guest-2".into()], vec![]],
        ..Default::default()
    };

    let t1 = TrackMetadata::from_album(1, 1, &album);
    assert_eq!(t1.disc_id, "DISC_ID_XYZ");
    assert_eq!(t1.artist_sort, "Star, Guest");
    assert_eq!(t1.album_artist_sort, "Band, The");
    assert_eq!(t1.artist_ids, vec!["guest-1", "guest-2"]);
    assert_eq!(t1.album_artist_ids, vec!["aa-1"]);
    assert_eq!(t1.release_track_id, "rel-trk-a");
    assert_eq!(t1.disc_subtitle, "Bonus Live Disc");
    assert_eq!(t1.original_date, "1991-05-10");
    assert_eq!(t1.original_year, "1991");
    assert_eq!(t1.release_types, vec!["album", "compilation"]);
    assert!(t1.is_compilation);
    assert_eq!(t1.labels, vec!["Sub Pop"]);
    assert_eq!(t1.catalog_numbers, vec!["SP 100"]);
    assert_eq!(t1.asin, "B000002UB3");
    assert_eq!(t1.script, "Latn");
    assert_eq!(t1.language, "eng");

    let t2 = TrackMetadata::from_album(2, 1, &album);
    assert_eq!(t2.artist_sort, "Band, The");
    assert_eq!(t2.artist_ids, vec!["aa-1"]);
    assert_eq!(t2.release_track_id, "rel-trk-b");
}
