#!/usr/bin/env bash
set -euo pipefail
git apply --check .github/workflows/desktop-latency.patch
git apply .github/workflows/desktop-latency.patch

# Diagnostics in the ephemeral CI checkout only; no shipped code is modified.
cat >> native/src/audio/mod.rs <<'RUST_DIAG'

pub fn probe_decoder(source: Arc<StreamBuffer>) {
    let shared=Arc::new(Shared::default());
    let (tx,rx)=mpsc::channel();
    let (producer,mut consumer)=rtrb::RingBuffer::<f32>::new(48000*2);
    let worker_shared=shared.clone();
    std::thread::spawn(move || decode::run(rx, producer, worker_shared, 48000, 2));
    tx.send(Command::Load {buffer:source,gain:1.0,duration:25.0}).unwrap();
    let start=Instant::now();
    let mut got=0usize;
    let mut peak=0.0f32;
    while got<9600 && start.elapsed()<Duration::from_secs(4) {
        if shared.flush.swap(false,Ordering::AcqRel) {
            let n=consumer.slots();
            if let Ok(chunk)=consumer.read_chunk(n) {chunk.commit_all();}
        }
        let n=consumer.slots().min(9600-got);
        if n>0 {
            let chunk=consumer.read_chunk(n).unwrap();
            let (a,b)=chunk.as_slices();
            for x in a.iter().chain(b.iter()) {peak=peak.max(x.abs());}
            chunk.commit_all();
            got+=n;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    eprintln!("DECODER_PROBE samples={got} peak={peak} decoded_all={} error={:?}",shared.decoded_all.load(Ordering::Acquire),shared.error.lock().ok());
    assert!(got>=9600 && peak>0.1,"decoder ring did not produce non-silent samples");
    drop(tx);
}
impl Player {
    pub fn probe_beats(&self) -> u64 { self.shared.beats.load(Ordering::Relaxed) }
    pub fn probe_state(&self) -> String {
        format!("beats={} played={} flush={} paused={} decoded_all={} ended={} lost={}",
          self.shared.beats.load(Ordering::Relaxed),self.shared.played.load(Ordering::Relaxed),
          self.shared.flush.load(Ordering::Relaxed),self.shared.paused.load(Ordering::Relaxed),
          self.shared.decoded_all.load(Ordering::Relaxed),self.shared.ended.load(Ordering::Relaxed),
          self.shared.lost.load(Ordering::Relaxed))
    }
}
RUST_DIAG
mkdir -p audio-lab/src
cat > audio-lab/Cargo.toml <<'TOML'
[package]
name = "mochy-audio-probe"
version = "0.1.0"
edition = "2021"
[dependencies]
symphonia = { version = "0.6", default-features = false, features = ["aac", "alac", "isomp4", "flac", "mp3", "ogg", "vorbis", "mkv", "wav", "pcm", "aiff"] }
symphonia-opus = "0.1.3"
cpal = "0.18"
rtrb = "0.4"
rubato = "5"
TOML
cat > audio-lab/src/main.rs <<'RUST'
#[path = "../../native/src/audio/mod.rs"]
mod audio;
mod diag { pub fn log(s: &str) { eprintln!("{s}"); } }
use audio::{Player, stream::StreamBuffer};
use std::{io::Read, process::{Command, Stdio}, sync::{Arc,atomic::{AtomicU64, Ordering}},thread,time::{Duration,Instant}};
fn wait_until(label: &str, ms: u64, mut check: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_millis(ms);
    while !check() { assert!(Instant::now() < until, "{label}"); thread::sleep(Duration::from_millis(5)); }
}
// Linux-only process metrics for this CI probe; not product code and not whole-system CPU.
fn cpu_ticks() -> u64 {
    let stat=std::fs::read_to_string("/proc/self/stat").unwrap();
    let fields: Vec<_>=stat.rsplit_once(')').unwrap().1.split_whitespace().collect();
    fields[11].parse::<u64>().unwrap()+fields[12].parse::<u64>().unwrap()
}
fn rss_kb() -> u64 {
    std::fs::read_to_string("/proc/self/status").unwrap().lines()
        .find(|l| l.starts_with("VmRSS:")).unwrap().split_whitespace().nth(1).unwrap().parse().unwrap()
}
fn main() {
    let source = std::path::PathBuf::from(std::env::args().nth(1).expect("WAV path"));
    audio::probe_decoder(StreamBuffer::from_file(source.clone()).expect("fixture"));
    // Observe actual PCM from the virtual output monitor, not decoder state alone.
    let mut capture = Command::new("parec").args(["--device=mochy_lab.monitor","--rate=48000","--channels=2","--format=s16le","--latency-msec=20"]).stdout(Stdio::piped()).spawn().expect("parec");
    let mut pcm = capture.stdout.take().unwrap();
    let loud = Arc::new(AtomicU64::new(0));
    let quiet = Arc::new(AtomicU64::new(0));
    let quiet_streak_max = Arc::new(AtomicU64::new(0));
    let (l,q,maxq)=(loud.clone(),quiet.clone(),quiet_streak_max.clone());
    let reader = thread::spawn(move ||{
        let mut buf=[0u8;1920]; // 10ms stereo 48kHz
        let mut streak=0;
        while pcm.read_exact(&mut buf).is_ok() {
            let peak=buf.chunks_exact(2).map(|b| i16::from_le_bytes([b[0],b[1]]).unsigned_abs()).max().unwrap_or(0);
            if peak>1000 {l.fetch_add(1,Ordering::Relaxed);}
            if peak<50 {
                q.fetch_add(1,Ordering::Relaxed);
                streak+=1;
                maxq.fetch_max(streak,Ordering::Relaxed);
            } else {streak=0;}
        }
    });
    let mut p=Player::new();
    if let Ok(device)=std::env::var("PROBE_DEVICE") {p.set_output(Some(device));}
    p.load(StreamBuffer::from_file(source.clone()).expect("WAV"), 25.0, None);
    eprintln!("CPAL devices: {:?}", audio::output_devices());
    let startup=Instant::now();
    while p.position()<=0.1 {
        if let Some(e)=p.error() { panic!("decoder error: {e}"); }
        if startup.elapsed()>Duration::from_secs(12) {
            panic!("decoder never played audio; stalled={} stats={:?} buffering={} {}",p.output_stalled(),p.stats(),p.buffering(),p.probe_state());
        }
        // Avoid automatic default-device switching during this explicit device test.
        if std::env::var("PROBE_DEVICE").is_err() { p.keep_output_alive(); }
        thread::sleep(Duration::from_millis(20));
    }
    eprintln!("Audio started: {:?}",p.stats());
    wait_until("monitor never received non-silent PCM", 5000, || loud.load(Ordering::Relaxed)>2);
    let mut ack_ms=Vec::new();
    let mut position_advance=Vec::new();
    for i in 0..20 {
        let before=p.position();
        let loud_before=loud.load(Ordering::Relaxed);
        p.set_paused(false);
        wait_until("resume never advanced", 2000, || p.position()>before+0.07);
        wait_until("resume never reached monitor", 2000, || loud.load(Ordering::Relaxed)>loud_before+2);
        let before=p.position();
        let start=Instant::now();
        let pos=p.pause_for_handoff(start+Duration::from_millis(500)).expect("callback did not confirm within deadline");
        let delay=start.elapsed().as_secs_f64()*1000.0;
        let after=p.position();
        assert!(p.paused());
        assert!((pos as f64-after*1000.0).abs()<=1.0);
        assert!(after>=before);
        let q0=quiet.load(Ordering::Relaxed);
        wait_until("monitor did not reach silence", 3000, || quiet.load(Ordering::Relaxed)>q0+2);
        thread::sleep(Duration::from_millis(100));
        assert!((p.position()-after).abs()<0.001,"paused playhead drifted");
        let l0=loud.load(Ordering::Relaxed);
        thread::sleep(Duration::from_millis(100));
        assert_eq!(loud.load(Ordering::Relaxed),l0,"monitor emitted audio after settling");
        let repeated=p.pause_for_handoff(Instant::now()+Duration::from_millis(500)).expect("already-paused ack");
        assert_eq!(pos,repeated);
        assert_eq!(p.pause_for_handoff(Instant::now()-Duration::from_millis(1)),None);
        println!("AUDIO_PROBE trial={i} ack_ms={delay:.3} playhead_ms={pos} advance_ms={:.3}",(after-before)*1000.0);
        ack_ms.push(delay); position_advance.push((after-before)*1000.0);
    }
    // Ordinary pause/resume and seek checks, distinct from the handoff ACK.
    p.set_paused(false);
    let before=p.position();
    wait_until("ordinary resume never advanced", 2000, || p.position()>before+0.05);
    p.set_paused(true);
    thread::sleep(Duration::from_millis(100));
    let paused_at=p.position();
    thread::sleep(Duration::from_millis(100));
    assert!((p.position()-paused_at).abs()<0.001,"ordinary pause drifted");
    p.seek(4.0);
    p.set_paused(false);
    wait_until("seek did not resume at target", 4000, || p.position()>4.05 && p.position()<5.0);
    println!("REGRESSION_PASS ordinary pause/resume and seek");
    // Print the pause benchmark independently of subsequent extended checks.
    ack_ms.sort_by(f64::total_cmp);position_advance.sort_by(f64::total_cmp);
    println!("AUDIO_PROBE_RESULT variant={} n=20 ack_median_ms={:.3} ack_p95_ms={:.3} ack_max_ms={:.3} playhead_advance_p95_ms={:.3}; actual Desktop decoder and virtual PCM, not Android transfer", std::env::var("RUN_LABEL").unwrap_or_default(), (ack_ms[9]+ack_ms[10])/2.0, ack_ms[18], ack_ms[19], position_advance[18]);

    // Measure steady playback after settling, so pause/seek silences aren't counted.
    thread::sleep(Duration::from_millis(350));
    let tick_hz=String::from_utf8(Command::new("getconf").arg("CLK_TCK").output().unwrap().stdout).unwrap()
        .trim().parse::<f64>().unwrap();
    let cpu0=cpu_ticks(); let rss0=rss_kb(); let beat0=p.probe_beats();
    let loud0=loud.load(Ordering::Relaxed); let quiet0=quiet.load(Ordering::Relaxed);
    quiet_streak_max.store(0,Ordering::Relaxed);
    let pos0=p.position(); let t0=Instant::now(); let mut buffering_samples=0;
    while t0.elapsed()<Duration::from_secs(5) {
        if p.buffering() {buffering_samples+=1;}
        assert!(p.error().is_none(),"unexpected sustained-playback decoder error");
        thread::sleep(Duration::from_millis(25));
    }
    let wall=t0.elapsed().as_secs_f64(); let advanced=p.position()-pos0;
    let loud_delta=loud.load(Ordering::Relaxed)-loud0;
    let quiet_delta=quiet.load(Ordering::Relaxed)-quiet0;
    let quiet_max=quiet_streak_max.load(Ordering::Relaxed);
    let cpu_pct=(cpu_ticks()-cpu0) as f64/tick_hz/wall*100.0;
    println!("PCM_STEADY variant={} wall_ms={:.1} advanced_ms={:.1} callbacks={} loud_blocks={} quiet_blocks={} longest_quiet_ms={} buffering_samples={} process_cpu_pct={:.2} rss_start_kb={} rss_end_kb={}",
       std::env::var("RUN_LABEL").unwrap_or_default(),wall*1000.0,advanced*1000.0,p.probe_beats()-beat0,
       loud_delta,quiet_delta,quiet_max*10,buffering_samples,cpu_pct,rss0,rss_kb());
    assert!(advanced>=wall*0.90 && advanced<=wall*1.10,"virtual playhead advance outside 10% wall-clock");
    assert!(loud_delta as f64>=wall*90.0,"insufficient non-silent PCM blocks");
    assert!(quiet_max<=10,"unexpected PCM silence exceeded 100ms");
    println!("REGRESSION_PASS sustained PCM continuity");

    // Force a real next-track transition from a short fixture and verify the new playhead.
    p.load(StreamBuffer::from_file("/tmp/mochy-probe-short.wav".into()).expect("short WAV"),2.0,None);
    p.queue_next(StreamBuffer::from_file(source.clone()).expect("queued WAV"),25.0,None);
    wait_until("queued track did not advance",8000,|| p.take_switched());
    wait_until("new track position did not advance",2000,|| p.position()>0.05 && p.position()<2.0);
    println!("REGRESSION_PASS real queue transition");

    // Unsupported content must report an error and a subsequent valid load must recover.
    p.load(StreamBuffer::from_file("/tmp/mochy-probe-invalid.wav".into()).expect("invalid fixture"),1.0,None);
    wait_until("malformed audio did not report error",5000,||p.error().is_some());
    let recovery_loud=loud.load(Ordering::Relaxed);
    p.load(StreamBuffer::from_file(source).expect("valid WAV"),25.0,None);
    wait_until("did not recover after invalid audio",5000,||p.error().is_none() && p.position()>0.1 && loud.load(Ordering::Relaxed)>recovery_loud+10);
    println!("REGRESSION_PASS malformed audio error and recovery");
    p.stop();
    let _=capture.kill(); let _=capture.wait(); let _=reader.join();
}
RUST
python3 - <<'PY'
import wave,math,struct
for filename,seconds,hz in [('mochy-probe.wav',25,440),('mochy-probe-short.wav',2,660)]:
    with wave.open('/tmp/'+filename,'wb') as w:
        w.setnchannels(2); w.setsampwidth(2); w.setframerate(48000)
        w.writeframes(b''.join(struct.pack('<hh',s,s) for i in range(seconds*48000) for s in [int(12000*math.sin(2*math.pi*hz*i/48000))]))
with open('/tmp/mochy-probe-invalid.wav','wb') as f:
    f.write(b'Mochy regression invalid audio fixture' * 50)
PY
pulseaudio --start --exit-idle-time=-1
pactl load-module module-null-sink sink_name=mochy_lab rate=48000 channels=2
pactl set-default-sink mochy_lab
pactl set-default-source mochy_lab.monitor
cat > "$HOME/.asoundrc" <<'ALSA'
pcm.!default {
    type plug
    slave.pcm "pulse"
    hint { show on description "Mochy PulseAudio virtual playback" }
}
ctl.!default { type pulse }
ALSA
export PULSE_SINK=mochy_lab
export PULSE_SOURCE=mochy_lab.monitor
export PULSE_LATENCY_MSEC=20
pactl list short sinks
# Preflight the API the Rust audio backend uses.
aplay -L
aplay -D default -d 1 /tmp/mochy-probe.wav
# Compare unchanged ACK and candidate on the same explicit virtual device.
# Fixed callback size applies only inside this CI experiment.
cp native/src/audio/output.rs /tmp/mochy-output-baseline.rs
cp native/src/audio/mod.rs /tmp/mochy-mod-baseline.rs
required_failed=0
for variant in baseline candidate; do
    for frames in 480 240 120; do
        cp /tmp/mochy-output-baseline.rs native/src/audio/output.rs
        cp /tmp/mochy-mod-baseline.rs native/src/audio/mod.rs
        if [ "$variant" = candidate ]; then
            git apply --check .github/workflows/same-callback-ack.patch
            git apply .github/workflows/same-callback-ack.patch
        fi
        PROBE_FRAMES="$frames" python3 - <<'PYBUF'
from pathlib import Path
import os
p=Path("native/src/audio/output.rs")
s=p.read_text()
old = ".build_output_stream::<f32, _, _>(supported.config(), callback, errors, None)"
new = ".build_output_stream::<f32, _, _>({ let mut c = supported.config(); c.buffer_size = cpal::BufferSize::Fixed(" + os.environ["PROBE_FRAMES"] + "); c }, callback, errors, None)"
assert old in s
s=s.replace(old,new,1)
p.write_text(s)
PYBUF
        label="${variant}_${frames}"
        echo "MATRIX_BEGIN $label"
        if RUN_LABEL="$label" PROBE_DEVICE=alsa:pulse timeout 90s cargo run --manifest-path audio-lab/Cargo.toml -- /tmp/mochy-probe.wav 2>&1 | tee "/tmp/$label.log"; then
            echo "MATRIX_PASS $label"
        else
            echo "MATRIX_FAIL $label"
            if [ "$frames" = 480 ]; then required_failed=1; fi
        fi
        pkill -x parec || true
    done
done
grep -h 'AUDIO_PROBE_RESULT\|REGRESSION_PASS\|PCM_STEADY' /tmp/{baseline,candidate}_{480,240,120}.log || true
exit "$required_failed"
