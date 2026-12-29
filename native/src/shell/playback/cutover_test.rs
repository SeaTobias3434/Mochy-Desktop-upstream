use super::*;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::{Duration, Instant};

#[test]
#[ignore = "requires an isolated profile, GPU and audio output"]
fn exhausted_queue_manual_recovery() {
    use crate::audio::stream::StreamBuffer;
    use crate::backend::StreamMeta;
    let root = std::path::PathBuf::from(std::env::var_os("MOCHY_DATA_DIR").unwrap());
    let phase = std::env::var("MOCHY_QUEUE_PHASE").unwrap_or_default();
    let session_path = root.join("qa-session.json");
    if phase == "restore" {
        assert!(session_path.is_file());
    } else {
        assert!(!root.exists(), "use a fresh profile");
    }
    let wav = std::path::PathBuf::from(std::env::var_os("MOCHY_CUTOVER_WAV").unwrap());
    let gpu = crate::gfx::Gpu::open_headless(&Default::default()).unwrap();
    let text = crate::gfx::TextSystem::new();
    let mut renderer = crate::gfx::Renderer::new(&gpu, &text);
    let mut shell = Shell::new(&gpu, &mut renderer, Arc::new(|| {})).unwrap();
    shell.hidden = true;
    for shuffle in [false, true] {
        if !phase.is_empty() && shuffle != std::env::var_os("MOCHY_SHUFFLE").is_some() {
            continue;
        }
        for repeat in [REPEAT_OFF, REPEAT_ALL] {
            let ids = if shuffle {
                ["c", "a", "b"]
            } else {
                ["a", "b", "c"]
            };
            if phase == "restore" {
                let session =
                    serde_json::from_slice(&std::fs::read(&session_path).unwrap()).unwrap();
                shell.restore_session(Some(session));
                assert!(shell.play.exhausted && !shell.playing());
                assert_eq!(shell.shuffle, shuffle);
            } else {
                shell.queue = ids
                    .iter()
                    .map(|id| {
                        serde_json::from_value(serde_json::json!({
                "id":id,"title":id,"artists":[],"source":"local","duration":2,"thumbnail":""
            })).unwrap()
                    })
                    .collect();
                shell.shuffle = shuffle;
                shell.repeat = repeat;
                shell.play_index(0);
                for id in ids {
                    assert_eq!(shell.play.want_now.as_deref(), Some(id));
                    shell.accept_stream(
                        shell.play.now_request,
                        id.into(),
                        None,
                        Err("offline".into()),
                    );
                }
                assert!(shell.alert.is_some() && shell.play.exhausted);
                let last_request = shell.play.now_request;
                for second in 1..90 {
                    shell.tick_playback(second as f32);
                }
                assert_eq!(last_request, shell.play.now_request);
                assert!(!shell.playing() && shell.play.want_now.is_none());
                if phase == "save" {
                    let session = PlayerSession {
                        queue: shell.queue.clone(),
                        index: shell.index,
                        position: shell.position(),
                        exhausted: shell.play.exhausted,
                        shuffle: shell.shuffle,
                        unshuffled: shell.unshuffled.clone(),
                        title: None,
                    };
                    std::fs::write(&session_path, serde_json::to_vec(&session).unwrap()).unwrap();
                    return;
                }
                shell.alert_action(AlertAction::Dismiss);
            }
            shell.toggle_play();
            assert_eq!(shell.play.want_now.as_deref(), Some(ids[0]));
            let buffer = StreamBuffer::from_file(wav.clone()).unwrap();
            let meta = StreamMeta {
                provider: "Local file".into(),
                codec: "WAV".into(),
                mime: None,
                sample_rate: Some(48000),
                bitrate: None,
                loudness_db: None,
                file_size: Some(buffer.len()),
                media_id: ids[0].into(),
                device: None,
            };
            shell.accept_stream(
                shell.play.now_request,
                ids[0].into(),
                None,
                Ok(Playable {
                    buffer,
                    duration: Some(2.0),
                    loudness_db: None,
                    meta,
                }),
            );
            let start = Instant::now();
            while !shell.player.has_played_samples() || shell.position() < 0.15 {
                assert!(
                    start.elapsed() < Duration::from_secs(10),
                    "audio did not start"
                );
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(!shell.play.exhausted);
            assert_eq!(
                shell
                    .queue
                    .iter()
                    .map(|s| s.id.as_str())
                    .collect::<Vec<_>>(),
                ids
            );
            while shell.index == 0 {
                assert!(
                    start.elapsed() < Duration::from_secs(10),
                    "queue did not advance"
                );
                shell.tick_playback(90.0 + start.elapsed().as_secs_f32());
                std::thread::sleep(Duration::from_millis(10));
            }
            assert_eq!(shell.index, 1);
            assert_eq!(shell.current.as_ref().unwrap().id, ids[1]);
            eprintln!("shuffle={shuffle} repeat={repeat} order={ids:?} resumed");
            if phase == "restore" {
                return;
            }
        }
    }
}

fn request(socket: &TcpStream) -> String {
    socket
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let mut reader = BufReader::new(socket);
    let mut first = String::new();
    reader.read_line(&mut first).unwrap();
    for line in reader.lines() {
        if line.unwrap().is_empty() {
            break;
        }
    }
    first
}

fn provider(id: &'static str, wav: Arc<Vec<u8>>, cut: Option<Arc<AtomicBool>>, song: Option<&SongItem>) -> String {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let stream = format!("{base}/fixture");
    let catalog = id == "monochrome";
    // The secondary fixture must describe the same recording as the primary.
    let title = song.map_or("Cutover fixture", |s| s.title.as_str()).to_owned();
    let artist = song.map_or("Mochy QA", |s| s.artists[0].name.as_str()).to_owned();
    let rate = u32::from_le_bytes(wav[24..28].try_into().unwrap()) as usize;
    std::thread::spawn(move || {
        if !catalog {
            let (mut search, _) = listener.accept().unwrap();
            assert!(request(&search).starts_with("GET /search?"));
            let body = serde_json::json!({"tracks":[{"title":title,"artist":artist,
                "duration":8,"streamURL":stream}]})
            .to_string();
            write!(
                search,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
            drop(search);
        }
        let (mut audio, _) = listener.accept().unwrap();
        assert!(request(&audio).starts_with("GET /fixture "));
        write!(
            audio,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            wav.len()
        )
        .unwrap();
        if let Some(cut) = cut {
            audio.write_all(&wav[..44 + 9 * rate]).unwrap(); // 4.5 seconds of mono PCM
            let until = Instant::now() + Duration::from_secs(30);
            while !cut.load(Ordering::Acquire) && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(5));
            }
            // Dropping the socket with an incomplete HTTP body forces a real transport failure.
            drop(listener);
        } else {
            audio.write_all(&wav).unwrap();
        }
        eprintln!("{id} closed");
    });
    base
}

#[test]
#[ignore = "Run alone with an empty MOCHY_DATA_DIR, a WAV fixture, and a working audio output"]
fn live_midtrack_cutover() {
    let root =
        std::path::PathBuf::from(std::env::var_os("MOCHY_DATA_DIR").expect("isolated profile"));
    assert!(!root.exists(), "use a new temporary profile");
    let path = std::env::var_os("MOCHY_CUTOVER_WAV").expect("authorized PCM WAV");
    let mut wav = std::fs::read(path).unwrap();
    assert_eq!((&wav[0..4], &wav[36..40]), (&b"RIFF"[..], &b"data"[..]));
    let sample_rate = u32::from_le_bytes(wav[24..28].try_into().unwrap());
    assert!(matches!(sample_rate, 48000 | 192000));
    assert_eq!(&wav[20..24], &[1, 0, 1, 0]);
    assert_eq!(&wav[32..36], &[2, 0, 16, 0]);
    let bytes = 8 * sample_rate * 2;
    assert!(wav.len() >= 44 + bytes as usize);
    wav.truncate(44 + bytes as usize);
    wav[4..8].copy_from_slice(&(36 + bytes).to_le_bytes());
    wav[40..44].copy_from_slice(&bytes.to_le_bytes());
    let wav = Arc::new(wav);
    let cut = Arc::new(AtomicBool::new(false));
    let pair = std::env::var("MOCHY_PAIR").unwrap_or_default();
    let real = std::env::var_os("MOCHY_CUTOVER_NAVIDROME").is_some();
    // Use the built-in adapter. A web.monochrome fixture is shadowed by it.
    let catalog = !real;
    let mut live_song = None;
    let (primary, secondary) = if catalog {
        let profile = mochy_core::profiles::base_dir();
        std::fs::create_dir_all(&profile).unwrap();
        let mut modules = crate::backend::test_profile_providers(&profile);
        if std::env::var_os("MOCHY_LIVE_METADATA").is_some() {
            live_song = Some(crate::backend::test_monochrome_song(&modules[0]));
        }
        let m = &mut modules[0];
        let server = provider("monochrome", wav.clone(), Some(cut.clone()), None);
        m.values.insert("test_audio".into(), format!("{server}/fixture"));
        if live_song.is_none() {
            m.values.insert("test_expected_id".into(), "qa-primary".into());
        }
        let base = provider("navidrome", wav.clone(), None, live_song.as_ref());
        modules.push(serde_json::from_value(serde_json::json!({"id":"web.navidrome","base":base,"name":"navidrome","version":"1","description":"","resources":["search","stream"],"enabled":true,"addedAt":0})).unwrap());
        mochy_core::modules::save(&profile, &modules).unwrap();
        ("monochrome", "navidrome")
    } else {
        let upstream = std::env::var("MOCHY_NAVIDROME_URL").unwrap();
        assert_eq!(upstream, "http://127.0.0.1:46531");
        assert_eq!(
            std::env::var("MOCHY_NAVIDROME_SECONDARY_URL").unwrap(),
            "http://127.0.0.1:46532"
        );
        std::env::set_var(
            "MOCHY_NAVIDROME_URL",
            interrupting_relay(cut.clone(), 44 + 9 * 48000),
        );
        ("navidrome", "navidrome-secondary")
    };
    let gpu = crate::gfx::Gpu::open_headless(&Default::default()).unwrap();
    let text = crate::gfx::TextSystem::new();
    let mut renderer = crate::gfx::Renderer::new(&gpu, &text);
    let mut shell = Shell::new(&gpu, &mut renderer, Arc::new(|| {})).unwrap();
    shell.hidden = true;
    shell.repeat = REPEAT_ALL;
    let song: SongItem = serde_json::from_value(serde_json::json!({"id":"mochy-qa-cutover",
        "title":"Cutover fixture","artists":[{"name":"Mochy QA"}],"duration":8,"thumbnail":""}))
    .unwrap();
    let mut song = song;
    if let Some(live) = live_song {
        song = live;
        song.duration = Some(8); // Both servers play the local eight-second tone.
    } else if catalog {
        song.id = "zip.monochrome:qa-primary".into();
        song.source = Some("zip.monochrome".into());
    }
    shell.play_list_local(vec![song.clone()], 0);
    if !pair.is_empty() {
        shell.shuffle = pair.ends_with("shuffle");
        for id in if shell.shuffle { ["3","1","4","2"] } else { ["1","2","3","4"] } {
            let mut entry = song.clone();
            entry.id = id.into();
            shell.queue.push(entry);
        }
    }
    let order = |s: &Shell| s.queue.iter().map(|x| x.id.clone()).collect::<Vec<_>>();
    let before = (shell.index, order(&shell));
    let start = Instant::now();
    let mut closed_at = None;
    let mut resume_at = None;
    loop {
        assert!(
            start.elapsed() < Duration::from_secs(40),
            "cut={closed_at:?} resume={resume_at:?} error={:?} pos={} source={:?}",
            shell.player.error(),
            shell.position(),
            shell.stream_meta
        );
        let replies: Vec<_> = shell.backend.replies().collect();
        for reply in replies {
            if matches!(reply, crate::backend::Reply::Stream { .. }) {
                shell.take_reply(reply);
            }
        }
        shell.tick_playback(start.elapsed().as_secs_f32());
        let pos = shell.position();
        if closed_at.is_none() && pos >= 4.0 && shell.player.has_played_samples() {
            assert_eq!(shell.stream_meta.as_ref().unwrap().provider, primary);
            closed_at = Some(pos);
            cut.store(true, Ordering::Release);
        }
        if let Some(at) = shell.play.recovery_position {
            resume_at = Some(at);
        }
        if shell
            .stream_meta
            .as_ref()
            .is_some_and(|m| m.provider == secondary)
            && shell.player.has_played_samples()
        {
            if let (Some(at), Some((rate, samples))) = (resume_at, shell.player.resumed_pcm()) {
                assert_eq!(rate, sample_rate);
                assert!((4.0..=4.51).contains(&at));
                assert_eq!(shell.current.as_ref().unwrap().id, song.id);
                let frame = (at * f64::from(sample_rate)).round() as usize;
                assert!(samples.len() >= 32);
                let matches = |f: usize| {
                    samples.iter().enumerate().all(|(i, x)| {
                        let n = 44 + (f + i) * 2;
                        let reference = i16::from_le_bytes([wav[n], wav[n + 1]]) as f32 / 32768.0;
                        (reference - x).abs() < 0.00004
                    })
                };
                let actual = (frame - 1..=frame + 1)
                    .find(|&f| matches(f))
                    .expect("resumed PCM must match the original within one sample");
                assert!(samples.iter().any(|x| x.abs() > 0.005));
                assert_eq!(before, (shell.index, order(&shell)));
                println!("{primary} -> {secondary} {before:?}");
                assert!(pos >= at - 0.002);
                println!("socket cut at {:.6}s, recovery clock {:.6}s, first alternate PCM frame {actual} at {:.6}s, {} samples matched; playback advanced to {pos:.6}s", closed_at.unwrap(), at, actual as f64 / f64::from(sample_rate), samples.len());
                shell.stop_playback();
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

// Forward the real HTTP requests and responses unchanged, dropping only the primary connection.
fn interrupting_relay(cut: Arc<AtomicBool>, limit: usize) -> String {
    use std::io::Read;
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let mut buffer = [0; 16384];
        let (mut client, _) = listener.accept().unwrap();
        let mut upstream = TcpStream::connect("127.0.0.1:46531").unwrap();
        let mut read_client = client.try_clone().unwrap();
        let mut write_server = upstream.try_clone().unwrap();
        std::thread::spawn(move || {
            let _ = std::io::copy(&mut read_client, &mut write_server);
        });
        let mut sent = 0;

        while sent < limit {
            let size = (limit - sent).min(buffer.len());
            let n = upstream.read(&mut buffer[..size]).unwrap();
            assert!(n > 0);
            client.write_all(&buffer[..n]).unwrap();
            sent += n;
        }
        let deadline = Instant::now() + Duration::from_secs(25);
        while !cut.load(Ordering::Acquire) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
        }
        client.shutdown(std::net::Shutdown::Both).unwrap();
        eprintln!("Navidrome primary connection closed after {sent} bytes including HTTP headers");
    });
    base
}

#[tokio::test]
#[ignore = "Requires the selected authorized audio or technical sweep and a new PCM output path"]
async fn youtube_authorized_source_probe() {
    let sweep = std::env::var_os("MOCHY_QA_SWEEP").is_some();
    let id = if sweep { "57NPFdV44WI" } else { "aqz-KE-bpKQ" };
    let client = mochy_core::youtube::innertube::InnerTube::new();
    let playable = crate::backend::start_stream(&client, id, false)
        .await
        .unwrap();
    eprintln!("source {:?}", playable.meta);
    let pcm = tokio::task::spawn_blocking(move || crate::audio::reference_pcm(playable.buffer))
        .await
        .unwrap();
    eprintln!("decoded {} frames", pcm.len());
    if sweep {
        assert!((57 * 48000..60 * 48000).contains(&pcm.len()));
    } else {
        assert!(pcm.len() > 500 * 48000);
    }
    let path = std::env::var_os(if sweep { "MOCHY_SWEEP_PCM" } else { "MOCHY_BBB_PCM" }).unwrap();
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .unwrap();
    file.write_all(bytemuck::cast_slice(&pcm)).unwrap();
}
#[test]
#[ignore = "Run alone with temporary Navidrome, matching PCM and a fresh Mochy profile"]
fn navidrome_to_youtube_live() {
    let root = std::path::PathBuf::from(std::env::var_os("MOCHY_DATA_DIR").unwrap());
    assert!(!root.exists());
    assert!(std::env::var_os("MOCHY_NAVIDROME_SECONDARY_URL").is_none());
    assert_eq!(
        std::env::var("MOCHY_NAVIDROME_URL").unwrap(),
        "http://127.0.0.1:46531"
    );
    let sweep = std::env::var_os("MOCHY_QA_SWEEP").is_some();
    let pcm = std::fs::read(std::env::var_os(if sweep { "MOCHY_SWEEP_PCM" } else { "MOCHY_BBB_PCM" }).unwrap()).unwrap();
    let start_second = if sweep { 24 } else { 313 };
    let cut = Arc::new(AtomicBool::new(false));
    std::env::set_var(
        "MOCHY_NAVIDROME_URL",
        interrupting_relay(cut.clone(), (start_second + 5) * 96000),
    );
    let gpu = crate::gfx::Gpu::open_headless(&Default::default()).unwrap();
    let text = crate::gfx::TextSystem::new();
    let mut renderer = crate::gfx::Renderer::new(&gpu, &text);
    let mut shell = Shell::new(&gpu, &mut renderer, Arc::new(|| {})).unwrap();
    shell.hidden = true;
    shell.repeat = REPEAT_ALL;
    let song: SongItem = serde_json::from_value(if sweep {
        serde_json::json!({"id":"57NPFdV44WI","title":"100 Hertz to 300 Hertz Frequency Sweep",
            "artists":[{"name":"Bunker Analog"}],"duration":58,"thumbnail":""})
    } else {
        serde_json::json!({"id":"aqz-KE-bpKQ","title":"Big Buck Bunny",
            "artists":[{"name":"Blender Foundation"}],"duration":634,"thumbnail":""})
    }).unwrap();
    shell.play_list_local(vec![song.clone()], 0);
    shell.play.seek_on_load = Some((song.id.clone(), start_second as f64));
    let start = Instant::now();
    let mut at = None;
    let mut cut_time = None;
    let mut last_advance = Instant::now();
    let mut last_position = 0.0;
    let mut measured = false;
    loop {
        assert!(
            start.elapsed().as_secs() < 65,
            "timeout pos={} meta={:?} error={:?}",
            shell.position(),
            shell.stream_meta,
            shell.player.error()
        );
        let replies: Vec<_> = shell.backend.replies().collect();
        for reply in replies {
            if let crate::backend::Reply::Stream { result, .. } = &reply {
                eprintln!("resolved {:?}", result.as_ref().map(|p| &p.meta));
                shell.take_reply(reply);
            }
        }
        if let Some(error) = shell.player.error() {
            if shell.player.has_song() {
                eprintln!("failure {error} pos={}", shell.position());
            }
        }
        shell.tick_playback(start.elapsed().as_secs_f32());
        if at.is_none() && shell.position() > last_position {
            last_position = shell.position();
            last_advance = Instant::now();
        }
        if cut_time.is_none() && shell.position() >= start_second as f64 + 4.3 && shell.player.has_played_samples() {
            assert_eq!(shell.stream_meta.as_ref().unwrap().provider, "navidrome");
            eprintln!("cut at {}", shell.position());
            cut_time = Some(Instant::now());
            cut.store(true, Ordering::Release);
        }
        if cut_time.is_some() && at.is_none() {
            at = shell.play.recovery_position;
        }
        if let Some(position) = at {
            if !measured && shell.player.has_played_samples() && shell.position() > position {
                println!("playhead interruption {:?}", last_advance.elapsed());
                measured = true;
            }
            if shell
                .stream_meta
                .as_ref()
                .is_some_and(|m| m.provider == "YouTube Music")
                && shell.player.has_played_samples()
                && shell.position() > position + 0.55
            {
                let (rate, samples) = shell.player.resumed_pcm().unwrap();
                assert_eq!(samples.len(), rate as usize / 2);
                // Compare the same half-second on the 48 kHz reference clock.
                let reference_clock: Vec<f64> = (0..24000)
                    .map(|i| {
                        let pos = i as f64 * f64::from(rate) / 48000.0;
                        let left = pos as usize;
                        let right = (left + 1).min(samples.len() - 1);
                        let a = f64::from(samples[left]);
                        a + (f64::from(samples[right]) - a) * pos.fract()
                    })
                    .collect();
                assert_eq!(shell.current.as_ref().unwrap().id, song.id);
                let frame = (position * 48000.0).round() as usize;
                let score = |offset: usize| {
                    let (mut dot, mut xx, mut yy) = (0.0f64, 0.0f64, 0.0f64);
                    for i in (4800..24000).step_by(17) {
                        let byte = (offset + i) * 2;
                        let x = reference_clock[i];
                        let y = i16::from_le_bytes([pcm[byte], pcm[byte + 1]]) as f64;
                        dot += x * y;
                        xx += x * x;
                        yy += y * y;
                    }
                    dot / (xx * yy).sqrt().max(1e-12)
                };
                let (best, corr) = (frame - 24000..=frame + 24000)
                    .map(|n| (n, score(n)))
                    .max_by(|a, b| a.1.total_cmp(&b.1))
                    .unwrap();
                println!("clock={position:.6} audio={:.6} delta_ms={:.3} correlation={corr:.6} advanced={} elapsed_since_cut={:?}",best as f64/48000.0,(best as f64-frame as f64)/48.0,shell.position(),cut_time.unwrap().elapsed());
                shell.stop_playback();
                assert!(corr > 0.95 && best.abs_diff(frame) <= 48);
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}
