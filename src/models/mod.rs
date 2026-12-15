#[derive(Clone, Debug)]
pub struct TrackMetadata {
    pub number: u32,
    pub title: String,
    pub artist: String,
    pub artist_sort: String,
    pub album_artist: String,
    pub album: String,
    pub album_id: String,
    pub barcode: String,
    pub track_id: String,
    pub release_track_id: String,
    pub release_group_id: String,
    pub artist_ids: Vec<String>,
    pub media_format: String,
    pub packaging: String,
    pub country: String,
    pub genre: Vec<String>,
    pub date: String,
    pub release_status: String,
}

impl Default for TrackMetadata {
    fn default() -> Self {
        Self {
            number: 0,
            title: String::new(),
            artist: UNKNOWN_ARTIST.into(),
            artist_sort: String::new(),
            album_artist: String::new(),
            album: UNKNOWN_TITLE.into(),
            album_id: String::new(),
            barcode: String::new(),
            track_id: String::new(),
            release_track_id: String::new(),
            release_group_id: String::new(),
            artist_ids: Vec::new(),
            media_format: String::new(),
            packaging: String::new(),
            country: String::new(),
            genre: Vec::new(),
            date: String::new(),
            release_status: String::new(),
        }
    }
}

impl TrackMetadata {
    /// Create a track metadata entry from album info, filling in per-track overrides.
    pub fn from_album(track_idx: u32, first_track: u32, album: &AlbumMetadata) -> Self {
        let offset = (track_idx - first_track) as usize;
        let audio_num = (offset as u32) + 1;
        let (title, track_id) = album
            .tracks
            .get(offset)
            .cloned()
            .unwrap_or_else(|| (format!("Track {}", audio_num), String::new()));

        let artist = album
            .track_artists
            .get(offset)
            .and_then(Option::as_deref)
            .filter(|s| !s.is_empty())
            .unwrap_or(&album.artist)
            .to_string();

        let artist_sort = album
            .track_artist_sorts
            .get(offset)
            .and_then(Option::as_deref)
            .filter(|s| !s.is_empty())
            .unwrap_or(&album.album_artist_sort)
            .to_string();

        let artist_ids = album
            .track_artist_ids
            .get(offset)
            .filter(|ids| !ids.is_empty())
            .unwrap_or(&album.album_artist_ids)
            .clone();

        let release_track_id = album
            .release_track_ids
            .get(offset)
            .cloned()
            .unwrap_or_default();

        Self {
            number: audio_num,
            title,
            artist,
            artist_sort,
            album_artist: album.artist.clone(),
            album: album.title.clone(),
            album_id: album.album_id.clone(),
            barcode: album.barcode.clone(),
            track_id,
            release_track_id,
            release_group_id: album.release_group_id.clone(),
            artist_ids,
            media_format: album.media_format.clone(),
            packaging: album.packaging.clone(),
            country: album.country.clone(),
            genre: album.genre.clone(),
            date: album.date.clone(),
            release_status: album.release_status.clone(),
        }
    }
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
    pub tracks: Vec<(String, String)>, // (Track Title, Recording MBID)
    pub release_track_ids: Vec<String>,
    pub track_artists: Vec<Option<String>>,
    pub track_artist_sorts: Vec<Option<String>>,
    pub track_artist_ids: Vec<Vec<String>>,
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
            release_track_ids: Vec::new(),
            track_artists: Vec::new(),
            track_artist_sorts: Vec::new(),
            track_artist_ids: Vec::new(),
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
