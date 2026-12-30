use anyhow::{Result, anyhow};
use std::path::{Path, PathBuf};

use crate::models::{AlbumMetadata, TrackMetadata};
use crate::tags::year_prefix;
use crate::utils::path;

/// Default directory layout relative to `base_path`.
/// Matches the original `<Album Artist>/<Album>[/Disc_<N>]` scheme.
pub const DEFAULT_DISC_PATH_PATTERN: &str = "{album_artist}/{album}/{disc_dir}";

/// Default song filename stem (without `.flac`).
/// Matches the original `<NN> - <Title>.flac` scheme.
pub const DEFAULT_TRACK_FILENAME_PATTERN: &str = "{number:02} - {title}";

/// Maximum allowed zero-padding width in format specifiers (e.g. `{number:02}`).
const MAX_PAD_WIDTH: usize = 16;

/// Effective naming patterns used to build output paths for ripped tracks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamingPatterns {
    pub disc_path: String,
    pub track_filename: String,
}

impl Default for NamingPatterns {
    fn default() -> Self {
        Self {
            disc_path: DEFAULT_DISC_PATH_PATTERN.to_string(),
            track_filename: DEFAULT_TRACK_FILENAME_PATTERN.to_string(),
        }
    }
}

impl NamingPatterns {
    /// Validate both the disc directory pattern and track filename pattern.
    pub fn validate(&self) -> Result<()> {
        validate_disc_path_pattern(&self.disc_path)?;
        validate_track_filename_pattern(&self.track_filename)?;
        Ok(())
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Token<'a> {
    Literal(&'a str),
    Brace(char),
    Placeholder { name: &'a str, pad_width: Option<usize> },
}

fn is_numeric_placeholder(name: &str) -> bool {
    matches!(name, "number" | "disc_number" | "disc_count")
}

fn is_known_placeholder(name: &str) -> bool {
    matches!(
        name,
        // TrackMetadata fields
        "number"
            | "title"
            | "artist"
            | "artist_sort"
            | "track_id"
            | "release_track_id"
            // AlbumMetadata fields & derived helpers
            | "album"
            | "album_title"
            | "album_artist"
            | "album_artist_sort"
            | "album_id"
            | "disc_id"
            | "barcode"
            | "release_group_id"
            | "media_format"
            | "packaging"
            | "country"
            | "genre"
            | "disc_number"
            | "disc_count"
            | "disc_subtitle"
            | "disc_dir"
            | "date"
            | "year"
            | "original_date"
            | "original_year"
            | "release_status"
            | "release_type"
            | "label"
            | "catalog_number"
            | "asin"
            | "script"
            | "language"
    )
}

fn parse_placeholder(inner: &str) -> Result<Token<'_>> {
    if inner.is_empty() {
        return Err(anyhow!("Empty placeholder '{{}}' in naming pattern."));
    }

    let (name, pad_width) = match inner.split_once(':') {
        Some((name, spec)) => {
            if !is_known_placeholder(name) {
                return Err(anyhow!("Unknown placeholder '{{{name}}}' in naming pattern."));
            }
            if !is_numeric_placeholder(name) {
                return Err(anyhow!(
                    "Format specifier ':{spec}' is only supported for numeric placeholders (number, disc_number, disc_count), not '{{{name}}}'."
                ));
            }
            let width_str = spec.strip_prefix('0').unwrap_or(spec);
            let width: usize = width_str.parse().ok().filter(|&w| (1..=MAX_PAD_WIDTH).contains(&w)).ok_or_else(|| {
                anyhow!(
                    "Invalid format specifier ':{spec}' for '{{{name}}}' (expected e.g. ':02')."
                )
            })?;
            (name, Some(width))
        }
        None => {
            if !is_known_placeholder(inner) {
                return Err(anyhow!(
                    "Unknown placeholder '{{{inner}}}' in naming pattern."
                ));
            }
            (inner, None)
        }
    };

    Ok(Token::Placeholder { name, pad_width })
}

fn tokenize(template: &str) -> Result<Vec<Token<'_>>> {
    let mut tokens = Vec::new();
    let bytes = template.as_bytes();
    let mut i = 0;
    let mut lit_start = 0;

    while i < bytes.len() {
        match bytes[i] {
            b'{' => {
                if lit_start < i {
                    tokens.push(Token::Literal(&template[lit_start..i]));
                }
                if i + 1 < bytes.len() && bytes[i + 1] == b'{' {
                    tokens.push(Token::Brace('{'));
                    i += 2;
                    lit_start = i;
                } else {
                    let close = template[i + 1..].find('}').ok_or_else(|| {
                        anyhow!("Unclosed '{{' in naming pattern '{template}'.")
                    })?;
                    let inner = &template[i + 1..i + 1 + close];
                    if inner.contains('{') {
                        return Err(anyhow!(
                            "Unexpected nested '{{' in naming pattern '{template}'."
                        ));
                    }
                    tokens.push(parse_placeholder(inner)?);
                    i = i + 1 + close + 1;
                    lit_start = i;
                }
            }
            b'}' => {
                if lit_start < i {
                    tokens.push(Token::Literal(&template[lit_start..i]));
                }
                if i + 1 < bytes.len() && bytes[i + 1] == b'}' {
                    tokens.push(Token::Brace('}'));
                    i += 2;
                    lit_start = i;
                } else {
                    return Err(anyhow!("Unmatched '}}' in naming pattern '{template}'."));
                }
            }
            _ => {
                i += 1;
            }
        }
    }

    if lit_start < template.len() {
        tokens.push(Token::Literal(&template[lit_start..]));
    }

    Ok(tokens)
}

/// Validates a `disc_path_pattern` string.
pub fn validate_disc_path_pattern(pattern: &str) -> Result<()> {
    let trimmed = pattern.trim();
    if trimmed.is_empty() {
        return Err(anyhow!("disc_path_pattern must not be empty."));
    }
    if trimmed.starts_with('/') || trimmed.starts_with('\\') {
        return Err(anyhow!(
            "disc_path_pattern must be relative to base_path (cannot start with '/' or '\\')."
        ));
    }
    if trimmed.contains('\\') {
        return Err(anyhow!(
            "disc_path_pattern must use '/' as the directory separator, not '\\'."
        ));
    }

    let mut has_segment = false;
    for segment in trimmed.split('/') {
        if segment.is_empty() {
            continue;
        }
        if segment == "." || segment == ".." {
            return Err(anyhow!(
                "disc_path_pattern must not contain relative path segment '{segment}'."
            ));
        }
        tokenize(segment)?;
        has_segment = true;
    }

    if !has_segment {
        return Err(anyhow!("disc_path_pattern must contain at least one path segment."));
    }
    Ok(())
}

/// Validates a `track_filename_pattern` string.
pub fn validate_track_filename_pattern(pattern: &str) -> Result<()> {
    let trimmed = pattern.trim();
    if trimmed.is_empty() {
        return Err(anyhow!("track_filename_pattern must not be empty."));
    }
    if trimmed.contains('/') || trimmed.contains('\\') {
        return Err(anyhow!(
            "track_filename_pattern must not contain path separators ('/' or '\\'); use disc_path_pattern for directories."
        ));
    }
    tokenize(trimmed)?;
    Ok(())
}

fn format_number(value: u32, pad_width: Option<usize>) -> String {
    match pad_width {
        Some(w) => format!("{value:0w$}"),
        None => value.to_string(),
    }
}

fn resolve_placeholder(
    name: &str,
    pad_width: Option<usize>,
    meta: &TrackMetadata,
    album: &AlbumMetadata,
) -> String {
    match name {
        // TrackMetadata fields
        "number" => format_number(meta.number, pad_width),
        "title" => meta.title.clone(),
        "artist" => meta.artist.clone(),
        "artist_sort" => meta.artist_sort.clone(),
        "track_id" => meta.track_id.clone(),
        "release_track_id" => meta.release_track_id.clone(),

        // AlbumMetadata fields & derived helpers
        "album" | "album_title" => album.title.clone(),
        "album_artist" => album.artist.clone(),
        "album_artist_sort" => album.album_artist_sort.clone(),
        "album_id" => album.album_id.clone(),
        "disc_id" => album.disc_id.clone(),
        "barcode" => album.barcode.clone(),
        "release_group_id" => album.release_group_id.clone(),
        "media_format" => album.media_format.clone(),
        "packaging" => album.packaging.clone(),
        "country" => album.country.clone(),
        "genre" => album.genre.first().cloned().unwrap_or_default(),
        "disc_number" => format_number(album.disc_number, pad_width),
        "disc_count" => format_number(album.disc_count, pad_width),
        "disc_subtitle" => album.disc_subtitle.clone(),
        "disc_dir" => {
            if album.disc_count > 1 {
                format!("Disc_{}", album.disc_number)
            } else {
                String::new()
            }
        }
        "date" => album.date.clone(),
        "year" => year_prefix(&album.date).to_string(),
        "original_date" => album.original_date.clone(),
        "original_year" => year_prefix(&album.original_date).to_string(),
        "release_status" => album.release_status.clone(),
        "release_type" => album.release_types.first().cloned().unwrap_or_default(),
        "label" => album.labels.first().cloned().unwrap_or_default(),
        "catalog_number" => album.catalog_numbers.first().cloned().unwrap_or_default(),
        "asin" => album.asin.clone(),
        "script" => album.script.clone(),
        "language" => album.language.clone(),
        _ => String::new(),
    }
}

fn render_template(template: &str, meta: &TrackMetadata, album: &AlbumMetadata) -> String {
    let Ok(tokens) = tokenize(template) else {
        return template.to_string();
    };
    let mut out = String::with_capacity(template.len());
    for token in tokens {
        match token {
            Token::Literal(s) => out.push_str(s),
            Token::Brace(c) => out.push(c),
            Token::Placeholder { name, pad_width } => {
                out.push_str(&resolve_placeholder(name, pad_width, meta, album));
            }
        }
    }
    out
}

/// Strips a trailing `.flac` extension (case-insensitive) if the user included one.
fn strip_flac_extension(s: &str) -> &str {
    if s.len() >= 5 && s[s.len() - 5..].eq_ignore_ascii_case(".flac") {
        &s[..s.len() - 5]
    } else {
        s
    }
}

/// Builds the full `.flac` save path from `base_path`, metadata, and naming patterns.
///
/// Splits `patterns.disc_path` on `/` *before* substitution so slashes inside metadata
/// values (e.g. `"AC/DC"`) are sanitized into `_` rather than creating extra subdirectories.
/// Empty rendered directory segments (such as `{disc_dir}` on single-disc albums) are omitted.
#[must_use]
pub fn render_save_path(
    base_path: &Path,
    meta: &TrackMetadata,
    album: &AlbumMetadata,
    patterns: &NamingPatterns,
) -> PathBuf {
    let mut dir = base_path.to_path_buf();

    for segment_tpl in patterns.disc_path.trim().split('/') {
        if segment_tpl.is_empty() {
            continue;
        }
        let rendered = render_template(segment_tpl, meta, album);
        if rendered.is_empty() {
            continue;
        }
        dir.push(path::sanitize(&rendered));
    }

    let rendered_name = render_template(patterns.track_filename.trim(), meta, album);
    let stem = path::sanitize(strip_flac_extension(&rendered_name));
    dir.join(format!("{stem}.flac"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::AlbumTrack;

    fn sample_album() -> AlbumMetadata {
        AlbumMetadata {
            title: "Kind of Blue".into(),
            artist: "Miles Davis".into(),
            album_artist_sort: "Davis, Miles".into(),
            album_id: "alb-123".into(),
            disc_id: "disc-456".into(),
            barcode: "074646493526".into(),
            release_group_id: "rg-789".into(),
            media_format: "CD".into(),
            packaging: "Jewel Case".into(),
            country: "US".into(),
            genre: vec!["Jazz".into(), "Modal Jazz".into()],
            disc_number: 1,
            disc_count: 1,
            disc_subtitle: "Studio Session".into(),
            tracks: vec![AlbumTrack {
                title: "So What".into(),
                recording_id: "rec-1".into(),
                release_track_id: "rel-trk-1".into(),
                artist: Some("Miles Davis Sextet".into()),
                artist_sort: Some("Davis, Miles Sextet".into()),
                artist_ids: vec![],
            }],
            date: "1997-03-04".into(),
            original_date: "1959-08-17".into(),
            release_status: "official".into(),
            release_types: vec!["album".into()],
            labels: vec!["Columbia".into()],
            catalog_numbers: vec!["CK 64935".into()],
            asin: "B000002ADT".into(),
            script: "Latn".into(),
            language: "eng".into(),
            ..Default::default()
        }
    }

    #[test]
    fn default_patterns_match_original_single_and_multi_disc_layout() {
        let mut album = sample_album();
        let track = TrackMetadata::from_album(1, 1, &album);
        let base = Path::new("/music");
        let defaults = NamingPatterns::default();

        assert_eq!(
            render_save_path(base, &track, &album, &defaults),
            PathBuf::from("/music/Miles Davis/Kind of Blue/01 - So What.flac")
        );

        album.disc_count = 2;
        album.disc_number = 2;
        assert_eq!(
            render_save_path(base, &track, &album, &defaults),
            PathBuf::from("/music/Miles Davis/Kind of Blue/Disc_2/01 - So What.flac")
        );
    }

    #[test]
    fn custom_patterns_substitute_album_and_track_metadata_fields() {
        let album = sample_album();
        let track = TrackMetadata::from_album(1, 1, &album);
        let patterns = NamingPatterns {
            disc_path: "{genre}/{album_artist_sort}/{original_year} - {album} [{catalog_number}]"
                .into(),
            track_filename: "{disc_number}-{number:03} {artist} - {title}".into(),
        };
        patterns.validate().unwrap();

        assert_eq!(
            render_save_path(Path::new("/music"), &track, &album, &patterns),
            PathBuf::from(
                "/music/Jazz/Davis, Miles/1959 - Kind of Blue [CK 64935]/1-001 Miles Davis Sextet - So What.flac"
            )
        );
    }

    #[test]
    fn slashes_inside_metadata_values_do_not_create_extra_directories() {
        let album = AlbumMetadata {
            artist: "AC/DC".into(),
            title: "Vol. 1: Live/Unplugged".into(),
            tracks: vec![AlbumTrack {
                title: "Back: In Black?".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let track = TrackMetadata::from_album(1, 1, &album);

        assert_eq!(
            render_save_path(Path::new("/music"), &track, &album, &NamingPatterns::default()),
            PathBuf::from("/music/AC_DC/Vol. 1_ Live_Unplugged/01 - Back_ In Black_.flac")
        );
    }

    #[test]
    fn empty_rendered_directory_segments_are_omitted() {
        let album = AlbumMetadata {
            artist: "Artist".into(),
            title: "Album".into(),
            date: String::new(),
            tracks: vec![AlbumTrack {
                title: "Song".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        let track = TrackMetadata::from_album(1, 1, &album);
        let patterns = NamingPatterns {
            disc_path: "{album_artist}/{year}/{album}".into(),
            track_filename: "{number:02} - {title}".into(),
        };

        assert_eq!(
            render_save_path(Path::new("/music"), &track, &album, &patterns),
            PathBuf::from("/music/Artist/Album/01 - Song.flac")
        );
    }

    #[test]
    fn trailing_flac_in_filename_pattern_is_not_duplicated() {
        let album = sample_album();
        let track = TrackMetadata::from_album(1, 1, &album);
        let patterns = NamingPatterns {
            disc_path: "{album_artist}/{album}".into(),
            track_filename: "{number:02} - {title}.FLAC".into(),
        };
        patterns.validate().unwrap();

        assert_eq!(
            render_save_path(Path::new("/music"), &track, &album, &patterns),
            PathBuf::from("/music/Miles Davis/Kind of Blue/01 - So What.flac")
        );
    }

    #[test]
    fn escaped_braces_render_literally() {
        let album = sample_album();
        let track = TrackMetadata::from_album(1, 1, &album);
        let patterns = NamingPatterns {
            disc_path: "{{{year}}} {album}".into(),
            track_filename: "{number:02} - {title}".into(),
        };
        patterns.validate().unwrap();

        assert_eq!(
            render_save_path(Path::new("/music"), &track, &album, &patterns),
            PathBuf::from("/music/{1997} Kind of Blue/01 - So What.flac")
        );
    }

    #[test]
    fn validation_rejects_unknown_placeholders_bad_braces_and_unsafe_paths() {
        // Unknown placeholder
        assert!(validate_disc_path_pattern("{album_artst}/{album}").is_err());
        assert!(validate_track_filename_pattern("{number:02} - {song_name}").is_err());

        // Malformed braces / format specs
        assert!(validate_disc_path_pattern("{album").is_err());
        assert!(validate_disc_path_pattern("album}").is_err());
        assert!(validate_disc_path_pattern("{}").is_err());
        assert!(validate_track_filename_pattern("{title:02}").is_err());
        assert!(validate_track_filename_pattern("{number:abc}").is_err());
        assert!(validate_track_filename_pattern("{number:00}").is_err());

        // Unsafe / invalid paths
        assert!(validate_disc_path_pattern("").is_err());
        assert!(validate_disc_path_pattern("/abs/path").is_err());
        assert!(validate_disc_path_pattern("../escape/{album}").is_err());
        assert!(validate_disc_path_pattern("{album_artist}\\{album}").is_err());
        assert!(validate_track_filename_pattern("{album}/{title}").is_err());
        assert!(validate_track_filename_pattern("").is_err());
    }
}
