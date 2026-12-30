use super::{AlbumMetadata, AlbumTrack, TrackMetadata};

#[test]
fn track_metadata_default_values() {
    let meta = TrackMetadata::default();

    assert_eq!(meta.number, 0);
    assert!(meta.title.is_empty());
    assert_eq!(meta.artist, "Unknown Artist");
    assert!(meta.artist_sort.is_empty());
    assert!(meta.artist_ids.is_empty());
    assert!(meta.track_id.is_empty());
    assert!(meta.release_track_id.is_empty());
}

#[test]
fn track_metadata_custom_values() {
    let meta = TrackMetadata {
        number: 1,
        title: "Test Track".to_string(),
        artist: "Test Artist".to_string(),
        track_id: "rec-1".to_string(),
        ..TrackMetadata::default()
    };

    assert_eq!(meta.number, 1);
    assert_eq!(meta.title, "Test Track");
    assert_eq!(meta.artist, "Test Artist");
    assert_eq!(meta.track_id, "rec-1");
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
            AlbumTrack {
                title: "Track One".to_string(),
                recording_id: "track-uuid-1".to_string(),
                ..Default::default()
            },
            AlbumTrack {
                title: "Track Two".to_string(),
                recording_id: "track-uuid-2".to_string(),
                ..Default::default()
            },
        ],
        date: "2024-06-15".to_string(),
        release_status: "official".to_string(),
        ..Default::default()
    };

    assert_eq!(meta.title, "Album Title");
    assert_eq!(meta.artist, "Artist Name");
    assert_eq!(meta.tracks.len(), 2);
    assert_eq!(meta.tracks[0].title, "Track One");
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
fn from_album_inherits_album_artist_defaults() {
    let album = AlbumMetadata {
        title: "My Album".into(),
        artist: "My Artist".into(),
        album_artist_sort: "Artist, My".into(),
        album_artist_ids: vec!["aa-1".into()],
        disc_number: 1,
        ..Default::default()
    };

    let track = TrackMetadata::from_album(1, 1, &album);
    assert_eq!(track.number, 1);
    assert_eq!(track.artist, "My Artist");
    assert_eq!(track.artist_sort, "Artist, My");
    assert_eq!(track.artist_ids, vec!["aa-1"]);
}

#[test]
fn from_album_applies_track_overrides() {
    let album = AlbumMetadata {
        title: "My Album".into(),
        artist: "Various Artists".into(),
        disc_number: 1,
        tracks: vec![
            AlbumTrack {
                title: "Song One".to_string(),
                recording_id: "mbid-1".to_string(),
                artist: Some("Track One Artist".to_string()),
                ..Default::default()
            },
            AlbumTrack {
                title: "Song Two".to_string(),
                recording_id: "mbid-2".to_string(),
                artist: None,
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    let track1 = TrackMetadata::from_album(1, 1, &album);
    assert_eq!(track1.title, "Song One");
    assert_eq!(track1.track_id, "mbid-1");
    assert_eq!(track1.artist, "Track One Artist");

    let track2 = TrackMetadata::from_album(2, 1, &album);
    assert_eq!(track2.title, "Song Two");
    assert_eq!(track2.track_id, "mbid-2");
    assert_eq!(track2.artist, "Various Artists");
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
            AlbumTrack {
                title: "First Audio".into(),
                recording_id: "rec-2".into(),
                artist: Some(String::new()),
                ..Default::default()
            },
            AlbumTrack {
                title: "Second Audio".into(),
                recording_id: "rec-3".into(),
                artist: Some("Guest".into()),
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    let t2 = TrackMetadata::from_album(2, 2, &album);
    assert_eq!(t2.number, 1); // 1-based audio track number
    assert_eq!(t2.title, "First Audio");
    assert_eq!(t2.artist, "Album Artist"); // empty override ignored

    let t3 = TrackMetadata::from_album(3, 2, &album);
    assert_eq!(t3.number, 2);
    assert_eq!(t3.title, "Second Audio");
    assert_eq!(t3.artist, "Guest");
}

#[test]
fn from_album_propagates_and_overrides_rich_metadata() {
    let album = AlbumMetadata {
        title: "Greatest Hits".into(),
        artist: "The Band".into(),
        album_artist_sort: "Band, The".into(),
        album_artist_ids: vec!["aa-1".into()],
        tracks: vec![
            AlbumTrack {
                title: "Track A".into(),
                recording_id: "rec-a".into(),
                release_track_id: "rel-trk-a".into(),
                artist: Some("Guest Star".into()),
                artist_sort: Some("Star, Guest".into()),
                artist_ids: vec!["guest-1".into(), "guest-2".into()],
            },
            AlbumTrack {
                title: "Track B".into(),
                recording_id: "rec-b".into(),
                release_track_id: "rel-trk-b".into(),
                artist: None,
                artist_sort: None,
                artist_ids: vec![],
            },
        ],
        ..Default::default()
    };

    let t1 = TrackMetadata::from_album(1, 1, &album);
    assert_eq!(t1.artist_sort, "Star, Guest");
    assert_eq!(t1.artist_ids, vec!["guest-1", "guest-2"]);
    assert_eq!(t1.release_track_id, "rel-trk-a");

    let t2 = TrackMetadata::from_album(2, 1, &album);
    assert_eq!(t2.artist_sort, "Band, The");
    assert_eq!(t2.artist_ids, vec!["aa-1"]);
    assert_eq!(t2.release_track_id, "rel-trk-b");
}
