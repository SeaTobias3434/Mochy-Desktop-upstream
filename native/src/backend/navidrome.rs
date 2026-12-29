use mochy_core::modules::{matches_recording, Found, Track};
use reqwest::{Client, Url};
use std::time::Duration;

struct Server {
    base: Url,
    username: String,
    password: String,
}

impl Server {
    fn configured(prefix: &str) -> Option<Self> {
        let setting = |key: &str| {
            std::env::var(format!("{prefix}_{key}"))
                .ok()
                .filter(|v| !v.is_empty())
        };
        let mut base = Url::parse(&setting("URL")?).ok()?;
        let loopback = matches!(base.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
        if !(base.scheme() == "https" || (loopback && base.scheme() == "http"))
            || !base.username().is_empty()
            || base.password().is_some()
            || base.query().is_some()
            || base.fragment().is_some()
        {
            return None;
        }
        base.path_segments_mut().ok()?.pop_if_empty().push("");
        Some(Self {
            base,
            username: setting("USER")?,
            password: setting("PASSWORD")?,
        })
    }

    fn endpoint(&self, method: &str) -> Option<Url> {
        let mut url = self.base.join(&format!("rest/{method}.view")).ok()?;
        let salt = uuid::Uuid::new_v4().simple().to_string();
        let token = format!("{:x}", md5::compute(format!("{}{salt}", self.password)));
        url.query_pairs_mut().extend_pairs([
            ("u", self.username.as_str()),
            ("s", &salt),
            ("t", &token),
            ("v", "1.16.1"),
            ("c", "Mochy"),
            ("f", "json"),
        ]);
        Some(url)
    }
}

pub(super) async fn resolve(http: &Client, track: &Track, route: &str) -> Option<Found> {
    let primary = Server::configured("MOCHY_NAVIDROME");
    let server = if route == "navidrome-secondary" {
        let backup = Server::configured("MOCHY_NAVIDROME_SECONDARY")?;
        if primary.as_ref().is_some_and(|p| p.base == backup.base) {
            return None;
        }
        backup
    } else {
        primary?
    };
    let mut search = server.endpoint("search3")?;
    search.query_pairs_mut().extend_pairs([
        ("query", track.title.as_str()),
        ("albumCount", "0"),
        ("artistCount", "0"),
        ("songCount", "40"),
    ]);
    let response = http
        .get(search)
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    let data: serde_json::Value = response.json().await.ok()?;
    let songs = data["subsonic-response"]["searchResult3"]["song"].as_array()?;
    let song = songs
        .iter()
        .find(|candidate| matches_recording(track, candidate))?;
    let mut stream = server.endpoint("stream")?;
    stream
        .query_pairs_mut()
        .extend_pairs([("id", song["id"].as_str()?), ("format", "raw")]);
    Some(Found {
        url: stream.into(),
        module: route.to_owned(),
        format: song["suffix"].as_str().unwrap_or_default().to_owned(),
    })
}
