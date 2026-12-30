#[derive(Clone, Debug)]
pub struct TrackMetadata {
    pub number: u32,
    pub title: String,
    pub artist: String,
    pub artist_sort: String,
    pub artist_ids: Vec<String>,
    pub track_id: String,
    pub release_track_id: String,
}

impl Default for TrackMetadata {
    fn default() -> Self {
        Self {
            number: 0,
            title: String::new(),
            artist: UNKNOWN_ARTIST.into(),
            artist_sort: String::new(),
            artist_ids: Vec::new(),
            track_id: String::new(),
            release_track_id: String::new(),
        }
    }
}

impl TrackMetadata {
    /// Create a track metadata entry from album info, filling in per-track overrides.
    pub fn from_album(track_idx: u32, first_track: u32, album: &AlbumMetadata) -> Self {
        let offset = (track_idx - first_track) as usize;
        let audio_num = (offset as u32) + 1;
        let track = album.tracks.get(offset);

        let title = track
            .map(|t| t.title.clone())
            .unwrap_or_else(|| format!("Track {}", audio_num));
        let track_id = track.map(|t| t.recording_id.clone()).unwrap_or_default();
        let release_track_id = track
            .map(|t| t.release_track_id.clone())
            .unwrap_or_default();

        let artist = track
            .and_then(|t| t.artist.as_deref())
            .filter(|s| !s.is_empty())
            .unwrap_or(&album.artist)
            .to_string();

        let artist_sort = track
            .and_then(|t| t.artist_sort.as_deref())
            .filter(|s| !s.is_empty())
            .unwrap_or(&album.album_artist_sort)
            .to_string();

        let artist_ids = track
            .map(|t| &t.artist_ids)
            .filter(|ids| !ids.is_empty())
            .unwrap_or(&album.album_artist_ids)
            .clone();

        Self {
            number: audio_num,
            title,
            artist,
            artist_sort,
            artist_ids,
            track_id,
            release_track_id,
        }
    }
}

/// Per-track metadata parsed from MusicBrainz for a single track on a disc.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AlbumTrack {
    pub title: String,
    pub recording_id: String,
    pub release_track_id: String,
    pub artist: Option<String>,
    pub artist_sort: Option<String>,
    pub artist_ids: Vec<String>,
}

/// Placeholder values used when no MusicBrainz metadata is available.
pub const UNKNOWN_TITLE: &str = "Unknown Album";
pub const UNKNOWN_ARTIST: &str = "Unknown Artist";

#[derive(Clone, Debug)]
pub struct AlbumMetadata {
    pub title: String,
    pub artist: String,
    pub album_artist_sort: String,
    pub album_id: String,
    pub disc_id: String,
    pub barcode: String,
    pub release_group_id: String,
    pub album_artist_ids: Vec<String>,
    pub media_format: String,
    pub packaging: String,
    pub country: String,
    pub genre: Vec<String>,
    pub disc_number: u32,
    pub disc_count: u32,
    pub disc_subtitle: String,
    pub tracks: Vec<AlbumTrack>,
    pub date: String,
    pub original_date: String,
    pub release_status: String,
    pub release_types: Vec<String>,
    pub is_compilation: bool,
    pub labels: Vec<String>,
    pub catalog_numbers: Vec<String>,
    pub asin: String,
    pub script: String,
    pub language: String,
}

impl Default for AlbumMetadata {
    fn default() -> Self {
        Self {
            title: UNKNOWN_TITLE.to_string(),
            artist: UNKNOWN_ARTIST.to_string(),
            album_artist_sort: String::new(),
            album_id: String::new(),
            disc_id: String::new(),
            barcode: String::new(),
            release_group_id: String::new(),
            album_artist_ids: Vec::new(),
            media_format: String::new(),
            packaging: String::new(),
            country: String::new(),
            genre: Vec::new(),
            disc_number: 1,
            disc_count: 1,
            disc_subtitle: String::new(),
            tracks: Vec::new(),
            date: String::new(),
            original_date: String::new(),
            release_status: String::new(),
            release_types: Vec::new(),
            is_compilation: false,
            labels: Vec::new(),
            catalog_numbers: Vec::new(),
            asin: String::new(),
            script: String::new(),
            language: String::new(),
        }
    }
}

#[cfg(test)]
mod tests;
