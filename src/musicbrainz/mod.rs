use std::collections::HashSet;
use std::thread;
use std::time::Duration;

use anyhow::Result;
use musicbrainz_rs::MusicBrainzParser;
use musicbrainz_rs::api_bindium::{ApiRequest, HTTPVerb};
use musicbrainz_rs::client::MusicBrainzClient;
use musicbrainz_rs::entity::artist_credit::ArtistCredit;
use musicbrainz_rs::entity::discid::Discid;
use musicbrainz_rs::entity::genre::Genre;
use musicbrainz_rs::entity::label::LabelInfo;
use musicbrainz_rs::entity::release::{Release, ReleasePackaging, ReleaseStatus};
use musicbrainz_rs::entity::release_group::{
    ReleaseGroup, ReleaseGroupPrimaryType, ReleaseGroupSecondaryType,
};
use musicbrainz_rs::entity::tag::Tag;
use serde::Deserialize;

use crate::models::{AlbumMetadata, UNKNOWN_ARTIST, UNKNOWN_TITLE};

const MAX_RETRIES: usize = 3;
const RETRY_BASE_DELAY: Duration = Duration::from_millis(500);
const USER_AGENT: &str = concat!(
    env!("CARGO_PKG_NAME"),
    "/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/ElGraz/rippy)"
);

/// Result of looking up a Disc ID on MusicBrainz.
#[derive(Debug, Clone)]
pub enum LookupResult {
    /// One or more matching full MusicBrainz releases.
    Releases(Vec<AlbumMetadata>),
    /// No full release matched, but a MusicBrainz CDStub was returned.
    CdStub(Box<AlbumMetadata>),
    /// Neither a release nor a CDStub was found for this Disc ID.
    NotFound,
}

#[derive(Debug, Deserialize)]
pub(crate) struct CdStubTrack {
    pub title: String,
    #[serde(default)]
    pub artist: Option<String>,
}

/// MusicBrainz `/ws/2/discid/<id>` returns this shape when only a CDStub exists.
#[derive(Debug, Deserialize)]
pub(crate) struct CdStubResponse {
    pub title: String,
    pub artist: String,
    #[serde(default)]
    pub barcode: Option<String>,
    #[serde(default)]
    pub tracks: Vec<CdStubTrack>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub(crate) enum DiscidLookupResponse {
    Discid(Discid),
    CdStub(CdStubResponse),
}

fn join_artist_credits(
    credits: Option<&[ArtistCredit]>,
    pick: impl Fn(&ArtistCredit) -> &str,
) -> Option<String> {
    let mut out = String::new();
    for credit in credits? {
        out.push_str(pick(credit));
        if let Some(join) = &credit.joinphrase {
            out.push_str(join);
        }
    }
    let trimmed = out.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

/// Formats a list of MusicBrainz `ArtistCredit` entries using their `joinphrase` values.
#[must_use]
pub(crate) fn format_artist_credits(credits: Option<&[ArtistCredit]>) -> Option<String> {
    join_artist_credits(credits, |c| &c.name)
}

/// Formats `ArtistCredit` entries using each artist's `sort_name` (falling back to credit name).
#[must_use]
pub(crate) fn format_artist_sort_names(credits: Option<&[ArtistCredit]>) -> Option<String> {
    join_artist_credits(credits, |c| {
        if c.artist.sort_name.trim().is_empty() {
            &c.name
        } else {
            &c.artist.sort_name
        }
    })
}

/// Extracts unique, non-empty MusicBrainz artist MBIDs from an `ArtistCredit` slice in order.
#[must_use]
pub(crate) fn extract_artist_ids(credits: Option<&[ArtistCredit]>) -> Vec<String> {
    let mut seen = HashSet::new();
    credits
        .into_iter()
        .flatten()
        .map(|c| c.artist.id.trim())
        .filter(|id| !id.is_empty() && seen.insert(*id))
        .map(str::to_string)
        .collect()
}

/// Extracts standard lowercase Picard `RELEASETYPE` values (primary + secondary) from a `ReleaseGroup`.
#[must_use]
pub(crate) fn extract_release_types(release_group: Option<&ReleaseGroup>) -> Vec<String> {
    let Some(rg) = release_group else {
        return Vec::new();
    };
    let primary = rg.primary_type.as_ref().and_then(|p| match p {
        ReleaseGroupPrimaryType::Album => Some("album"),
        ReleaseGroupPrimaryType::Single => Some("single"),
        ReleaseGroupPrimaryType::Ep => Some("ep"),
        ReleaseGroupPrimaryType::Broadcast => Some("broadcast"),
        ReleaseGroupPrimaryType::Other => Some("other"),
        _ => None,
    });
    let secondaries = rg.secondary_types.iter().filter_map(|s| match s {
        ReleaseGroupSecondaryType::AudioDrama => Some("audio drama"),
        ReleaseGroupSecondaryType::Audiobook => Some("audiobook"),
        ReleaseGroupSecondaryType::Compilation => Some("compilation"),
        ReleaseGroupSecondaryType::DjMix => Some("dj-mix"),
        ReleaseGroupSecondaryType::Demo => Some("demo"),
        ReleaseGroupSecondaryType::Interview => Some("interview"),
        ReleaseGroupSecondaryType::Live => Some("live"),
        ReleaseGroupSecondaryType::MixtapeStreet => Some("mixtape/street"),
        ReleaseGroupSecondaryType::Remix => Some("remix"),
        ReleaseGroupSecondaryType::Soundtrack => Some("soundtrack"),
        ReleaseGroupSecondaryType::Spokenword => Some("spokenword"),
        _ => None,
    });

    let mut seen = HashSet::new();
    primary
        .into_iter()
        .chain(secondaries)
        .filter(|t| seen.insert(*t))
        .map(str::to_string)
        .collect()
}

fn push_unique(out: &mut Vec<String>, seen: &mut HashSet<String>, raw: Option<&str>) {
    if let Some(val) = raw.map(str::trim).filter(|v| !v.is_empty())
        && seen.insert(val.to_lowercase())
    {
        out.push(val.to_string());
    }
}

/// Extracts unique, non-empty label names and catalog numbers from `release.label_info`.
#[must_use]
pub(crate) fn extract_labels_and_catalogs(
    label_info: Option<&[LabelInfo]>,
) -> (Vec<String>, Vec<String>) {
    let (mut labels, mut catalogs) = (Vec::new(), Vec::new());
    let (mut seen_l, mut seen_c) = (HashSet::new(), HashSet::new());
    for entry in label_info.into_iter().flatten() {
        push_unique(&mut labels, &mut seen_l, entry.label.as_ref().map(|l| l.name.as_str()));
        push_unique(&mut catalogs, &mut seen_c, entry.catalog_number.as_deref());
    }
    (labels, catalogs)
}

/// Converts a `ReleasePackaging` enum variant into its MusicBrainz display string.
#[must_use]
pub(crate) fn format_packaging(packaging: &ReleasePackaging) -> Option<&'static str> {
    match packaging {
        ReleasePackaging::Book => Some("Book"),
        ReleasePackaging::Box => Some("Box"),
        ReleasePackaging::CardboardPaperSleeve => Some("Cardboard/Paper Sleeve"),
        ReleasePackaging::CassetteCase => Some("Cassette Case"),
        ReleasePackaging::Digibook => Some("Digibook"),
        ReleasePackaging::Digipak => Some("Digipak"),
        ReleasePackaging::DiscboxSlider => Some("Discbox Slider"),
        ReleasePackaging::Fatbox => Some("Fatbox"),
        ReleasePackaging::GatefoldCover => Some("Gatefold Cover"),
        ReleasePackaging::JewelCase => Some("Jewel Case"),
        ReleasePackaging::KeepCase => Some("Keep Case"),
        ReleasePackaging::PlasticSleeve => Some("Plastic Sleeve"),
        ReleasePackaging::Slidepack => Some("Slidepack"),
        ReleasePackaging::SlimJewelCase => Some("Slim Jewel Case"),
        ReleasePackaging::SnapCase => Some("Snap Case"),
        ReleasePackaging::Snappack => Some("SnapPack"),
        ReleasePackaging::SuperJewelBox => Some("Super Jewel Box"),
        ReleasePackaging::Other => Some("Other"),
        ReleasePackaging::None | ReleasePackaging::UnrecognizedReleasePackaging => None,
        _ => None,
    }
}

/// Converts a `ReleaseStatus` enum variant into its standard lowercase Vorbis/Picard value.
#[must_use]
pub(crate) fn format_release_status(status: &ReleaseStatus) -> Option<&'static str> {
    match status {
        ReleaseStatus::Official => Some("official"),
        ReleaseStatus::Promotion => Some("promotion"),
        ReleaseStatus::Bootleg => Some("bootleg"),
        ReleaseStatus::PseudoRelease => Some("pseudo-release"),
        ReleaseStatus::UnrecognizedReleaseStatus => None,
        _ => None,
    }
}

fn push_genres_and_tags(
    weighted: &mut Vec<(String, u32)>,
    genres: Option<&[Genre]>,
    tags: Option<&[Tag]>,
) {
    if let Some(genres) = genres {
        weighted.extend(genres.iter().filter_map(|g| {
            let name = g.name.trim();
            let count = g.count.unwrap_or(100);
            (!name.is_empty() && count > 0).then(|| (name.to_string(), count))
        }));
    }
    if let Some(tags) = tags {
        weighted.extend(tags.iter().filter_map(|t| {
            let name = t.name.trim();
            if name.is_empty() {
                return None;
            }
            let count = t.count.unwrap_or(1);
            u32::try_from(count)
                .ok()
                .filter(|&c| c > 0)
                .map(|c| (name.to_string(), c))
        }));
    }
}

/// Extracts up to the top 3 genres/tags from a ReleaseGroup and/or Release, sorted by popularity.
#[must_use]
pub fn extract_top_genres(
    release_group: Option<&ReleaseGroup>,
    release_genres: Option<&[Genre]>,
    release_tags: Option<&[Tag]>,
) -> Vec<String> {
    let mut weighted: Vec<(String, u32)> = Vec::new();
    if let Some(rg) = release_group {
        push_genres_and_tags(&mut weighted, rg.genres.as_deref(), rg.tags.as_deref());
    }
    push_genres_and_tags(&mut weighted, release_genres, release_tags);

    weighted.sort_by_key(|a| std::cmp::Reverse(a.1));

    let mut seen = HashSet::new();
    weighted
        .into_iter()
        .map(|(name, _)| name)
        .filter(|name| seen.insert(name.to_lowercase()))
        .take(3)
        .collect()
}

fn retry_delay(retry_index: usize) -> Duration {
    RETRY_BASE_DELAY * (1u32 << retry_index)
}

fn is_retryable_status(status: u16) -> bool {
    status == 429 || (500..=599).contains(&status)
}

fn is_retryable_musicbrainz_error_msg(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    lower.contains("rate limit")
        || lower.contains("too many requests")
        || lower.contains("temporarily unavailable")
        || lower.contains("service unavailable")
}

fn is_retryable_parse_error(status: u16, err: &musicbrainz_rs::ParsingError) -> bool {
    if is_retryable_status(status) {
        return true;
    }
    if let Some(mb) = err.as_musicbrainz_error() {
        return !mb.is_not_found() && is_retryable_musicbrainz_error_msg(&mb.to_string());
    }
    matches!(
        err,
        musicbrainz_rs::ParsingError::ApiResponseError { source, .. } if source.is_retryable()
    )
}

enum AttemptOutcome<T> {
    Ok(Option<T>),
    Retry(anyhow::Error),
    Fatal(anyhow::Error),
}

fn execute_with_retries<T>(
    max_retries: usize,
    mut sleep: impl FnMut(Duration),
    mut attempt: impl FnMut() -> AttemptOutcome<T>,
) -> Result<Option<T>> {
    for retry_idx in 0..=max_retries {
        match attempt() {
            AttemptOutcome::Ok(val) => return Ok(val),
            AttemptOutcome::Fatal(err) => return Err(err),
            AttemptOutcome::Retry(_) if retry_idx < max_retries => {
                sleep(retry_delay(retry_idx));
            }
            AttemptOutcome::Retry(err) => return Err(err),
        }
    }
    unreachable!()
}

fn fetch_discid_with_retry(disc_id: &str) -> Result<Option<DiscidLookupResponse>> {
    let client = MusicBrainzClient::new(USER_AGENT);
    let uri = client
        .endpoints()
        .endpoint_builder()
        .add_path_fragment("ws/2/discid")
        .add_path_fragment(disc_id)
        .query()
        .add_parameter("fmt", "json")
        .add_parameter(
            "inc",
            "recordings+artist-credits+release-groups+genres+tags+labels",
        )
        .to_uri()
        .map_err(|e| {
            anyhow::Error::new(e).context(format!("Invalid MusicBrainz URI for disc ID '{disc_id}'"))
        })?;

    let total_attempts = MAX_RETRIES + 1;
    execute_with_retries(MAX_RETRIES, thread::sleep, || {
        let mut request = ApiRequest::builder()
            .uri(uri.clone())
            .verb(HTTPVerb::Get)
            .max_tries(1)
            .parser(MusicBrainzParser::<DiscidLookupResponse>::default())
            .build();

        let response = match request.send(&client.api_client) {
            Ok(resp) => resp,
            Err(e) => {
                return AttemptOutcome::Retry(anyhow::Error::new(e).context(format!(
                    "MusicBrainz HTTP request failed after {total_attempts} attempts"
                )));
            }
        };

        let status = response.inner.data.status().as_u16();
        if status == 404 {
            return AttemptOutcome::Ok(None);
        }
        if is_retryable_status(status) {
            return AttemptOutcome::Retry(anyhow::anyhow!(
                "MusicBrainz returned HTTP {status} after {total_attempts} attempts"
            ));
        }

        match response.parse() {
            Ok(data) => AttemptOutcome::Ok(Some(data)),
            Err(e) if e.as_musicbrainz_error().is_some_and(|mb| mb.is_not_found()) => {
                AttemptOutcome::Ok(None)
            }
            Err(e) if is_retryable_parse_error(status, &e) => AttemptOutcome::Retry(
                anyhow::Error::new(e).context(format!(
                    "MusicBrainz transient error after {total_attempts} attempts"
                )),
            ),
            Err(e) => AttemptOutcome::Fatal(
                anyhow::Error::new(e).context("Failed to parse MusicBrainz response"),
            ),
        }
    })
}

pub(crate) fn parse_cdstub(disc_id: &str, stub: CdStubResponse) -> AlbumMetadata {
    let title = if stub.title.trim().is_empty() {
        UNKNOWN_TITLE.to_string()
    } else {
        stub.title
    };
    let artist = if stub.artist.trim().is_empty() {
        UNKNOWN_ARTIST.to_string()
    } else {
        stub.artist
    };
    let is_compilation = artist.eq_ignore_ascii_case("Various Artists");

    let mut tracks = Vec::with_capacity(stub.tracks.len());
    let mut track_artists = Vec::with_capacity(stub.tracks.len());
    for t in stub.tracks {
        tracks.push((t.title, String::new()));
        track_artists.push(t.artist.filter(|a| !a.trim().is_empty()));
    }

    AlbumMetadata {
        title,
        artist,
        disc_id: disc_id.to_string(),
        barcode: stub.barcode.unwrap_or_default(),
        tracks,
        track_artists,
        is_compilation,
        ..Default::default()
    }
}

pub(crate) fn parse_releases(disc_id: &str, releases: Vec<Release>) -> Vec<AlbumMetadata> {
    let mut albums = Vec::new();
    for release in releases {
        let mut media_list = release.media.unwrap_or_default();
        let disc_count = media_list.len() as u32;

        let target_idx = media_list
            .iter()
            .position(|m| {
                m.discs
                    .as_ref()
                    .is_some_and(|discs| discs.iter().any(|d| d.id == disc_id))
            })
            .unwrap_or(0);
        if target_idx >= media_list.len() {
            continue;
        }
        let active_medium = media_list.swap_remove(target_idx);

        let disc_number = active_medium.position.unwrap_or(1);
        let disc_subtitle = active_medium.title.unwrap_or_default();
        let media_format = active_medium.format.unwrap_or_default();

        let mut medium_tracks = active_medium.tracks.unwrap_or_default();
        medium_tracks.sort_by_key(|t| t.position);

        let mut tracks = Vec::with_capacity(medium_tracks.len());
        let mut release_track_ids = Vec::with_capacity(medium_tracks.len());
        let mut track_artists = Vec::with_capacity(medium_tracks.len());
        let mut track_artist_sorts = Vec::with_capacity(medium_tracks.len());
        let mut track_artist_ids = Vec::with_capacity(medium_tracks.len());
        for t in medium_tracks {
            let effective_credits = t
                .artist_credit
                .as_deref()
                .filter(|c| !c.is_empty())
                .or_else(|| {
                    t.recording
                        .as_ref()
                        .and_then(|r| r.artist_credit.as_deref())
                        .filter(|c| !c.is_empty())
                });
            let track_artist = format_artist_credits(effective_credits);
            let track_artist_sort = format_artist_sort_names(effective_credits);
            let artist_ids = extract_artist_ids(effective_credits);
            let recording_id = t.recording.map(|r| r.id).unwrap_or_default();

            tracks.push((t.title, recording_id));
            release_track_ids.push(t.id);
            track_artists.push(track_artist);
            track_artist_sorts.push(track_artist_sort);
            track_artist_ids.push(artist_ids);
        }

        let credits = release.artist_credit.as_deref();
        let artist = format_artist_credits(credits).unwrap_or_else(|| UNKNOWN_ARTIST.to_string());
        let album_artist_sort = format_artist_sort_names(credits).unwrap_or_default();
        let album_artist_ids = extract_artist_ids(credits);

        let rg = release.release_group.as_ref();
        let release_group_id = rg.map(|g| g.id.clone()).unwrap_or_default();
        let original_date = rg
            .and_then(|g| g.first_release_date.as_ref())
            .map(|d| d.0.clone())
            .unwrap_or_default();
        let release_types = extract_release_types(rg);
        let is_compilation = release_types.iter().any(|t| t == "compilation")
            || artist.eq_ignore_ascii_case("Various Artists");

        let (labels, catalog_numbers) = extract_labels_and_catalogs(release.label_info.as_deref());

        let tr = release.text_representation.as_ref();
        let script = tr
            .and_then(|t| t.script.as_ref())
            .map_or_else(String::new, |s| s.code().into());
        let language = tr
            .and_then(|t| t.language.as_ref())
            .map_or_else(String::new, |l| l.code().into());

        let genre = extract_top_genres(rg, release.genres.as_deref(), release.tags.as_deref());

        let title = if release.title.trim().is_empty() {
            UNKNOWN_TITLE.to_string()
        } else {
            release.title
        };

        albums.push(AlbumMetadata {
            title,
            artist,
            album_artist_sort,
            album_id: release.id,
            disc_id: disc_id.to_string(),
            barcode: release.barcode.unwrap_or_default(),
            release_group_id,
            album_artist_ids,
            media_format,
            packaging: release
                .packaging
                .as_ref()
                .and_then(format_packaging)
                .unwrap_or_default()
                .to_string(),
            country: release.country.unwrap_or_default(),
            genre,
            disc_number,
            disc_count,
            disc_subtitle,
            tracks,
            release_track_ids,
            track_artists,
            track_artist_sorts,
            track_artist_ids,
            date: release.date.map(|d| d.0).unwrap_or_default(),
            original_date,
            release_status: release
                .status
                .as_ref()
                .and_then(format_release_status)
                .unwrap_or_default()
                .to_string(),
            release_types,
            is_compilation,
            labels,
            catalog_numbers,
            asin: release.asin.unwrap_or_default(),
            script,
            language,
        });
    }

    albums
}

pub fn fetch_album_metadata(disc_id: &str) -> Result<LookupResult> {
    let Some(response) = fetch_discid_with_retry(disc_id)? else {
        return Ok(LookupResult::NotFound);
    };

    match response {
        DiscidLookupResponse::Discid(discid_data) => {
            let albums = parse_releases(disc_id, discid_data.releases.unwrap_or_default());
            if albums.is_empty() {
                Ok(LookupResult::NotFound)
            } else {
                Ok(LookupResult::Releases(albums))
            }
        }
        DiscidLookupResponse::CdStub(stub) => {
            Ok(LookupResult::CdStub(Box::new(parse_cdstub(disc_id, stub))))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use musicbrainz_rs::entity::artist::Artist;
    use musicbrainz_rs::entity::discid::Disc;
    use musicbrainz_rs::entity::recording::Recording;
    use musicbrainz_rs::entity::release::{Media, Track};

    fn make_credit(name: &str, joinphrase: Option<&str>) -> ArtistCredit {
        ArtistCredit {
            name: name.to_string(),
            joinphrase: joinphrase.map(str::to_string),
            artist: Artist {
                id: format!("artist-{name}"),
                name: name.to_string(),
                sort_name: name.to_string(),
                disambiguation: String::new(),
                artist_type: None,
                artist_type_id: None,
                area: None,
                begin_area: None,
                end_area: None,
                relations: None,
                releases: None,
                works: None,
                release_groups: None,
                recordings: None,
                aliases: None,
                tags: None,
                rating: None,
                genres: None,
                annotation: None,
                country: None,
                life_span: None,
                gender: None,
                gender_id: None,
                ipis: None,
                isnis: None,
                score: None,
            },
        }
    }

    fn make_recording(
        id: &str,
        title: &str,
        artist_credit: Option<Vec<ArtistCredit>>,
    ) -> Recording {
        Recording {
            id: id.to_string(),
            title: title.to_string(),
            video: None,
            length: None,
            disambiguation: None,
            isrcs: None,
            relations: None,
            releases: None,
            artist_credit,
            aliases: None,
            tags: None,
            rating: None,
            genres: None,
            annotation: None,
            first_release_date: None,
            score: None,
        }
    }

    #[test]
    fn format_artist_credits_joins_multiple_artists() {
        let credits = vec![
            make_credit("Daft Punk", Some(" feat. ")),
            make_credit("Pharrell Williams", Some(" & ")),
            make_credit("Nile Rodgers", None),
        ];
        assert_eq!(
            format_artist_credits(Some(&credits)).as_deref(),
            Some("Daft Punk feat. Pharrell Williams & Nile Rodgers")
        );
        assert_eq!(format_artist_credits(Some(&[])), None);
        assert_eq!(format_artist_credits(None), None);
    }

    #[test]
    fn format_packaging_uses_musicbrainz_display_names() {
        assert_eq!(
            format_packaging(&ReleasePackaging::JewelCase),
            Some("Jewel Case")
        );
        assert_eq!(
            format_packaging(&ReleasePackaging::CardboardPaperSleeve),
            Some("Cardboard/Paper Sleeve")
        );
        assert_eq!(
            format_packaging(&ReleasePackaging::SlimJewelCase),
            Some("Slim Jewel Case")
        );
        assert_eq!(format_packaging(&ReleasePackaging::None), None);
        assert_eq!(
            format_packaging(&ReleasePackaging::UnrecognizedReleasePackaging),
            None
        );
    }

    #[test]
    fn format_release_status_uses_lowercase_picard_values() {
        assert_eq!(
            format_release_status(&ReleaseStatus::Official),
            Some("official")
        );
        assert_eq!(
            format_release_status(&ReleaseStatus::PseudoRelease),
            Some("pseudo-release")
        );
        assert_eq!(
            format_release_status(&ReleaseStatus::UnrecognizedReleaseStatus),
            None
        );
    }

    #[test]
    fn parse_releases_handles_multi_artist_track_sorting_and_disc_selection() {
        let target_disc_id = "DISC2_ID";
        let release = Release {
            id: "rel-1".to_string(),
            title: "Compilation".to_string(),
            status_id: None,
            status: Some(ReleaseStatus::Official),
            date: None,
            country: Some("US".to_string()),
            quality: None,
            barcode: Some("123456".to_string()),
            disambiguation: None,
            packaging_id: None,
            packaging: Some(ReleasePackaging::JewelCase),
            relations: None,
            release_group: None,
            artist_credit: Some(vec![make_credit("Various Artists", None)]),
            media: Some(vec![
                Media {
                    id: "med-1".to_string(),
                    discs: Some(vec![Disc {
                        id: "DISC1_ID".to_string(),
                        offset_count: 1,
                        sectors: 1000,
                        offsets: vec![150],
                    }]),
                    title: None,
                    position: Some(1),
                    track_count: 1,
                    disc_count: Some(1),
                    format_id: None,
                    format: Some("CD".to_string()),
                    tracks: Some(vec![]),
                    track_offset: None,
                    data_tracks: None,
                },
                Media {
                    id: "med-2".to_string(),
                    discs: Some(vec![Disc {
                        id: target_disc_id.to_string(),
                        offset_count: 2,
                        sectors: 2000,
                        offsets: vec![150, 1000],
                    }]),
                    title: None,
                    position: Some(2),
                    track_count: 2,
                    disc_count: Some(1),
                    format_id: None,
                    format: Some("CD".to_string()),
                    tracks: Some(vec![
                        Track {
                            id: "t-2".to_string(),
                            position: 2,
                            number: "2".to_string(),
                            title: "Second Song".to_string(),
                            length: None,
                            artist_credit: Some(vec![
                                make_credit("Artist B", Some(" & ")),
                                make_credit("Artist C", None),
                            ]),
                            recording: Some(make_recording("rec-2", "Second Song", None)),
                        },
                        Track {
                            id: "t-1".to_string(),
                            position: 1,
                            number: "1".to_string(),
                            title: "First Song".to_string(),
                            length: None,
                            artist_credit: None,
                            recording: Some(make_recording(
                                "rec-1",
                                "First Song",
                                Some(vec![make_credit("Artist A", None)]),
                            )),
                        },
                    ]),
                    track_offset: None,
                    data_tracks: None,
                },
            ]),
            label_info: None,
            tags: None,
            aliases: None,
            genres: None,
            annotation: None,
            asin: None,
            text_representation: None,
            cover_art_archive: None,
            release_events: None,
            score: None,
        };

        let parsed = parse_releases(target_disc_id, vec![release]);
        assert_eq!(parsed.len(), 1);
        let album = &parsed[0];
        assert_eq!(album.disc_number, 2);
        assert_eq!(album.disc_count, 2);
        assert_eq!(album.artist, "Various Artists");
        assert_eq!(album.packaging, "Jewel Case");
        assert_eq!(album.release_status, "official");
        assert_eq!(
            album.tracks,
            vec![
                ("First Song".to_string(), "rec-1".to_string()),
                ("Second Song".to_string(), "rec-2".to_string()),
            ]
        );
        assert_eq!(
            album.track_artists,
            vec![
                Some("Artist A".to_string()),
                Some("Artist B & Artist C".to_string()),
            ]
        );
    }

    use musicbrainz_rs::entity::genre::Genre;
    use musicbrainz_rs::entity::tag::Tag;

    fn make_genre(name: &str, count: Option<u32>) -> Genre {
        Genre {
            id: None,
            count,
            name: name.to_string(),
            disambiguation: None,
        }
    }

    fn make_tag(name: &str, count: Option<i32>) -> Tag {
        Tag {
            name: name.to_string(),
            count,
            score: None,
        }
    }

    #[test]
    fn extract_top_genres_none_returns_empty() {
        assert!(extract_top_genres(None, None, None).is_empty());
    }

    #[test]
    fn extract_top_genres_ignores_negative_and_zero_tag_counts() {
        let rg = ReleaseGroup {
            genres: Some(vec![make_genre("rock", Some(10))]),
            tags: Some(vec![
                make_tag("bad-downvoted-tag", Some(-1)),
                make_tag("very-downvoted", Some(i32::MIN)),
                make_tag("zero-tag", Some(0)),
                make_tag("indie", Some(5)),
            ]),
            ..Default::default()
        };

        assert_eq!(
            extract_top_genres(Some(&rg), None, None),
            vec!["rock", "indie"]
        );
    }

    #[test]
    fn extract_top_genres_sorts_dedups_case_insensitively_and_limits_to_3() {
        let rg = ReleaseGroup {
            genres: Some(vec![
                make_genre("Rock", Some(20)),
                make_genre("Jazz", Some(5)),
                make_genre("Electronic", Some(50)),
                make_genre("Ambient", Some(15)),
            ]),
            tags: Some(vec![
                make_tag("rock", Some(10)),
                make_tag("ELECTRONIC", Some(1)),
            ]),
            ..Default::default()
        };

        assert_eq!(
            extract_top_genres(Some(&rg), None, None),
            vec!["Electronic", "Rock", "Ambient"]
        );
    }

    #[test]
    fn extract_top_genres_includes_release_level_genres_and_tags() {
        let release_genres = vec![make_genre("Synthwave", Some(12))];
        let release_tags = vec![make_tag("retro", Some(7)), make_tag("bad", Some(-2))];

        assert_eq!(
            extract_top_genres(None, Some(&release_genres), Some(&release_tags)),
            vec!["Synthwave", "retro"]
        );
    }

    #[test]
    fn parse_cdstub_produces_album_metadata_with_tracks_and_artists() {
        let stub = CdStubResponse {
            title: "Indie Demo".to_string(),
            artist: "Local Band".to_string(),
            barcode: Some("012345678905".to_string()),
            tracks: vec![
                CdStubTrack {
                    title: "Intro".to_string(),
                    artist: None,
                },
                CdStubTrack {
                    title: "Guest Song".to_string(),
                    artist: Some("Guest Artist".to_string()),
                },
            ],
        };

        let album = parse_cdstub("STUB_DISC_1", stub);
        assert_eq!(album.title, "Indie Demo");
        assert_eq!(album.artist, "Local Band");
        assert_eq!(album.disc_id, "STUB_DISC_1");
        assert_eq!(album.barcode, "012345678905");
        assert!(!album.is_compilation);
        assert_eq!(
            album.tracks,
            vec![
                ("Intro".to_string(), String::new()),
                ("Guest Song".to_string(), String::new()),
            ]
        );
        assert_eq!(
            album.track_artists,
            vec![None, Some("Guest Artist".to_string())]
        );
    }

    #[test]
    fn parse_cdstub_falls_back_on_empty_fields() {
        let stub = CdStubResponse {
            title: "   ".to_string(),
            artist: String::new(),
            barcode: None,
            tracks: vec![CdStubTrack {
                title: "Untitled".to_string(),
                artist: Some("   ".to_string()),
            }],
        };

        let album = parse_cdstub("STUB_DISC_2", stub);
        assert_eq!(album.title, UNKNOWN_TITLE);
        assert_eq!(album.artist, UNKNOWN_ARTIST);
        assert_eq!(album.disc_id, "STUB_DISC_2");
        assert_eq!(album.track_artists, vec![None]);
    }

    #[test]
    fn discid_lookup_response_deserializes_real_discid_and_cdstub_json() {
        let discid_json = r#"{
            "id": "DISC_ID_123",
            "offset-count": 2,
            "sectors": 20000,
            "offsets": [150, 10000],
            "releases": []
        }"#;
        let parsed: DiscidLookupResponse = serde_json::from_str(discid_json).unwrap();
        assert!(matches!(parsed, DiscidLookupResponse::Discid(d) if d.id == "DISC_ID_123"));

        let cdstub_json = r#"{
            "id": "STUB_ID_456",
            "title": "Garage Tape",
            "artist": "Various Artists",
            "barcode": "987654321",
            "count": 2,
            "tracks": [
                {"title": "Track A", "length": 180000},
                {"title": "Track B", "artist": "Feat X", "length": 210000}
            ]
        }"#;
        let parsed: DiscidLookupResponse = serde_json::from_str(cdstub_json).unwrap();
        match parsed {
            DiscidLookupResponse::CdStub(stub) => {
                let album = parse_cdstub("STUB_ID_456", stub);
                assert_eq!(album.title, "Garage Tape");
                assert_eq!(album.artist, "Various Artists");
                assert_eq!(album.disc_id, "STUB_ID_456");
                assert!(album.is_compilation);
                assert_eq!(album.tracks.len(), 2);
                assert_eq!(album.track_artists, vec![None, Some("Feat X".to_string())]);
            }
            DiscidLookupResponse::Discid(_) => panic!("expected CdStub variant"),
        }
    }

    #[test]
    fn parse_releases_skips_empty_media_and_handles_missing_artist_and_none_packaging() {
        let empty_media_release = Release {
            id: "rel-empty".to_string(),
            title: "No Media".to_string(),
            status_id: None,
            status: None,
            date: None,
            country: None,
            quality: None,
            barcode: None,
            disambiguation: None,
            packaging_id: None,
            packaging: None,
            relations: None,
            release_group: None,
            artist_credit: None,
            media: Some(vec![]),
            label_info: None,
            tags: None,
            aliases: None,
            genres: None,
            annotation: None,
            asin: None,
            text_representation: None,
            cover_art_archive: None,
            release_events: None,
            score: None,
        };

        let fallback_release = Release {
            id: "rel-fallback".to_string(),
            title: "Fallback Album".to_string(),
            status_id: None,
            status: Some(ReleaseStatus::Bootleg),
            date: None,
            country: None,
            quality: None,
            barcode: None,
            disambiguation: None,
            packaging_id: None,
            packaging: Some(ReleasePackaging::None),
            relations: None,
            release_group: None,
            artist_credit: None,
            media: Some(vec![Media {
                id: "med-1".to_string(),
                discs: None,
                title: None,
                position: None,
                track_count: 1,
                disc_count: None,
                format_id: None,
                format: None,
                tracks: Some(vec![]),
                track_offset: None,
                data_tracks: None,
            }]),
            label_info: None,
            tags: Some(vec![make_tag("live", Some(4))]),
            aliases: None,
            genres: None,
            annotation: None,
            asin: None,
            text_representation: None,
            cover_art_archive: None,
            release_events: None,
            score: None,
        };

        let albums = parse_releases("ANY_DISC", vec![empty_media_release, fallback_release]);
        assert_eq!(albums.len(), 1);
        assert_eq!(albums[0].disc_id, "ANY_DISC");
        assert_eq!(albums[0].artist, UNKNOWN_ARTIST);
        assert_eq!(albums[0].packaging, "");
        assert_eq!(albums[0].release_status, "bootleg");
        assert_eq!(albums[0].disc_number, 1);
        assert_eq!(albums[0].genre, vec!["live"]);
    }

    #[test]
    fn format_artist_sort_names_joins_and_falls_back() {
        let mut c1 = make_credit("The Beatles", Some(" & "));
        c1.artist.sort_name = "Beatles, The".to_string();
        let mut c2 = make_credit("Billy Preston", None);
        c2.artist.sort_name = String::new(); // falls back to credit name

        assert_eq!(
            format_artist_sort_names(Some(&[c1, c2])),
            Some("Beatles, The & Billy Preston".to_string())
        );
        assert_eq!(format_artist_sort_names(None), None);
        assert_eq!(format_artist_sort_names(Some(&[])), None);
    }

    #[test]
    fn extract_artist_ids_dedupes_and_skips_empty() {
        let mut c1 = make_credit("A", Some(" & "));
        c1.artist.id = "id-1".to_string();
        let mut c2 = make_credit("B", Some(" feat. "));
        c2.artist.id = "id-1".to_string(); // duplicate
        let mut c3 = make_credit("C", None);
        c3.artist.id = "   ".to_string(); // empty
        let mut c4 = make_credit("D", None);
        c4.artist.id = "id-2".to_string();

        assert_eq!(
            extract_artist_ids(Some(&[c1, c2, c3, c4])),
            vec!["id-1".to_string(), "id-2".to_string()]
        );
        assert!(extract_artist_ids(None).is_empty());
    }

    #[test]
    fn parse_releases_extracts_rich_metadata_from_json() {
        let json = r#"{
            "id": "RICH_DISC_ID",
            "offset-count": 2,
            "sectors": 30000,
            "offsets": [150, 15000],
            "releases": [{
                "id": "rel-rich-1",
                "title": "Live Anthology",
                "status": "Official",
                "date": "2020-11-15",
                "country": "GB",
                "barcode": "5099900000001",
                "asin": "B08XYZ1234",
                "packaging": "Digipak",
                "text-representation": {
                    "language": "eng",
                    "script": "Latn"
                },
                "artist-credit": [{
                    "name": "The Cure",
                    "artist": {
                        "id": "artist-cure",
                        "name": "The Cure",
                        "sort-name": "Cure, The"
                    }
                }],
                "release-group": {
                    "id": "rg-rich-1",
                    "title": "Live Anthology",
                    "primary-type": "Album",
                    "secondary-types": ["Compilation", "Live"],
                    "first-release-date": "1993-10-05"
                },
                "label-info": [
                    {
                        "catalog-number": "FIXCD 22",
                        "label": { "id": "lbl-1", "name": "Fiction Records" }
                    },
                    {
                        "catalog-number": "FIXCD 22",
                        "label": { "id": "lbl-1", "name": "Fiction Records" }
                    },
                    {
                        "catalog-number": "519 999-2",
                        "label": { "id": "lbl-2", "name": "Polydor" }
                    }
                ],
                "media": [{
                    "id": "med-rich-1",
                    "position": 2,
                    "title": "Paris Concert",
                    "format": "CD",
                    "track-count": 2,
                    "discs": [{
                        "id": "RICH_DISC_ID",
                        "offset-count": 2,
                        "sectors": 30000,
                        "offsets": [150, 15000]
                    }],
                    "tracks": [
                        {
                            "id": "rel-trk-1",
                            "number": "1",
                            "position": 1,
                            "title": "The Figurehead",
                            "artist-credit": [
                                {
                                    "name": "The Cure",
                                    "joinphrase": " feat. ",
                                    "artist": {
                                        "id": "artist-cure",
                                        "name": "The Cure",
                                        "sort-name": "Cure, The"
                                    }
                                },
                                {
                                    "name": "Guest",
                                    "artist": {
                                        "id": "artist-guest",
                                        "name": "Guest",
                                        "sort-name": "Guest, Special"
                                    }
                                }
                            ],
                            "recording": {
                                "id": "rec-1",
                                "title": "The Figurehead"
                            }
                        },
                        {
                            "id": "rel-trk-2",
                            "number": "2",
                            "position": 2,
                            "title": "One Hundred Years",
                            "recording": {
                                "id": "rec-2",
                                "title": "One Hundred Years"
                            }
                        }
                    ]
                }]
            }]
        }"#;

        let parsed: DiscidLookupResponse = serde_json::from_str(json).unwrap();
        let DiscidLookupResponse::Discid(discid) = parsed else {
            panic!("expected Discid variant");
        };
        let albums = parse_releases("RICH_DISC_ID", discid.releases.unwrap_or_default());
        assert_eq!(albums.len(), 1);
        let album = &albums[0];

        assert_eq!(album.disc_id, "RICH_DISC_ID");
        assert_eq!(album.artist, "The Cure");
        assert_eq!(album.album_artist_sort, "Cure, The");
        assert_eq!(album.album_artist_ids, vec!["artist-cure"]);
        assert_eq!(album.disc_number, 2);
        assert_eq!(album.disc_subtitle, "Paris Concert");
        assert_eq!(album.original_date, "1993-10-05");
        assert_eq!(album.release_types, vec!["album", "compilation", "live"]);
        assert!(album.is_compilation);
        assert_eq!(album.labels, vec!["Fiction Records", "Polydor"]);
        assert_eq!(album.catalog_numbers, vec!["FIXCD 22", "519 999-2"]);
        assert_eq!(album.asin, "B08XYZ1234");
        assert_eq!(album.script, "Latn");
        assert_eq!(album.language, "eng");

        assert_eq!(album.release_track_ids, vec!["rel-trk-1", "rel-trk-2"]);
        assert_eq!(
            album.track_artist_sorts,
            vec![Some("Cure, The feat. Guest, Special".to_string()), None]
        );
        assert_eq!(
            album.track_artist_ids,
            vec![
                vec!["artist-cure".to_string(), "artist-guest".to_string()],
                vec![],
            ]
        );
    }

    #[test]
    fn retry_delay_increases_exponentially() {
        assert_eq!(retry_delay(0), Duration::from_millis(500));
        assert_eq!(retry_delay(1), Duration::from_millis(1000));
        assert_eq!(retry_delay(2), Duration::from_millis(2000));
    }

    #[test]
    fn is_retryable_status_identifies_rate_limit_and_5xx() {
        assert!(is_retryable_status(429));
        assert!(is_retryable_status(500));
        assert!(is_retryable_status(502));
        assert!(is_retryable_status(503));
        assert!(is_retryable_status(504));
        assert!(!is_retryable_status(200));
        assert!(!is_retryable_status(400));
        assert!(!is_retryable_status(401));
        assert!(!is_retryable_status(403));
        assert!(!is_retryable_status(404));
    }

    #[test]
    fn is_retryable_musicbrainz_error_msg_identifies_transient_errors() {
        assert!(is_retryable_musicbrainz_error_msg(
            "Your requests are exceeding the allowable rate limit."
        ));
        assert!(is_retryable_musicbrainz_error_msg("Service Unavailable"));
        assert!(is_retryable_musicbrainz_error_msg("Too Many Requests"));
        assert!(is_retryable_musicbrainz_error_msg(
            "Server temporarily unavailable"
        ));
        assert!(!is_retryable_musicbrainz_error_msg("Not Found"));
        assert!(!is_retryable_musicbrainz_error_msg("Invalid discid"));
    }

    #[test]
    fn execute_with_retries_retries_3_times_with_increasing_delay() {
        let mut attempts = 0usize;
        let mut sleeps = Vec::new();
        let res: Result<Option<u32>> = execute_with_retries(
            MAX_RETRIES,
            |d| sleeps.push(d),
            || {
                attempts += 1;
                AttemptOutcome::Retry(anyhow::anyhow!("HTTP 503"))
            },
        );
        assert!(res.is_err());
        assert_eq!(attempts, 4); // 1 initial + 3 retries
        assert_eq!(
            sleeps,
            vec![
                Duration::from_millis(500),
                Duration::from_millis(1000),
                Duration::from_millis(2000),
            ]
        );
    }

    #[test]
    fn execute_with_retries_succeeds_after_transient_failures() {
        let mut attempts = 0usize;
        let mut sleeps = Vec::new();
        let res = execute_with_retries(
            MAX_RETRIES,
            |d| sleeps.push(d),
            || {
                attempts += 1;
                if attempts < 3 {
                    AttemptOutcome::Retry(anyhow::anyhow!("HTTP 503"))
                } else {
                    AttemptOutcome::Ok(Some("ok"))
                }
            },
        )
        .unwrap();
        assert_eq!(res, Some("ok"));
        assert_eq!(attempts, 3);
        assert_eq!(
            sleeps,
            vec![Duration::from_millis(500), Duration::from_millis(1000)]
        );
    }

    #[test]
    fn execute_with_retries_stops_immediately_on_not_found_and_fatal_errors() {
        let mut attempts = 0usize;
        let mut sleeps = Vec::new();
        let not_found: Result<Option<u32>> = execute_with_retries(
            MAX_RETRIES,
            |d| sleeps.push(d),
            || {
                attempts += 1;
                AttemptOutcome::Ok(None)
            },
        );
        assert_eq!(not_found.unwrap(), None);
        assert_eq!(attempts, 1);
        assert!(sleeps.is_empty());

        let mut fatal_attempts = 0usize;
        let fatal: Result<Option<u32>> = execute_with_retries(
            MAX_RETRIES,
            |d| sleeps.push(d),
            || {
                fatal_attempts += 1;
                AttemptOutcome::Fatal(anyhow::anyhow!("400 Bad Request"))
            },
        );
        assert!(fatal.is_err());
        assert_eq!(fatal_attempts, 1);
        assert!(sleeps.is_empty());
    }

    #[test]
    fn extract_top_genres_trims_and_skips_blank_names() {
        let rg = ReleaseGroup {
            genres: Some(vec![
                make_genre("   ", Some(100)),
                make_genre("", Some(90)),
                make_genre("  Rock  ", Some(20)),
            ]),
            tags: Some(vec![
                make_tag("\t\n ", Some(50)),
                make_tag("  rock\t", Some(15)),
                make_tag("  Post-Punk ", Some(10)),
            ]),
            ..Default::default()
        };

        assert_eq!(
            extract_top_genres(Some(&rg), None, None),
            vec!["Rock", "Post-Punk"]
        );
    }

    #[test]
    fn parse_releases_falls_back_to_unknown_title_when_blank() {
        let make_release_with_title = |title: &str| Release {
            id: "rel-blank".to_string(),
            title: title.to_string(),
            status_id: None,
            status: None,
            date: None,
            country: None,
            quality: None,
            barcode: None,
            disambiguation: None,
            packaging_id: None,
            packaging: None,
            relations: None,
            release_group: None,
            artist_credit: None,
            media: Some(vec![Media {
                id: "med-1".to_string(),
                discs: None,
                title: None,
                position: Some(1),
                track_count: 0,
                disc_count: None,
                format_id: None,
                format: None,
                tracks: Some(vec![]),
                track_offset: None,
                data_tracks: None,
            }]),
            label_info: None,
            tags: None,
            aliases: None,
            genres: None,
            annotation: None,
            asin: None,
            text_representation: None,
            cover_art_archive: None,
            release_events: None,
            score: None,
        };

        let albums = parse_releases(
            "DISC_BLANK",
            vec![
                make_release_with_title(""),
                make_release_with_title("   \t "),
            ],
        );
        assert_eq!(albums.len(), 2);
        assert_eq!(albums[0].title, UNKNOWN_TITLE);
        assert_eq!(albums[1].title, UNKNOWN_TITLE);
    }
}
