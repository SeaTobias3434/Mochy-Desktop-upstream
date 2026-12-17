#[path = "../src/audio/mod.rs"]
mod audio;
mod diag { pub fn log(s: &str) { eprintln!("{s}"); } }

use audio::{Player, stream::StreamBuffer};
use mochy_core::link::auth;
use serde_json::{json, Value};
use std::{thread, time::{Duration, Instant}};

const KEY: &str = "public-mochy-player-fixture-only";
const DEVICE: &str = "desktop-player-fixture";
const SONG: &str = "b";
const INDEX: i64 = 1;
const TRIALS: usize = 10;

async fn call(client: &reqwest::Client, path: &str, body: Value) -> Result<(u16, Value), String> {
    let url = format!("http://127.0.0.1:47891{path}");
    let body = body.to_string();
    let h = auth::header(DEVICE, KEY, "POST", &url, body.as_bytes(), 0);
    let res = client.post(url).header(auth::HEADER, h).body(body).send().await.map_err(|e| e.to_string())?;
    let status = res.status().as_u16();
    let v = res.json::<Value>().await.map_err(|e| e.to_string())?;
    Ok((status, v))
}
fn checked(rt: &tokio::runtime::Runtime, client: &reqwest::Client, path: &str, body: Value) -> Value {
    let (code, v) = rt.block_on(call(client,path,body)).unwrap();
    assert_eq!(code, 200, "request {path}: {v}");
    v
}
fn position(p: &Player) -> i64 { (p.position() * 1000.0).round() as i64 }
fn wait_play(p: &Player, from_ms: i64) -> i64 {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        assert!(p.error().is_none(), "Desktop decoder: {:?}",p.error());
        let pos = position(p);
        if !p.paused() && !p.buffering() && pos >= from_ms + 60 && pos <= from_ms + 1200 {
            return pos;
        }
        assert!(Instant::now() < deadline, "Desktop not advancing from seek {from_ms}, position {pos}");
        thread::sleep(Duration::from_millis(10));
    }
}
fn stats(label: &str, variant: &str, mut vals: Vec<f64>) {
    vals.sort_by(f64::total_cmp);
    let n = vals.len();
    assert_eq!(n,TRIALS);
    let median = (vals[(n-1)/2] + vals[n/2])/2.0;
    println!("PLAYER_HANDOFF_SUMMARY variant={variant} direction={label} n={n} median_ms={median:.3} p95_ms={:.3} max_ms={:.3} metric=request_to_target_advance_not_acoustic",
        vals[((n as f64 * 0.95).ceil() as usize)-1], vals[n-1]);
}
fn main() {
    let fixture = std::path::PathBuf::from(std::env::args().nth(1).expect("wav fixture"));
    let variant = std::env::args().nth(2).expect("baseline/candidate");
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let client = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(15)).build().unwrap();
    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        if let Ok((200,v)) = rt.block_on(call(&client,"/state",json!({}))) {
            if v["fixture"] == "actual-media3" && v["index"] == INDEX && v["songId"] == SONG {break;}
        }
        assert!(Instant::now() < deadline,"Android fixture not ready");
        thread::sleep(Duration::from_millis(300));
    }
    let before = checked(&rt,&client,"/state",json!({}));
    let (code,_) = rt.block_on(call(&client,"/start",json!({"songId":"wrong","index":INDEX,"position":4000,"cycle":0}))).unwrap();
    assert_eq!(code,409);
    let after = checked(&rt,&client,"/state",json!({}));
    assert_eq!(after["playing"],false);
    assert_eq!(after["position"],before["position"]);
    let mut p = Player::new();
    p.set_output(Some("alsa:pulse".into()));
    p.load(StreamBuffer::from_file(fixture).expect("fixture"),60.0,None);
    wait_play(&p,0);
    p.seek(2.0);
    wait_play(&p,2000);
    let mut forward = Vec::new();
    let mut reverse = Vec::new();
    for i in 0..TRIALS {
        let anchor = Instant::now();
        let before = position(&p);
        let paused = p.pause_for_handoff(anchor+Duration::from_millis(500)).expect("Desktop callback pause");
        let paused = paused as i64;
        assert!(p.paused() && (position(&p)-paused).abs() <= 2 && paused >= before-2);
        let response = checked(&rt,&client,"/start",json!({"songId":SONG,"index":INDEX,"position":paused,"cycle":i}));
        let advance = response["position"].as_i64().unwrap();
        assert_eq!(response["cycle"], i);
        assert_eq!(response["requested"], paused);
        assert_eq!(response["songId"], SONG);
        assert_eq!(response["index"],INDEX);
        assert!(response["playing"].as_bool().unwrap());
        assert!((paused+50..=paused+1200).contains(&advance));
        let ms = anchor.elapsed().as_secs_f64()*1000.0;
        forward.push(ms);
        // Source stability is checked independently, not padded into the timing statistic.
        assert!(p.paused() && (position(&p)-paused).abs() <= 2);
        if i == 0 {
            let (code,_) = rt.block_on(call(&client,"/pause",json!({"expectedSong":SONG,"expectedIndex":INDEX,"handoff":"stale"}))).unwrap();
            assert_eq!(code,409);
            assert_eq!(checked(&rt,&client,"/state",json!({}))["playing"],true);
        }
        let token = format!("cycle-{i}");
        let anchor = Instant::now();
        let response = checked(&rt,&client,"/pause",json!({"expectedSong":SONG,"expectedIndex":INDEX,"handoff":token}));
        assert_eq!(response["handoff"],token);
        assert_eq!(response["songId"],SONG);
        assert_eq!(response["index"],INDEX);
        assert_eq!(response["playing"],false);
        assert_eq!(response["playWhenReady"],false);
        assert_eq!(response["wasPlaying"],true);
        let paused_android = response["position"].as_i64().unwrap();
        assert!(paused_android >= advance-25);
        p.seek(paused_android as f64/1000.0);
        p.set_paused(false);
        let resumed = wait_play(&p,paused_android);
        let ms = anchor.elapsed().as_secs_f64()*1000.0;
        reverse.push(ms);
        let s = checked(&rt,&client,"/state",json!({}));
        assert_eq!(s["playing"],false);
        assert_eq!(s["playWhenReady"],false);
        assert_eq!(s["songId"],SONG);
        assert_eq!(s["index"],INDEX);
        assert_eq!(s["queueSize"],2);
        assert!((s["position"].as_i64().unwrap()-paused_android).abs()<=25);
        println!("PLAYER_HANDOFF_TRIAL variant={variant} cycle={i} desktop_paused_ms={paused} android_advance_ms={advance} android_paused_ms={paused_android} desktop_advance_ms={resumed} forward_ms={:.3} reverse_ms={ms:.3}",forward[i]);
    }
    p.stop();
    let _ = checked(&rt,&client,"/done",json!({}));
    stats("desktop_to_android",&variant,forward);
    stats("android_to_desktop",&variant,reverse);
    println!("PLAYER_HANDOFF_PASS variant={variant} actual Rust CPAL and Android Media3 engines, fixture routes, not full app or acoustic gap");
}
