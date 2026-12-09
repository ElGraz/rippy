use std::collections::HashSet;
use std::thread;
use std::time::Duration;

use anyhow::{Result, anyhow};
use musicbrainz_rs::entity::discid::Discid;
use musicbrainz_rs::entity::release_group::ReleaseGroup;
use musicbrainz_rs::prelude::*;

use crate::models::AlbumMetadata;

const MAX_ATTEMPTS: usize = 3;
const RETRY_BASE_DELAY: Duration = Duration::from_millis(500);

/// Extracts up to the top 3 genres/tags from a ReleaseGroup, sorted by popularity.
#[must_use]
pub fn extract_top_genres(release_group: Option<&ReleaseGroup>) -> Vec<String> {
    let Some(rg) = release_group else {
        return Vec::new();
    };

    let mut weighted: Vec<(String, u32)> = Vec::new();
    if let Some(genres) = &rg.genres {
        weighted.extend(
            genres
                .iter()
                .map(|g| (g.name.clone(), g.count.unwrap_or(100))),
        );
    }
    if let Some(tags) = &rg.tags {
        weighted.extend(
            tags.iter()
                .map(|t| (t.name.clone(), t.count.unwrap_or(1) as u32)),
        );
    }

    weighted.sort_by_key(|a| std::cmp::Reverse(a.1));

    let mut seen = HashSet::new();
    weighted
        .into_iter()
        .map(|(name, _)| name)
        .filter(|name| seen.insert(name.clone()))
        .take(3)
        .collect()
}

fn fetch_discid_with_retry(disc_id: &str) -> Result<Option<Discid>> {
    for attempt in 1..=MAX_ATTEMPTS {
        let res = Discid::fetch()
            .id(disc_id)
            .with_recordings()
            .with_artist_credits()
            .with_release_groups()
            .with_genres()
            .with_tags()
            .execute();

        match res {
            Ok(data) => return Ok(Some(data)),
            Err(e) if e.as_musicbrainz_error().is_some_and(|mb| mb.is_not_found()) => {
                return Ok(None);
            }
            Err(e) if attempt < MAX_ATTEMPTS => {
                let delay = RETRY_BASE_DELAY * attempt as u32;
                let _ = e;
                thread::sleep(delay);
            }
            Err(e) => return Err(anyhow!("MusicBrainz lookup failed: {e}")),
        }
    }
    unreachable!()
}

pub fn fetch_album_metadata(disc_id: &str) -> Result<Vec<AlbumMetadata>> {
    let Some(discid_data) = fetch_discid_with_retry(disc_id)? else {
        return Ok(Vec::new());
    };

    let mut albums = Vec::new();
    for release in discid_data.releases.unwrap_or_default() {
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
        let tracks = active_medium
            .tracks
            .unwrap_or_default()
            .into_iter()
            .map(|t| (t.title, t.recording.map(|r| r.id).unwrap_or_default()))
            .collect();

        let artist = release
            .artist_credit
            .as_ref()
            .and_then(|c| c.first())
            .map(|c| c.name.clone())
            .unwrap_or_else(|| "Unknown Artist".to_string());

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
                .map(|p| format!("{p:?}"))
                .unwrap_or_default(),
            country: release.country.unwrap_or_default(),
            genre: extract_top_genres(release.release_group.as_ref()),
            disc_number,
            disc_count,
            tracks,
            date: release.date.map(|d| d.0).unwrap_or_default(),
            release_status: release.status.map(|s| format!("{s:?}")).unwrap_or_default(),
        });
    }

    Ok(albums)
}
