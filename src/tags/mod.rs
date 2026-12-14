use flac_codec::metadata::VorbisComment;

use crate::models::{AlbumMetadata, TrackMetadata};

/// Builds a Vorbis comment block from track metadata.
#[must_use]
pub fn build_comments(
    album: &AlbumMetadata,
    meta: &TrackMetadata,
    total_tracks: u32,
) -> VorbisComment {
    let mut comments = VorbisComment::default();

    // Required fields
    let total_tracks_str = total_tracks.to_string();
    comments.insert("TITLE", &meta.title);
    comments.insert("ARTIST", &meta.artist);
    comments.insert("ALBUM", &meta.album);
    comments.insert("TRACKNUMBER", &meta.number.to_string());
    comments.insert("TRACKTOTAL", &total_tracks_str);
    comments.insert("TOTALTRACKS", &total_tracks_str);

    macro_rules! try_insert {
        ($key:expr, $value:expr) => {
            if !$value.is_empty() {
                comments.insert($key, &$value);
            }
        };
    }

    macro_rules! try_insert_many {
        ($key:expr, $values:expr) => {
            for value in $values {
                try_insert!($key, value);
            }
        };
    }

    // Genre: insert only from track metadata (which already includes album genres).
    // Avoid inserting twice by using try_insert_many on meta.genre.
    try_insert_many!("GENRE", &meta.genre);

    if album.disc_count > 1 {
        let disc_count_str = album.disc_count.to_string();
        comments.insert("DISCNUMBER", &album.disc_number.to_string());
        comments.insert("DISCTOTAL", &disc_count_str);
        comments.insert("TOTALDISCS", &disc_count_str);
    }

    try_insert!("ALBUMARTIST", &meta.album_artist);
    try_insert!("ARTISTSORT", &meta.artist_sort);
    try_insert!("ALBUMARTISTSORT", &meta.album_artist_sort);
    try_insert!("DISCSUBTITLE", &meta.disc_subtitle);
    try_insert!("DATE", &meta.date);
    try_insert!("ORIGINALDATE", &meta.original_date);
    try_insert!("ORIGINALYEAR", &meta.original_year);
    try_insert!("RELEASESTATUS", &meta.release_status);
    try_insert_many!("RELEASETYPE", &meta.release_types);
    if meta.is_compilation {
        comments.insert("COMPILATION", "1");
    }
    try_insert!("MEDIA", &meta.media_format);
    try_insert!("RELEASEPACKAGING", &meta.packaging);
    try_insert!("RELEASECOUNTRY", &meta.country);
    try_insert_many!("LABEL", &meta.labels);
    try_insert_many!("CATALOGNUMBER", &meta.catalog_numbers);
    try_insert!("BARCODE", &meta.barcode);
    try_insert!("ASIN", &meta.asin);
    try_insert!("SCRIPT", &meta.script);
    try_insert!("LANGUAGE", &meta.language);

    // MusicBrainz identifiers
    try_insert!("MUSICBRAINZ_ALBUMID", &meta.album_id);
    try_insert!("MUSICBRAINZ_DISCID", &meta.disc_id);
    try_insert!("MUSICBRAINZ_TRACKID", &meta.track_id);
    try_insert!("MUSICBRAINZ_RELEASETRACKID", &meta.release_track_id);
    try_insert!("MUSICBRAINZ_RELEASEGROUPID", &meta.release_group_id);
    try_insert_many!("MUSICBRAINZ_ARTISTID", &meta.artist_ids);
    try_insert_many!("MUSICBRAINZ_ALBUMARTISTID", &meta.album_artist_ids);

    comments
}

#[cfg(test)]
mod tests;
