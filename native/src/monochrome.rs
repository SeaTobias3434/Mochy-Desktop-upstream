//! Conductor authentication is confined to the installed Monochrome adapter.
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
#[cfg(windows)]
mod vault;
#[cfg(windows)]
mod window;

#[cfg(windows)]
pub fn helper() -> i32 {
    if window::run().is_ok() {
        0
    } else {
        1
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Session {
    session: String,
    expires: u64,
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
impl Session {
    fn live(&self, time: u64) -> bool {
        !self.session.trim().is_empty() && self.expires > time
    }
}
#[derive(Default)]
struct State {
    session: Option<Session>,
    busy: bool,
    generation: u64,
    notice: Option<&'static str>,
}
static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| {
    #[cfg(windows)]
    let session = vault::read();
    #[cfg(not(windows))]
    let session = None;
    Mutex::new(State {
        session,
        ..Default::default()
    })
});
static GATE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub fn status() -> (&'static str, bool, bool) {
    let s = STATE.lock().unwrap();
    let live = s.session.as_ref().is_some_and(|v| v.live(now()));
    let label = if s.busy {
        "Verificación en curso…"
    } else if let Some(msg) = s.notice {
        msg
    } else if live {
        "Sesión activa"
    } else if s.session.is_some() {
        "Sesión caducada"
    } else {
        "Sin sesión"
    };
    (label, live, s.busy)
}
pub fn cancel(logout: bool) {
    let mut s = STATE.lock().unwrap();
    s.generation += 1;
    s.notice = None;
    if logout {
        s.session = None;
        #[cfg(windows)]
        if !vault::clear() {
            s.notice = Some("No se pudo borrar la credencial de Windows.");
        }
    }
}

#[cfg(windows)]
fn interactive(generation: u64) -> Option<String> {
    use std::{
        io::Write,
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };
    let mut child = Command::new(std::env::current_exe().ok()?)
        .arg("--monochrome-check")
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    child.stdin.take()?.write_all(b"verify\n").ok()?;
    let deadline = std::time::Instant::now() + Duration::from_secs(195);
    while child.try_wait().ok()?.is_none() {
        if STATE.lock().unwrap().generation != generation || std::time::Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(150));
    }
    let result = child.wait_with_output().ok()?;
    let token = String::from_utf8(result.stdout).ok()?;
    (result.status.success() && window::valid(&token)).then_some(token)
}
fn client() -> Option<Client> {
    Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(12))
        .user_agent("Mochy-Desktop")
        .build()
        .ok()
}
#[cfg(windows)]
async fn exchange(generation: u64) -> Option<Session> {
    let token = tokio::task::spawn_blocking(move || interactive(generation))
        .await
        .ok()??;
    if STATE.lock().unwrap().generation != generation {
        return None;
    }
    let data = client()?
        .post("https://conductor.monochrome.st/session")
        .json(&serde_json::json!({"token":token}))
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json::<Value>()
        .await
        .ok()?;
    let session = data["session"].as_str()?.to_owned();
    let expires = data["expires"]
        .as_u64()
        .or_else(|| data["expires"].as_str()?.parse().ok())
        .unwrap_or_else(|| now() + 2400);
    let s = Session { session, expires };
    s.live(now()).then_some(s)
}
#[cfg(not(windows))]
async fn exchange(_generation: u64) -> Option<Session> {
    None
}

async fn acquire(force: bool, interactive: bool, rejected: Option<&str>) -> Option<Session> {
    let requested = STATE.lock().unwrap().generation;
    // Share the result of a pending check. A background fallback must not wait for a dialog.
    let _guard = match GATE.try_lock() {
        Ok(guard) => guard,
        Err(_) if !interactive => return None,
        Err(_) => {
            let _pending = GATE.lock().await;
            let s = STATE.lock().unwrap();
            return s
                .session
                .as_ref()
                .filter(|v| {
                    requested == s.generation
                        && v.live(now())
                        && rejected != Some(v.session.as_str())
                })
                .cloned();
        }
    };
    let generation = {
        let mut s = STATE.lock().unwrap();
        if requested != s.generation {
            return None;
        }
        if let Some(old) = s.session.as_ref() {
            if rejected == Some(old.session.as_str()) {
                s.session = None;
                #[cfg(windows)]
                let _ = vault::clear();
            } else if !force && old.live(now()) {
                return Some(old.clone());
            }
        }
        if !interactive {
            return None;
        }
        s.busy = true;
        s.generation
    };
    let fresh = exchange(generation).await;
    let mut s = STATE.lock().unwrap();
    s.busy = false;
    if generation != s.generation {
        return None;
    }
    if let Some(value) = fresh.as_ref() {
        s.notice = None;
        #[cfg(windows)]
        if !vault::write(value) {
            s.notice = Some("Sesión activa solo hasta cerrar Mochy.");
        }
        s.session = fresh.clone();
    } else {
        s.notice = Some("Verificación cancelada o fallida. Vuelve a intentarlo.");
    }
    fresh
}
pub async fn verify() -> bool {
    acquire(true, true, None).await.is_some()
}

pub async fn play(url: Url, interactive: bool) -> Option<Value> {
    if url.origin().ascii_serialization() != "https://conductor.monochrome.st"
        || !url.path().starts_with("/v2/play/")
    {
        return None;
    }
    let http = client()?;
    let mut held = acquire(false, interactive, None).await?;
    for attempt in 0..2 {
        let response = http
            .get(url.clone())
            .query(&[("q", "lossless"), ("s", held.session.as_str())])
            .send()
            .await
            .ok()?;
        if response.status() != 401 {
            return response.error_for_status().ok()?.json().await.ok();
        }
        held = acquire(false, interactive && attempt == 0, Some(&held.session)).await?;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn expiry_and_missing_session() {
        let mut session = Session {
            session: "test".into(),
            expires: 123,
        };
        assert!(session.live(122));
        assert!(!session.live(123));
        session.session.clear();
        assert!(!session.live(122));
    }
    #[tokio::test]
    async fn disallow_other_origins() {
        for url in [
            "https://example.org/v2/play/abc",
            "http://conductor.monochrome.st/v2/play/abc",
            "https://conductor.monochrome.st/search",
        ] {
            assert!(play(Url::parse(url).unwrap(), true).await.is_none());
        }
    }
    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "Uses a unique temporary entry in Windows Credential Manager"]
    async fn saved_session_and_unauthorized_response() {
        let session = Session {
            session: "local-test-value".into(),
            expires: now() + 600,
        };
        assert!(vault::write(&session));
        let saved = vault::read().unwrap();
        assert_eq!(saved.session, session.session);
        STATE.lock().unwrap().session = Some(saved);
        assert!(acquire(false, false, None).await.is_some());
        assert!(acquire(false, false, Some("stale")).await.is_some());
        assert!(acquire(false, false, Some(&session.session))
            .await
            .is_none());
        assert!(vault::read().is_none());
        assert!(!status().1);
        assert!(vault::clear());
    }
}
