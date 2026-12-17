#!/usr/bin/env bash
set -euo pipefail
if [[ "${1:-}" == build ]]; then
git apply --check .github/workflows/desktop-latency.patch
git apply .github/workflows/desktop-latency.patch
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
use std::{io::Read,process::{Command,Stdio},sync::{Arc,atomic::{AtomicU64,Ordering}},thread,time::{Duration,Instant}};
fn main() {
    let path=std::path::PathBuf::from("/tmp/mochy-pcm-diag.wav");
    audio::probe_decoder(StreamBuffer::from_file(path.clone()).expect("fixture"));
    let mut cap=Command::new("parec").args(["--device=mochy_lab.monitor","--rate=48000","--channels=2","--format=s16le","--latency-msec=20"]).stdout(Stdio::piped()).spawn().expect("parec");
    let mut pcm=cap.stdout.take().unwrap();
    let loud=Arc::new(AtomicU64::new(0));
    let count=loud.clone();
    let reader=thread::spawn(move || {
        let mut buf=[0u8;1920];
        while pcm.read_exact(&mut buf).is_ok() {
            let peak=buf.chunks_exact(2).map(|b|i16::from_le_bytes([b[0],b[1]]).unsigned_abs()).max().unwrap_or(0);
            if peak>1000 {count.fetch_add(1,Ordering::Relaxed);}
        }
    });
    let mut p=Player::new();
    p.set_output(Some("alsa:pulse".into()));
    let start=Instant::now();
    p.load(StreamBuffer::from_file(path).expect("WAV"),25.0,None);
    while start.elapsed()<Duration::from_secs(10) && (p.position()<0.1 || loud.load(Ordering::Relaxed)<3) && p.error().is_none() {
        thread::sleep(Duration::from_millis(20));
    }
    let startup=start.elapsed().as_secs_f64()*1000.0;
    let ready=p.position()>=0.1 && loud.load(Ordering::Relaxed)>=3 && p.error().is_none();
    let from=p.position();
    let count0=loud.load(Ordering::Relaxed);
    let steady=Instant::now();
    if ready {thread::sleep(Duration::from_secs(2));}
    let advance=p.position()-from;
    let blocks=loud.load(Ordering::Relaxed)-count0;
    let wall=steady.elapsed().as_secs_f64();
    let ok=ready && advance>=wall*0.80 && advance<=wall*1.20 && blocks>=160 && p.error().is_none();
    println!("PCM_DIAG_RESULT ready={} ok={} startup_ms={startup:.2} advance_ms={:.1} loud_blocks={blocks} wall_ms={:.1} stalled={} state={} error={:?}",ready,ok,advance*1000.0,wall*1000.0,p.output_stalled(),p.probe_state(),p.error());
    p.stop();
    let _=cap.kill();let _=cap.wait();let _=reader.join();
    assert!(ok,"PCM diagnostic failed; see state and actual monitor");
}
RUST
python3 - <<'PY'
import wave,math,struct
with wave.open('/tmp/mochy-pcm-diag.wav','wb') as w:
    w.setnchannels(2);w.setsampwidth(2);w.setframerate(48000)
    data=b''.join(struct.pack('<hh',s,s) for i in range(48000) for s in [int(12000*math.sin(2*math.pi*440*i/48000))])
    for _ in range(25): w.writeframes(data)
PY
cargo generate-lockfile --manifest-path audio-lab/Cargo.toml
cargo build --locked --manifest-path audio-lab/Cargo.toml
cp audio-lab/target/debug/mochy-audio-probe /tmp/pcm-default
python3 - <<'PY'
from pathlib import Path
p=Path('native/src/audio/output.rs')
s=p.read_text()
old='.build_output_stream::<f32, _, _>(supported.config(), callback, errors, None)'
new='.build_output_stream::<f32, _, _>({let mut c=supported.config();c.buffer_size=cpal::BufferSize::Fixed(240);c}, callback, errors, None)'
assert s.count(old)==1
p.write_text(s.replace(old,new,1))
PY
cargo build --locked --manifest-path audio-lab/Cargo.toml
cp audio-lab/target/debug/mochy-audio-probe /tmp/pcm-fixed240
exit 0
fi
phase="$1"
case "$phase" in host|emulator) ;; *) exit 2;; esac
if [[ "$phase" == emulator ]]; then adb shell getprop sys.boot_completed; fi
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
export PULSE_SINK=mochy_lab PULSE_SOURCE=mochy_lab.monitor PULSE_LATENCY_MSEC=20
pactl list short sinks
if aplay -D default -d 1 /tmp/mochy-pcm-diag.wav; then echo "PCM_PREFLIGHT phase=$phase exit=0"; else echo "PCM_PREFLIGHT phase=$phase exit=$?"; fi
for run in 1 2; do
  for variant in default fixed240; do
    echo "PCM_DIAG_BEGIN phase=$phase variant=$variant trial=$run"
    set +e
    timeout 18s "/tmp/pcm-$variant" 2>&1 | tee "/tmp/pcm-$phase-$variant-$run.log"
    rc=${PIPESTATUS[0]}
    set -e
    pkill -x parec || true
    echo "PCM_DIAG_STATUS phase=$phase variant=$variant trial=$run rc=$rc" | tee -a /tmp/pcm-phase-results.txt
  done
done
if [[ "$phase" == host ]]; then
  pulseaudio -k || true
else
  cat /tmp/pcm-phase-results.txt
  if grep -Eq 'rc=[1-9]' /tmp/pcm-phase-results.txt; then exit 1; fi
fi

