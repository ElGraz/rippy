#[derive(Clone, Debug)]
pub struct TrackMetadata {
    pub number: u32,
    pub title: String,
    pub artist: String,
    pub artist_sort: String,
    pub album_artist: String,
    pub album_artist_sort: String,
    pub album: String,
    pub album_id: String,
    pub disc_id: String,
    pub barcode: String,
    pub track_id: String,
    pub release_track_id: String,
    pub release_group_id: String,
    pub artist_ids: Vec<String>,
    pub album_artist_ids: Vec<String>,
    pub media_format: String,
    pub packaging: String,
    pub country: String,
    pub genre: Vec<String>,
    pub disc_number: Option<u32>,
    pub disc_subtitle: String,
    pub date: String,
    pub original_date: String,
    pub original_year: String,
    pub release_status: String,
    pub release_types: Vec<String>,
    pub is_compilation: bool,
    pub labels: Vec<String>,
    pub catalog_numbers: Vec<String>,
    pub asin: String,
    pub script: String,
    pub language: String,
}

impl Default for TrackMetadata {
    fn default() -> Self {
        Self {
            number: 0,
            title: String::new(),
            artist: "Unknown Artist".into(),
            artist_sort: String::new(),
            album_artist: String::new(),
            album_artist_sort: String::new(),
            album: "Unknown Album".into(),
            album_id: String::new(),
            disc_id: String::new(),
            barcode: String::new(),
            track_id: String::new(),
            release_track_id: String::new(),
            release_group_id: String::new(),
            artist_ids: Vec::new(),
            album_artist_ids: Vec::new(),
            media_format: String::new(),
            packaging: String::new(),
            country: String::new(),
            genre: Vec::new(),
            disc_number: None,
            disc_subtitle: String::new(),
            date: String::new(),
            original_date: String::new(),
            original_year: String::new(),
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

impl TrackMetadata {
    /// Create a track metadata entry from album info, filling in per-track overrides.
    pub fn from_album(track_idx: u32, first_track: u32, album: &AlbumMetadata) -> Self {
        let mut meta = Self::default();
        meta.number = track_idx;
        meta.title = format!("Track {}", track_idx);

        // Inherit album-level fields
        meta.artist.clone_from(&album.artist);
        meta.artist_sort.clone_from(&album.album_artist_sort);
        meta.album_artist.clone_from(&album.artist);
        meta.album_artist_sort.clone_from(&album.album_artist_sort);
        meta.album.clone_from(&album.title);
        meta.album_id.clone_from(&album.album_id);
        meta.disc_id.clone_from(&album.disc_id);
        meta.barcode.clone_from(&album.barcode);
        meta.release_group_id.clone_from(&album.release_group_id);
        meta.artist_ids.clone_from(&album.album_artist_ids);
        meta.album_artist_ids.clone_from(&album.album_artist_ids);
        meta.media_format.clone_from(&album.media_format);
        meta.packaging.clone_from(&album.packaging);
        meta.country.clone_from(&album.country);
        meta.disc_number = Some(album.disc_number);
        meta.disc_subtitle.clone_from(&album.disc_subtitle);
        meta.date.clone_from(&album.date);
        meta.original_date.clone_from(&album.original_date);
        meta.original_year.clone_from(&album.original_year);
        meta.release_status.clone_from(&album.release_status);
        meta.release_types.clone_from(&album.release_types);
        meta.is_compilation = album.is_compilation;
        meta.labels.clone_from(&album.labels);
        meta.catalog_numbers.clone_from(&album.catalog_numbers);
        meta.asin.clone_from(&album.asin);
        meta.script.clone_from(&album.script);
        meta.language.clone_from(&album.language);

        // Inherit genres from album (used by tags::build_comments).
        meta.genre.extend(album.genre.iter().cloned());

        // Apply per-track overrides if available
        let offset = (track_idx - first_track) as usize;
        if let Some((title, track_id)) = album.tracks.get(offset).cloned() {
            meta.title = title;
            meta.track_id = track_id;
        }
        if let Some(release_track_id) = album.release_track_ids.get(offset)
            && !release_track_id.is_empty()
        {
            meta.release_track_id.clone_from(release_track_id);
        }
        if let Some(Some(track_artist)) = album.track_artists.get(offset)
            && !track_artist.is_empty()
        {
            meta.artist.clone_from(track_artist);
        }
        if let Some(Some(track_artist_sort)) = album.track_artist_sorts.get(offset)
            && !track_artist_sort.is_empty()
        {
            meta.artist_sort.clone_from(track_artist_sort);
        }
        if let Some(track_artist_ids) = album.track_artist_ids.get(offset)
            && !track_artist_ids.is_empty()
        {
            meta.artist_ids.clone_from(track_artist_ids);
        }

        meta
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
    pub original_year: String,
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
            original_year: String::new(),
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
