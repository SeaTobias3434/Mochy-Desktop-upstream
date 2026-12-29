//! Desktop adapters for the Mochy Music catalog modules.
use super::{modules, track_of, FeedSection, Module, SongItem, YTItem};
use mochy_core::youtube::models::{AlbumRef, ArtistRef};
use reqwest::{Client, Url};
use serde_json::{json, Value};
use std::time::Duration;

pub(super) fn retired(m: &Module) -> bool {
    matches!(m.id.as_str(), "builtin.jiosaavn" | "zip.jiosaavn" | "web.jiosaavn")
}

const MONO: &str = "https://conductor.monochrome.st";

const BUILTINS: [&str; 1] = [
    include_str!("../../../modules/monochrome/manifest.json"),
];

pub(super) fn load_profile(dir: &std::path::Path) -> Vec<Module> {
    let mut saved = modules::load(dir);
    let mut result = Vec::new();
    let count = saved.len();
    saved.retain(|m| !retired(m));
    let mut migrated = saved.len() != count;
    for manifest in BUILTINS {
        let mut builtin = modules::builtin_provider(manifest);
        let id = provider(&builtin).expect("unsupported built-in provider");
        let matches = |m: &Module| m.id == builtin.id || provider(m) == Some(id);
        let previous = saved
            .iter()
            .find(|m| m.id == builtin.id)
            .or_else(|| saved.iter().find(|m| matches(m)));
        if let Some(old) = previous {
            builtin.enabled = old.enabled;
            builtin.values = old.values.clone();
        }
        saved.retain(|m| {
            if !matches(m) {
                return true;
            }
            migrated |= !m.is_builtin();
            false
        });
        result.push(builtin);
    }
    result.extend(saved);
    // Keep extracted assets untouched. The registry is the only source of active entries.
    if migrated {
        if let Err(error) = modules::save(dir, &result) {
            crate::diag::log(&format!("Provider migration: {error}"));
        }
    }
    result
}

pub(super) fn provider(m: &Module) -> Option<&'static str> {
    match (m.id.as_str(), m.base.as_str()) {
        ("builtin.monochrome" | "zip.monochrome" | "web.monochrome", MONO) => Some("monochrome"),
        _ => None,
    }
}
// These keys are persisted in playlists, favorites and the playback queue.
pub(super) fn source(m: &Module) -> Option<&'static str> {
    match provider(m)? {
        "monochrome" => Some("zip.monochrome"),
        _ => None,
    }
}
pub(super) fn owns(song: &SongItem) -> bool {
    matches!(
        song.source.as_deref(),
        Some("zip.monochrome")
    )
}

async fn get(http: &Client, url: Url) -> Option<Value> {
    let response = http
        .get(url)
        .timeout(Duration::from_secs(5))
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    read_json(response).await
}
async fn read_json(mut response: reqwest::Response) -> Option<Value> {
    let mut data = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if data.len() + chunk.len() > 2_000_000 {
            return None;
        }
        data.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&data).ok()
}

fn clean(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&#039;", "'")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}
fn row(m: &Module, v: &Value) -> Option<SongItem> {
    let key = v.get("trackId").or_else(|| v.get("id"))?.as_str()?;
    if key.is_empty() || key == "." || key == ".." {
        return None;
    }
    let names = v["artists"]
        .as_array()
        .or_else(|| v["artistNames"].as_array())?;
    let artists: Vec<_> = names
        .iter()
        .filter_map(|a| {
            a["displayName"]
                .as_str()
                .or_else(|| a["name"].as_str())
                .or_else(|| a.as_str())
        })
        .map(|name| ArtistRef {
            name: clean(name),
            id: None,
        })
        .collect();
    if artists.is_empty() {
        return None;
    }
    let (title, album, image) = (&v["title"], &v["albumTitle"], v["artwork"].as_str());
    let duration = v["duration"]
        .as_i64()
        .map(|d| if d > 10000 { d / 1000 } else { d });
    Some(SongItem {
        id: format!("{}:{key}", source(m)?),
        source: Some(source(m)?.into()),
        title: clean(title.as_str()?),
        artists,
        album: album.as_str().map(|name| AlbumRef {
            name: clean(name),
            id: String::new(),
        }),
        duration,
        thumbnail: image
            .filter(|s| s.starts_with("https://"))
            .unwrap_or_default()
            .into(),
        explicit: v["explicit"]
            .as_bool()
            .or_else(|| v["explicitContent"].as_bool())
            .unwrap_or(false),
        music_video_type: None,
    })
}

fn streamer(m: &Module) -> Option<Url> {
    if provider(m)? != "monochrome" {
        return None;
    }
    let mut base = Url::parse(m.values.get("streamer")?.trim()).ok()?;
    if base.scheme() != "https"
        || !base.username().is_empty()
        || base.password().is_some()
        || base.query().is_some()
        || base.fragment().is_some()
    {
        return None;
    }
    base.path_segments_mut().ok()?.pop_if_empty().push("");
    Some(base)
}

pub(super) async fn search(http: &Client, m: &Module, q: &str) -> Option<Vec<SongItem>> {
    let mut url = if let Some(base) = streamer(m) {
        base.join("search/tracks").ok()?
    } else {
        Url::parse("https://conductor.monochrome.st/catalog/search/tracks").ok()?
    };
    url.query_pairs_mut()
        .append_pair("q", q)
        .append_pair("limit", "10");
    let data = get(http, url).await?;
    let rows = &data["tracks"];
    Some(rows.as_array()?.iter().filter_map(|v| row(m, v)).collect())
}

pub(super) async fn sections(
    http: &Client,
    mods: &tokio::sync::RwLock<Vec<Module>>,
    q: &str,
    summary: bool,
    hide: bool,
) -> Vec<FeedSection> {
    if !summary || q.trim().is_empty() {
        return vec![];
    }
    let active: Vec<_> = mods
        .read()
        .await
        .iter()
        .filter(|m| m.enabled && m.plays_songs() && provider(m).is_some())
        .cloned()
        .collect();
    let active = &active;
    let section = |id| async move {
        let m = active.iter().find(|m| provider(m) == Some(id))?;
        let items: Vec<_> = search(http, m, q)
            .await?
            .into_iter()
            .filter(|s| !hide || !s.explicit)
            .map(YTItem::Song)
            .collect();
        (!items.is_empty()).then(|| FeedSection {
            title: m.name.clone(),
            items,
            label: None,
            thumbnail: None,
            more_browse_id: None,
            more_params: None,
        })
    };
    section("monochrome").await.into_iter().collect()
}

pub(super) async fn resolve(http: &Client, m: &Module, song: &SongItem) -> Option<modules::Found> {
    provider(m)?;
    let direct = song.source.as_deref() == Some(source(m)?);
    if !direct && streamer(m).is_none() && !crate::monochrome::status().1 {
        return None;
    }
    let candidate = if direct {
        song.clone()
    } else {
        let track = track_of(song);
        search(http, m, &format!("{} {}", track.artist, track.title))
            .await?
            .into_iter()
            .find(|s| {
                modules::matches_recording(
                    &track,
                    &json!({"title":s.title,"artist":s.artists[0].name,"duration":s.duration}),
                )
            })?
    };
    let id = candidate.id.strip_prefix(&format!("{}:", source(m)?))?;
    #[cfg(test)]
    if let Some(url) = m.values.get("test_audio") {
        assert!(url.starts_with("http://127.0.0.1:"));
        if let Some(expected) = m.values.get("test_expected_id") {
            assert_eq!(id, expected);
        } else {
            assert_eq!(candidate.source.as_deref(), source(m));
            println!("Live metadata: {} / {} / {:?} s; local test audio",m.name,candidate.title,candidate.duration);
        }
        return Some(modules::Found {
            url: url.clone(),
            module: m.name.clone(),
            format: "wav".into(),
        });
    }
    if let Some(base) = streamer(m) {
        let mut audio = base.join("track").ok()?;
        audio.path_segments_mut().ok()?.push(id);
        return Some(modules::Found {
            url: audio.into(),
            module: m.name.clone(),
            format: "flac".into(),
        });
    }
    let (audio, format) = {
        let mut url = Url::parse("https://conductor.monochrome.st/v2/play").ok()?;
        url.path_segments_mut().ok()?.push(id);
        let data = crate::monochrome::play(url, direct).await?;
        (
            Url::parse(MONO).ok()?.join(data["url"].as_str()?).ok()?,
            "flac".to_owned(),
        )
    };
    if audio.scheme() != "https" {
        return None;
    }
    Some(modules::Found {
        url: audio.into(),
        module: m.name.clone(),
        format: format.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn packages() -> (std::path::PathBuf, Vec<Module>) {
        let dir = std::env::temp_dir().join(format!("mochy-catalog-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut list = vec![];
        for name in ["monochrome"] {
            let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join(format!("../modules/{name}.mochyymodule.zip"));
            let m = modules::install_file(&dir, &file).unwrap();
            assert_eq!(provider(&m), Some(name));
            assert!(m.enabled && m.plays_songs());
            modules::replace(&dir, &mut list, m).unwrap();
        }
        let saved = modules::load(&dir);
        (dir, saved)
    }
    #[test]
    fn fresh_profiles_are_independent() {
        let root = std::env::temp_dir().join(format!("mochy-profiles-{}", uuid::Uuid::new_v4()));
        let first = root.join("first");
        let second = root.join("second");
        std::fs::create_dir_all(&first).unwrap();
        std::fs::create_dir_all(&second).unwrap();
        let mut providers = load_profile(&first);
        assert_eq!(
            providers.iter().filter_map(provider).collect::<Vec<_>>(),
            ["monochrome"]
        );
        assert!(providers
            .iter()
            .all(|m| m.is_builtin() && m.enabled && m.plays_songs() && m.dir.is_none()));
        providers[0].enabled = false;
        modules::save(&first, &providers).unwrap();
        assert!(!load_profile(&first)[0].enabled);
        assert_eq!(load_profile(&first)[0].name, "Monochrome");
        assert!(load_profile(&second).iter().all(|m| m.enabled));
        assert!(!second.join("modules").exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[tokio::test]
    async fn migrate_legacy_profile_without_duplicates() {
        let (dir, mut legacy) = packages();
        let old = legacy
            .iter_mut()
            .find(|m| provider(m) == Some("monochrome"))
            .unwrap();
        old.values
            .insert("streamer".into(), "https://example.org/music".into());
        let song = row(
            old,
            &json!({"trackId":"x:abc","title":"A","artistNames":["Artist"]}),
        )
        .unwrap();
        let mut extra = old.clone();
        let mut retired = old.clone();
        retired.id = "builtin.jiosaavn".into();
        legacy.push(retired);
        extra.id = "web.other".into();
        extra.dir = None;
        legacy.push(extra);
        legacy.push(legacy[0].clone());
        modules::save(&dir, &legacy).unwrap();
        let mut migrated = load_profile(&dir);
        assert_eq!(modules::load(&dir).len(), 2);
        assert_eq!(migrated[1].id, "web.other");
        let (id, found) = super::super::find_module_route(&Client::new(), &migrated, &song, 0)
            .await
            .unwrap();
        assert_eq!(id, "monochrome");
        assert_eq!(found.url, "https://example.org/music/track/x:abc");
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../modules/monochrome.mochyymodule.zip");
        let duplicate = modules::install_file(&dir, &path).unwrap();
        assert!(super::super::install_module(&dir, &mut migrated, duplicate).is_err());
        assert_eq!(migrated.len(), 2);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[tokio::test]
    async fn personal_streamer() {
        let (dir, list) = packages();
        let mut m = list
            .into_iter()
            .find(|m| provider(m) == Some("monochrome"))
            .unwrap();
        m.values
            .insert("streamer".into(), "https://example.org/music".into());
        let song = row(
            &m,
            &json!({"trackId":"x:abc","title":"A","artistNames":["Artist"]}),
        )
        .unwrap();
        let found = resolve(&Client::new(), &m, &song).await.unwrap();
        assert_eq!(found.url, "https://example.org/music/track/x:abc");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
