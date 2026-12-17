use mochy_core::link::{auth, http::{Handler, Response, Server}};
use std::{sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}}, time::{Duration, Instant}};
use serde_json::{json, Value};

// These are deliberately public test fixtures, not real device credentials.
const KEY: &str = "public-mochy-wire-test-fixture-only";
const DESKTOP: &str = "desktop-fixture";
const ANDROID: &str = "android-fixture";
const AUDIO: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
const DESKTOP_PORT: u16 = 47889;
const ANDROID_PORT: u16 = 47890;

fn elapsed_stats(mut samples: Vec<f64>) {
    samples.sort_by(f64::total_cmp);
    let n = samples.len();
    let median = (samples[(n - 1) / 2] + samples[n / 2]) / 2.0;
    println!("WIRE_DESKTOP_TO_ANDROID n={n} median_ms={median:.3} p95_ms={:.3} max_ms={:.3}",
        samples[((n as f64 * 0.95).ceil() as usize) - 1], samples[n - 1]);
}

#[tokio::main]
async fn main() {
    let path = std::env::temp_dir().join(format!("mochy-wire-{}.bin", uuid::Uuid::new_v4()));
    std::fs::write(&path, AUDIO).unwrap();
    let finish = Arc::new(AtomicBool::new(false));
    let handler: Handler = {
        let path = path.clone();
        let finish = finish.clone();
        let verifier = Arc::new(Mutex::new(auth::Verifier::default()));
        Arc::new(move |req| {
            let path = path.clone();
            let finish = finish.clone();
            let verdict = verifier.lock().unwrap().verify(&req, |id| (id == ANDROID).then(|| KEY.to_string()));
            Box::pin(async move {
                if verdict.is_err() { return Response::status(401, "fixture refused"); }
                match req.path.as_str() {
                    "/state" => Response::json(&req.json()),
                    "/file/probe" => Response::ranged_file(req.header("range"), path, AUDIO.len() as u64, "application/octet-stream"),
                    "/finish" => { finish.store(true, Ordering::SeqCst); Response::ok() },
                    _ => Response::status(404, "fixture missing"),
                }
            })
        })
    };
    let server = Server::start(DESKTOP_PORT, handler).await.unwrap();
    assert_eq!(server.port, DESKTOP_PORT);
    println!("WIRE_DESKTOP_SERVER_READY port={}", server.port);
    let client = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(4)).build().unwrap();
    let base = format!("http://127.0.0.1:{ANDROID_PORT}");
    let state_url = format!("{base}/state?fixture=wire");
    let body = json!({"songId":"fixture","index":2,"position":12500,"playing":false,"shuffle":true,"repeat":1}).to_string();
    // Android instrumentation starts its own actual LinkHttpServer on the forwarded port.
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        let h = auth::header(DESKTOP, KEY, "POST", &state_url, body.as_bytes(), 0);
        if let Ok(res) = client.post(&state_url).header(auth::HEADER, h).body(body.clone()).send().await {
            if res.status().is_success() { break; }
        }
        assert!(Instant::now() < deadline, "Android fixture server did not become available");
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    let expected: Value = serde_json::from_str(&body).unwrap();
    let mut samples = Vec::new();
    for _ in 0..20 {
        let h = auth::header(DESKTOP, KEY, "POST", &state_url, body.as_bytes(), 0);
        let t = Instant::now();
        let res = client.post(&state_url).header(auth::HEADER, h).body(body.clone()).send().await.unwrap().error_for_status().unwrap();
        assert_eq!(res.json::<Value>().await.unwrap(), expected);
        samples.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    elapsed_stats(samples);
    let h = auth::header(DESKTOP, KEY, "POST", &state_url, body.as_bytes(), 0);
    assert_eq!(client.post(&state_url).header(auth::HEADER, h.as_str()).body(body.clone()).send().await.unwrap().status().as_u16(), 200);
    assert_eq!(client.post(&state_url).header(auth::HEADER, h.as_str()).body(body.clone()).send().await.unwrap().status().as_u16(), 401);
    let h = auth::header(DESKTOP, KEY, "POST", &state_url, body.as_bytes(), 0);
    assert_eq!(client.post(&state_url).header(auth::HEADER, h).body("{}").send().await.unwrap().status().as_u16(), 401);
    let expires = chrono::Utc::now().timestamp_millis() + 60_000;
    let q = auth::signed_query(DESKTOP, KEY, "/file/probe", expires);
    let url = format!("{base}/file/probe?{q}");
    let res = client.get(&url).header("Range", "bytes=5-12").send().await.unwrap();
    assert_eq!(res.status().as_u16(), 206);
    assert_eq!(res.headers()["content-range"], format!("bytes 5-12/{}", AUDIO.len()).as_str());
    assert_eq!(res.bytes().await.unwrap().as_ref(), &AUDIO[5..=12]);
    let res = client.get(&url).header("Range", "bytes=36-").send().await.unwrap();
    assert_eq!(res.status().as_u16(), 416);
    assert_eq!(res.headers()["content-range"], "bytes */36");
    let done_url = format!("{base}/done");
    let h = auth::header(DESKTOP, KEY, "POST", &done_url, &[], 0);
    assert_eq!(client.post(&done_url).header(auth::HEADER, h).send().await.unwrap().status().as_u16(), 200);
    let deadline = Instant::now() + Duration::from_secs(90);
    while !finish.load(Ordering::SeqCst) {
        assert!(Instant::now() < deadline, "Android did not finish the reverse-direction tests");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    tokio::time::sleep(Duration::from_millis(250)).await; // let the finish response drain
    drop(server);
    let _ = std::fs::remove_file(path);
    println!("WIRE_DESKTOP_PASS authenticated fixture state, replay/tamper refusal and ranged bytes; not playback transfer");
}
