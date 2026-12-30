use flac_codec::metadata::VorbisComment;

use crate::models::{AlbumMetadata, TrackMetadata};

/// Extracts a 4-digit year prefix from an ISO-like date string (e.g. `"1994-09-20"` -> `"1994"`).
pub(crate) fn year_prefix(date: &str) -> &str {
    let trimmed = date.trim();
    if trimmed.len() >= 4 && trimmed.as_bytes()[..4].iter().all(u8::is_ascii_digit) {
        &trimmed[..4]
    } else {
        ""
    }
}

/// Builds a Vorbis comment block from album and track metadata.
#[must_use]
pub fn build_comments(
    album: &AlbumMetadata,
    meta: &TrackMetadata,
    total_tracks: u32,
) -> VorbisComment {
    let mut comments = VorbisComment::default();

    let track_num = meta.number.to_string();
    let total_tracks = total_tracks.to_string();
    for (k, v) in [
        ("TITLE", meta.title.as_str()),
        ("ARTIST", meta.artist.as_str()),
        ("ALBUM", album.title.as_str()),
        ("TRACKNUMBER", track_num.as_str()),
        ("TRACKTOTAL", total_tracks.as_str()),
        ("TOTALTRACKS", total_tracks.as_str()),
    ] {
        comments.insert(k, v);
    }

    if album.disc_count > 1 {
        let disc_num = album.disc_number.to_string();
        let disc_total = album.disc_count.to_string();
        comments.insert("DISCNUMBER", &disc_num);
        comments.insert("DISCTOTAL", &disc_total);
        comments.insert("TOTALDISCS", &disc_total);
    }

    if album.is_compilation {
        comments.insert("COMPILATION", "1");
    }

    let single_tags = [
        ("ALBUMARTIST", album.artist.as_str()),
        ("ARTISTSORT", meta.artist_sort.as_str()),
        ("ALBUMARTISTSORT", album.album_artist_sort.as_str()),
        ("DISCSUBTITLE", album.disc_subtitle.as_str()),
        ("DATE", album.date.as_str()),
        ("ORIGINALDATE", album.original_date.as_str()),
        ("ORIGINALYEAR", year_prefix(&album.original_date)),
        ("RELEASESTATUS", album.release_status.as_str()),
        ("MEDIA", album.media_format.as_str()),
        ("RELEASEPACKAGING", album.packaging.as_str()),
        ("RELEASECOUNTRY", album.country.as_str()),
        ("BARCODE", album.barcode.as_str()),
        ("ASIN", album.asin.as_str()),
        ("SCRIPT", album.script.as_str()),
        ("LANGUAGE", album.language.as_str()),
        ("MUSICBRAINZ_ALBUMID", album.album_id.as_str()),
        ("MUSICBRAINZ_DISCID", album.disc_id.as_str()),
        ("MUSICBRAINZ_TRACKID", meta.track_id.as_str()),
        ("MUSICBRAINZ_RELEASETRACKID", meta.release_track_id.as_str()),
        ("MUSICBRAINZ_RELEASEGROUPID", album.release_group_id.as_str()),
    ];
    for (k, v) in single_tags {
        if !v.is_empty() {
            comments.insert(k, v);
        }
    }

    let multi_tags: [(&str, &[String]); 6] = [
        ("GENRE", &album.genre),
        ("RELEASETYPE", &album.release_types),
        ("LABEL", &album.labels),
        ("CATALOGNUMBER", &album.catalog_numbers),
        ("MUSICBRAINZ_ARTISTID", &meta.artist_ids),
        ("MUSICBRAINZ_ALBUMARTISTID", &album.album_artist_ids),
    ];
    for (k, values) in multi_tags {
        for v in values.iter().filter(|v| !v.is_empty()) {
            comments.insert(k, v);
        }
    }

    comments
}

#[cfg(test)]
mod tests;
