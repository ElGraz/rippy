use super::*;

fn sample_meta() -> TrackMetadata {
    TrackMetadata {
        number: 1,
        title: "Test Track".into(),
        artist: "Test Artist".into(),
        album_artist: "Album Artist".into(),
        album: "Test Album".into(),
        album_id: "abc123".into(),
        barcode: "012345678905".into(),
        track_id: "track456".into(),
        release_group_id: "rg789".into(),
        media_format: "CD".into(),
        packaging: "Jewel Case".into(),
        country: "US".into(),
        genre: vec!["Rock".to_string()],
        disc_number: Some(1),
        date: "2024-01-01".into(),
        release_status: "official".into(),
    }
}

fn sample_album() -> AlbumMetadata {
    AlbumMetadata {
        title: "Test Album".into(),
        artist: "Test Artist".into(),
        album_id: "abc123".into(),
        barcode: String::new(),
        release_group_id: String::new(),
        media_format: "Audio CD".into(),
        packaging: String::new(),
        country: String::new(),
        genre: vec!["Rock".to_string()], // album has a genre
        disc_number: 1,
        disc_count: 2,
        tracks: vec![],
        track_artists: vec![],
        date: String::new(),
        release_status: String::new(),
    }
}

#[test]
fn comments_includes_required_fields() {
    let comments = build_comments(&sample_album(), &sample_meta(), 10);
    assert_eq!(comments.get("TITLE"), Some("Test Track"));
    assert_eq!(comments.get("ARTIST"), Some("Test Artist"));
    assert_eq!(comments.get("ALBUM"), Some("Test Album"));
    assert_eq!(comments.get("TRACKNUMBER"), Some("1"));
    assert_eq!(comments.get("TRACKTOTAL"), Some("10"));
}

#[test]
fn comments_includes_optional_fields_with_exact_values() {
    let mut meta = sample_meta();
    meta.album_artist = "Various Artists".into();
    let comments = build_comments(&sample_album(), &meta, 10);
    assert_eq!(comments.get("ALBUMARTIST"), Some("Various Artists"));
    assert_eq!(comments.get("DATE"), Some("2024-01-01"));
    assert_eq!(comments.get("RELEASESTATUS"), Some("official"));
    assert_eq!(comments.get("MUSICBRAINZ_ALBUMID"), Some("abc123"));
    assert_eq!(comments.get("BARCODE"), Some("012345678905"));
    assert_eq!(comments.get("MUSICBRAINZ_TRACKID"), Some("track456"));
    assert_eq!(comments.get("MUSICBRAINZ_RELEASEGROUPID"), Some("rg789"));
    assert_eq!(comments.get("MEDIA"), Some("CD"));
    assert_eq!(comments.get("RELEASEPACKAGING"), Some("Jewel Case"));
    assert_eq!(comments.get("RELEASECOUNTRY"), Some("US"));
    assert_eq!(comments.get("DISCNUMBER"), Some("1"));
    assert_eq!(comments.get("TOTALDISCS"), Some("2"));
}

#[test]
fn comments_no_duplicate_genres() {
    // Both album and track have "Rock" — it must appear exactly once, not twice.
    let meta = sample_meta();
    let album = sample_album();
    let comments = build_comments(&album, &meta, 10);

    let genres: Vec<&str> = comments.all("GENRE").collect();
    assert_eq!(genres, vec!["Rock"]);
}

#[test]
fn comments_inserts_multiple_genres_and_skips_empty_entries() {
    let mut meta = sample_meta();
    meta.genre = vec!["Rock".into(), String::new(), "Indie".into(), "Pop".into()];
    let comments = build_comments(&sample_album(), &meta, 10);

    let genres: Vec<&str> = comments.all("GENRE").collect();
    assert_eq!(genres, vec!["Rock", "Indie", "Pop"]);
}

#[test]
fn comments_omits_disc_tags_for_single_disc_albums() {
    let mut album = sample_album();
    album.disc_count = 1;
    album.disc_number = 1;
    let comments = build_comments(&album, &sample_meta(), 10);
    assert!(comments.get("DISCNUMBER").is_none());
    assert!(comments.get("TOTALDISCS").is_none());
}

#[test]
fn comments_skips_empty_fields() {
    let mut meta = sample_meta();
    meta.barcode.clear();
    meta.release_group_id.clear();
    let comments = build_comments(&sample_album(), &meta, 10);
    assert!(comments.get("BARCODE").is_none());
    assert!(comments.get("MUSICBRAINZ_RELEASEGROUPID").is_none());
}

#[test]
fn tracknumber_contains_correct_value() {
    let meta = TrackMetadata {
        number: 7,
        ..Default::default()
    };
    let comments = build_comments(&sample_album(), &meta, 10);
    assert_eq!(comments.get("TRACKNUMBER").unwrap(), "7");
}

#[test]
fn tracktotal_contains_correct_value() {
    let meta = TrackMetadata::default();
    let comments = build_comments(&sample_album(), &meta, 42);
    assert_eq!(comments.get("TRACKTOTAL").unwrap(), "42");
}

#[test]
fn empty_metadata_has_no_optional_fields() {
    let meta = TrackMetadata::default();
    let single_disc_album = AlbumMetadata {
        title: "Test Album".into(),
        artist: "Test Artist".into(),
        album_id: "abc123".into(),
        media_format: "Audio CD".into(),
        disc_number: 1,
        disc_count: 1,
        ..Default::default()
    };
    let comments = build_comments(&single_disc_album, &meta, 1);

    assert!(comments.get("TITLE").is_some());
    assert!(comments.get("ARTIST").is_some());
    assert!(comments.get("ALBUM").is_some());
    assert!(comments.get("TRACKNUMBER").is_some());
    assert!(comments.get("TRACKTOTAL").is_some());

    let optional_keys = [
        "ALBUMARTIST",
        "DATE",
        "RELEASESTATUS",
        "MUSICBRAINZ_ALBUMID",
        "BARCODE",
        "MUSICBRAINZ_TRACKID",
        "MUSICBRAINZ_RELEASEGROUPID",
        "MEDIA",
        "RELEASEPACKAGING",
        "RELEASECOUNTRY",
        "GENRE",
        "DISCNUMBER",
        "TOTALDISCS",
    ];
    for key in optional_keys {
        assert!(
            comments.get(key).is_none(),
            "Optional field {} should not be present for default metadata",
            key
        );
    }
}
