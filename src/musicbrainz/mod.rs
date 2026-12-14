use std::collections::HashSet;
use std::thread;
use std::time::Duration;

use anyhow::{Result, anyhow};
use musicbrainz_rs::api::ApiEndpointError;
use musicbrainz_rs::client::MusicBrainzClient;
use musicbrainz_rs::entity::artist_credit::ArtistCredit;
use musicbrainz_rs::entity::discid::Discid;
use musicbrainz_rs::entity::release::{Release, ReleasePackaging, ReleaseStatus};
use musicbrainz_rs::entity::release_group::ReleaseGroup;
use musicbrainz_rs::prelude::*;

use crate::models::{AlbumMetadata, UNKNOWN_ARTIST};

const MAX_ATTEMPTS: usize = 3;
const RETRY_BASE_DELAY: Duration = Duration::from_millis(500);
const USER_AGENT: &str = concat!(
    env!("CARGO_PKG_NAME"),
    "/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/ElGraz/rippy)"
);

/// Formats a list of MusicBrainz `ArtistCredit` entries using their `joinphrase` values.
#[must_use]
pub(crate) fn format_artist_credits(credits: Option<&[ArtistCredit]>) -> Option<String> {
    let credits = credits?;
    if credits.is_empty() {
        return None;
    }

    let mut out = String::new();
    for credit in credits {
        out.push_str(&credit.name);
        if let Some(joinphrase) = &credit.joinphrase {
            out.push_str(joinphrase);
        }
    }

    let trimmed = out.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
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

/// Extracts up to the top 3 genres/tags from a ReleaseGroup, sorted by popularity.
#[must_use]
pub fn extract_top_genres(release_group: Option<&ReleaseGroup>) -> Vec<String> {
    let Some(rg) = release_group else {
        return Vec::new();
    };

    let mut weighted: Vec<(String, u32)> = Vec::new();
    if let Some(genres) = &rg.genres {
        weighted.extend(genres.iter().filter_map(|g| {
            let count = g.count.unwrap_or(100);
            (count > 0).then(|| (g.name.clone(), count))
        }));
    }
    if let Some(tags) = &rg.tags {
        weighted.extend(tags.iter().filter_map(|t| {
            let count = t.count.unwrap_or(1);
            u32::try_from(count)
                .ok()
                .filter(|&c| c > 0)
                .map(|c| (t.name.clone(), c))
        }));
    }

    weighted.sort_by_key(|a| std::cmp::Reverse(a.1));

    let mut seen = HashSet::new();
    weighted
        .into_iter()
        .map(|(name, _)| name)
        .filter(|name| seen.insert(name.to_lowercase()))
        .take(3)
        .collect()
}

fn is_retryable_error(err: &ApiEndpointError) -> bool {
    matches!(err, ApiEndpointError::ApiRequestError { .. })
}

fn fetch_discid_with_retry(disc_id: &str) -> Result<Option<Discid>> {
    let client = MusicBrainzClient::new(USER_AGENT);

    for attempt in 1..=MAX_ATTEMPTS {
        let res = Discid::fetch()
            .id(disc_id)
            .with_recordings()
            .with_artist_credits()
            .with_release_groups()
            .with_genres()
            .with_tags()
            .execute_with_client(&client);

        match res {
            Ok(data) => return Ok(Some(data)),
            Err(e) if e.as_musicbrainz_error().is_some_and(|mb| mb.is_not_found()) => {
                return Ok(None);
            }
            Err(e) if is_retryable_error(&e) && attempt < MAX_ATTEMPTS => {
                let delay = RETRY_BASE_DELAY * attempt as u32;
                thread::sleep(delay);
            }
            Err(e) => return Err(anyhow!("MusicBrainz lookup failed: {e}")),
        }
    }
    unreachable!()
}

pub(crate) fn parse_releases(disc_id: &str, releases: Vec<Release>) -> Vec<AlbumMetadata> {
    let mut albums = Vec::new();
    for release in releases {
        let media_list = release.media.unwrap_or_default();
        let disc_count = media_list.len() as u32;

        let target_medium = media_list.iter().find(|m| {
            m.discs
                .as_ref()
                .is_some_and(|discs| discs.iter().any(|d| d.id == disc_id))
        });

        let Some(active_medium) = target_medium.or_else(|| media_list.first()).cloned() else {
            continue;
        };

        let disc_number = active_medium.position.unwrap_or(1);
        let media_format = active_medium.format.unwrap_or_default();

        let mut medium_tracks = active_medium.tracks.unwrap_or_default();
        medium_tracks.sort_by_key(|t| t.position);

        let mut tracks = Vec::with_capacity(medium_tracks.len());
        let mut track_artists = Vec::with_capacity(medium_tracks.len());
        for t in medium_tracks {
            let track_artist = format_artist_credits(t.artist_credit.as_deref()).or_else(|| {
                t.recording
                    .as_ref()
                    .and_then(|r| format_artist_credits(r.artist_credit.as_deref()))
            });
            let recording_id = t.recording.map(|r| r.id).unwrap_or_default();
            tracks.push((t.title, recording_id));
            track_artists.push(track_artist);
        }

        let artist = format_artist_credits(release.artist_credit.as_deref())
            .unwrap_or_else(|| UNKNOWN_ARTIST.to_string());

        let release_group_id = release
            .release_group
            .as_ref()
            .map(|rg| rg.id.clone())
            .unwrap_or_default();

        albums.push(AlbumMetadata {
            title: release.title,
            artist,
            album_id: release.id,
            barcode: release.barcode.unwrap_or_default(),
            release_group_id,
            media_format,
            packaging: release
                .packaging
                .as_ref()
                .and_then(format_packaging)
                .unwrap_or_default()
                .to_string(),
            country: release.country.unwrap_or_default(),
            genre: extract_top_genres(release.release_group.as_ref()),
            disc_number,
            disc_count,
            tracks,
            track_artists,
            date: release.date.map(|d| d.0).unwrap_or_default(),
            release_status: release
                .status
                .as_ref()
                .and_then(format_release_status)
                .unwrap_or_default()
                .to_string(),
        });
    }

    albums
}

pub fn fetch_album_metadata(disc_id: &str) -> Result<Vec<AlbumMetadata>> {
    let Some(discid_data) = fetch_discid_with_retry(disc_id)? else {
        return Ok(Vec::new());
    };

    Ok(parse_releases(disc_id, discid_data.releases.unwrap_or_default()))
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
        assert!(extract_top_genres(None).is_empty());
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

        assert_eq!(extract_top_genres(Some(&rg)), vec!["rock", "indie"]);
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
            extract_top_genres(Some(&rg)),
            vec!["Electronic", "Rock", "Ambient"]
        );
    }
}
