// playback, the song downloads into memory, a decoder thread turns it into samples and the speaker plays them from a ring

mod crossmix;
mod crossmix_style;
mod crossmix_fx;
mod stretch;
mod decode;
#[cfg(test)]
pub(crate) use decode::reference_pcm;
mod effects;
pub mod eq;
mod output;
pub mod stream;

pub use output::{devices as output_devices, OutputChoice};
pub(crate) use effects::{EightDSettings, EIGHT_D_DEFAULT_DEPTH, EIGHT_D_DEFAULT_SPEED, EIGHT_D_MAX_SPEED, EIGHT_D_MIN_SPEED};

use decode::Command;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use stream::StreamBuffer;

pub(crate) type VocalLines = Arc<[(f64, f64)]>;
pub(crate) use crossmix_style::Style as CrossmixStyle;
pub(crate) use crossmix::AUTO_ANALYSIS_LEAD_SECONDS;
pub(crate) use crossmix::Options as CrossmixOptions;

pub(crate) fn verify_download(path: std::path::PathBuf) -> Result<(), String> {
    let buffer = StreamBuffer::from_file(path).ok_or("Couldn't open the downloaded audio.")?;
    decode::verify(buffer)
}

// half a second of sound queued ahead of the speaker
const RING_SECONDS: f32 = 0.5;

// how often the default output is checked, so plugging in headphones moves the sound over before anyone notices
const DEVICE_CHECK: Duration = Duration::from_millis(400);
// how often a picked speaker that's unplugged is looked for again, listing every speaker is slow on some systems
const PICKED_CHECK: Duration = Duration::from_secs(10);

// a speaker the system hasn't asked for sound in this long is treated as gone and opened again
// (the system asks every ~10 ms, paused or not, so this is a long gap)
const SPEAKER_SILENT: Duration = Duration::from_millis(1500);
// shorter than that, just enough to tell a speaker that stopped asking from one that's asking with nothing to give
const SPEAKER_IDLE: Duration = Duration::from_millis(500);

// a new output that isn't ready yet (bluetooth headphones the system made default a moment early) is tried again this often
const OUTPUT_RETRY: Duration = Duration::from_millis(250);
// and given up on after this long, with an error the player can show
const OUTPUT_GIVE_UP: Duration = Duration::from_secs(20);

// a song whose speaker went away and couldn't be opened again yet, kept at the second it was on
struct Stalled {
    at: f64,
    since: Instant,
    tried: Instant,
}

// what the symphonia decoder opened, written once per track for the stream info sheet
#[derive(Clone, Debug, Default)]
pub struct DecodedMeta {
    pub codec: Option<String>,
    pub sample_rate: Option<u32>,
    pub channels: Option<usize>,
    pub bit_depth: Option<u32>,
    pub resampled_from: Option<u32>,
    pub resampled_to: Option<u32>,
}

// snapshot of the active decoder, resampler, dsp and speaker output for stream info
#[derive(Clone, Debug)]
pub struct AudioStats {
    pub decoded: DecodedMeta,
    pub output_device: Option<String>,
    pub output_rate: u32,
    pub output_channels: usize,
    pub volume: f32,
    pub eq_bands: Option<usize>,
    pub crossfade_secs: f32,
    pub crossmix: bool,
}

// what the decoder, the speaker and the ui share, all without locks except the rare error
pub(crate) struct Shared {
    pub paused: AtomicBool,
    // the volume as f32 bits, while each song's own loudness evening is applied by the decoder
    pub gain: AtomicU32,
    pub playback_rate: AtomicU32,
    pub measure_theme_audio: AtomicBool,
    pub theme_audio: AtomicU32,
    // frames the speaker has played since the position was last set
    pub played: AtomicU64,
    pub load_generation: AtomicU64,
    pub loaded_generation: AtomicU64,
    #[cfg(test)]
    resumed_pcm: Mutex<Option<(u32, Vec<f32>)>>,
    // where in the song that counting started, in milliseconds
    pub base_ms: AtomicU64,
    // set by the decoder after a seek or a new song, and the speaker drops everything queued and clears it
    pub flush: AtomicBool,
    pub decoded_all: AtomicBool,
    pub ended: AtomicBool,
    // the output frame where the next song begins (none is the u64 max) and the speaker's word that it got there
    pub switch_at: AtomicU64,
    pub switch_base_ms: AtomicU64,
    pub switch_tempo: AtomicU64,
    pub active_tempo: AtomicU64,
    pub switched: AtomicBool,
    pub transition: AtomicU32,
    crossmix_style: AtomicU32,
    crossmix_options: AtomicU32,
    pub keep_gapless_albums: AtomicBool,
    pub mono: AtomicBool,
    pub reverb_mix: AtomicU32,
    pub eight_d: AtomicU64,
    // the sound output went away (unplugged, switched off), so the player opens it again
    pub lost: AtomicBool,
    // counts the speaker's calls for sound, a count that stops moving means the system quietly stopped playing us
    pub beats: AtomicU64,
    pub error: Mutex<Option<String>>,
    pub decoded: Mutex<DecodedMeta>,
    pub eq: eq::EqControl,
}

impl Default for Shared {
    fn default() -> Self {
        Self {
            paused: AtomicBool::new(false),
            gain: AtomicU32::new(1.0f32.to_bits()),
            playback_rate: AtomicU32::new(1.0f32.to_bits()),
            measure_theme_audio: AtomicBool::new(false),
            theme_audio: AtomicU32::new(0),
            played: AtomicU64::new(0),
            load_generation: AtomicU64::new(0),
            loaded_generation: AtomicU64::new(0),
            #[cfg(test)]
            resumed_pcm: Mutex::new(None),
            base_ms: AtomicU64::new(0),
            flush: AtomicBool::new(false),
            decoded_all: AtomicBool::new(false),
            ended: AtomicBool::new(false),
            switch_at: AtomicU64::new(u64::MAX),
            switch_base_ms: AtomicU64::new(0),
            switch_tempo: AtomicU64::new(0),
            active_tempo: AtomicU64::new(0),
            switched: AtomicBool::new(false),
            transition: AtomicU32::new(0),
            crossmix_style: AtomicU32::new(0),
            crossmix_options: AtomicU32::new(CrossmixOptions::default().pack()),
            keep_gapless_albums: AtomicBool::new(false),
            mono: AtomicBool::new(false),
            reverb_mix: AtomicU32::new(0.0f32.to_bits()),
            eight_d: AtomicU64::new(EightDSettings { speed_hz: EIGHT_D_DEFAULT_SPEED, depth: 0.0 }.packed()),
            lost: AtomicBool::new(false),
            beats: AtomicU64::new(0),
            error: Mutex::new(None),
            decoded: Mutex::new(DecodedMeta::default()),
            eq: eq::EqControl::default(),
        }
    }
}

impl Shared {
    pub fn fail(&self, message: String) {
        if let Ok(mut e) = self.error.lock() {
            *e = Some(message);
        }
    }
}

// a song handed to the player with its bytes, its length and its loudness evening
#[derive(Clone)]
struct Song {
    source: Arc<StreamBuffer>,
    duration: f64,
    gain: f32,
    vocals: VocalLines,
}

#[derive(Clone)]
struct QueuedSong {
    song: Song,
    same_album: bool,
}

pub struct Player {
    shared: Arc<Shared>,
    commands: Option<Sender<Command>>,
    output: Option<output::Output>,
    current: Option<Song>,
    queued: Option<QueuedSong>,
    volume: f32,
    transfer_muted: bool,
    eq: eq::EqSettings,
    device_checked: Instant,
    // the speaker's beat count last seen and when it last moved
    heard: (u64, Instant),
    // the speaker picked on the device output page, none follows the system's default
    preferred: Option<String>,
    picked_checked: Instant,
    // set while the output is being opened again after a switch failed, so the song carries on from the same second
    stalled: Option<Stalled>,
}

impl Default for Player {
    fn default() -> Self {
        Self::new()
    }
}

impl Player {
    pub fn set_playback_rate(&self, rate: f32) {
        let rate = if rate.is_finite() { rate.clamp(0.5, 2.0) } else { 1.0 };
        self.shared.playback_rate.store(rate.to_bits(), Ordering::Relaxed);
    }

    pub fn playback_rate(&self) -> f32 {
        f32::from_bits(self.shared.playback_rate.load(Ordering::Relaxed))
    }

    pub(crate) fn measure_theme_audio(&self, enabled: bool) {
        self.shared.measure_theme_audio.store(enabled, Ordering::Relaxed);
    }

    pub(crate) fn theme_audio(&self) -> [f32; 4] {
        let levels = self.shared.theme_audio.load(Ordering::Relaxed).to_le_bytes();
        levels.map(|level| f32::from(level) / 255.0)
    }

    pub fn new() -> Self {
        Self {
            shared: Arc::new(Shared::default()),
            commands: None,
            output: None,
            current: None,
            queued: None,
            volume: 1.0,
            transfer_muted: false,
            eq: eq::EqSettings::default(),
            device_checked: Instant::now(),
            heard: (0, Instant::now()),
            preferred: None,
            picked_checked: Instant::now(),
            stalled: None,
        }
    }

    // plays on this speaker from now on, the song carrying on from where it was, and none goes back to the system's default
    pub fn set_output(&mut self, preferred: Option<String>) {
        if self.preferred == preferred {
            return;
        }
        self.preferred = preferred;
        if self.output.is_some() {
            self.reopen();
        }
    }

    // the speaker in use right now, the stream info and the device output page say it
    pub fn output_id(&self) -> Option<String> {
        self.output.as_ref().and_then(|o| o.device.as_ref()).map(|d| d.to_string())
    }

    // starts a downloaded (or downloading) song from the top, and loudness_db is youtube's measure used to even songs out
    pub fn load(&mut self, source: Arc<StreamBuffer>, duration: f64, loudness_db: Option<f64>) {
        self.load_at(source, duration, loudness_db, 0.0);
    }

    pub fn load_at(&mut self, source: Arc<StreamBuffer>, duration: f64, loudness_db: Option<f64>, position: f64) {
        let position = if duration > 0.0 { position.clamp(0.0, (duration - 0.05).max(0.0)) } else { position.max(0.0) };
        self.start(Song { source, duration, gain: evening(loudness_db), vocals: VocalLines::default() }, position);
    }

    // starts the song that was queued to follow right now from its top, false when there wasn't one
    pub fn play_queued(&mut self) -> bool {
        match self.queued.take() {
            Some(next) => {
                self.start(next.song, 0.0);
                true
            }
            None => false,
        }
    }

    fn start(&mut self, song: Song, position: f64) {
        let waiting = self.stalled.take();
        if let Err(e) = self.ensure_output() {
            // an output that's mid-switch (bluetooth the system made default a moment early) gets the same retries as a playing song
            let now = Instant::now();
            let since = waiting.map_or(now, |s| s.since);
            if since.elapsed() >= OUTPUT_GIVE_UP {
                self.shared.fail(e);
                return;
            }
            self.let_go(Some(&song.source));
            self.shared.paused.store(false, Ordering::Release);
            self.current = Some(song);
            self.stalled = Some(Stalled { at: position, since, tried: now });
            return;
        }
        if let Ok(mut e) = self.shared.error.lock() {
            *e = None;
        }
        self.let_go(Some(&song.source));
        self.shared.paused.store(false, Ordering::Release);
        self.shared.switched.store(false, Ordering::Release);
        self.send_load(&song, position);
        self.current = Some(song);
    }

    // the song that follows, faded into (or joined with no gap) when this one ends
    pub fn queue_next(&mut self, source: Arc<StreamBuffer>, duration: f64, loudness_db: Option<f64>, same_album: bool) {
        let song = Song { source, duration, gain: evening(loudness_db), vocals: VocalLines::default() };
        let next = QueuedSong { song, same_album };
        self.send(Command::Queue(next.clone()));
        self.queued = Some(next);
    }

    pub fn unqueue(&mut self) {
        if self.queued.take().is_some() {
            self.send(Command::Unqueue);
        }
    }

    pub(crate) fn set_vocal_lines(&mut self, queued: bool, vocals: VocalLines) {
        let song = if queued {
            self.queued.as_mut().map(|next| &mut next.song)
        } else {
            self.current.as_mut()
        };
        if let Some(song) = song.filter(|song| song.vocals != vocals) {
            song.vocals = vocals.clone();
            let source = song.source.clone();
            self.send(Command::Vocals { source, vocals });
        }
    }

    // true once, when the speaker has moved on to the queued song by itself
    pub fn take_switched(&mut self) -> bool {
        if !self.shared.switched.swap(false, Ordering::AcqRel) {
            return false;
        }
        if let Some(next) = self.queued.take() {
            self.current = Some(next.song);
        }
        true
    }

    pub fn stop(&mut self) {
        self.stalled = None;
        self.let_go(None);
        self.send(Command::Stop);
    }

    // drops the playing and queued songs and stops their downloads, so the decoder is never left waiting on a song nobody wants
    fn let_go(&mut self, keep: Option<&Arc<StreamBuffer>>) {
        for song in [self.current.take(), self.queued.take().map(|next| next.song)].into_iter().flatten() {
            if keep.is_none_or(|k| !Arc::ptr_eq(k, &song.source)) {
                song.source.abandon();
            }
        }
    }

    // throws away the speaker and the decoder, and the next song opens new ones the way reopening the app would
    pub fn reset(&mut self) {
        self.stop();
        self.shared = self.fresh_shared();
        self.commands = None;
        self.output = None;
    }

    pub fn set_paused(&self, paused: bool) {
        self.shared.paused.store(paused, Ordering::Release);
    }

    pub fn paused(&self) -> bool {
        self.shared.paused.load(Ordering::Acquire)
    }

    pub fn seek(&mut self, seconds: f64) {
        self.request_seek(seconds, None);
    }

    pub fn seek_confirmed(&mut self, seconds: f64) -> mpsc::Receiver<bool> {
        let (result, receiver) = mpsc::channel();
        self.request_seek(seconds, Some(result));
        receiver
    }

    fn request_seek(&mut self, seconds: f64, result: Option<Sender<bool>>) {
        let seconds = seconds.clamp(0.0, self.duration().max(0.0));
        if let Some(stalled) = &mut self.stalled {
            stalled.at = seconds;
        }
        self.shared.ended.store(false, Ordering::Release);
        self.send(Command::Seek(seconds, result));
    }

    // the equalizer takes effect within one audio callback, with no gap in the sound
    pub fn set_eq(&mut self, settings: eq::EqSettings) {
        self.eq = settings.clone();
        self.shared.eq.set(settings);
    }

    pub fn set_transition(&self, seconds: f32, crossmix: bool) {
        let max = if crossmix { AUTO_ANALYSIS_LEAD_SECONDS } else { 20.0 };
        let millis = (seconds.clamp(0.0, max) * 1000.0) as u32;
        self.shared.transition.store(millis | if crossmix && millis > 0 { CROSSMIX_FLAG } else { 0 }, Ordering::Release);
    }

    pub(crate) fn set_crossmix_style(&self, style: Option<CrossmixStyle>) {
        let index = style.and_then(|style| CrossmixStyle::ALL.iter().position(|&choice| choice == style));
        self.shared.crossmix_style.store(index.map_or(0, |index| index as u32 + 1), Ordering::Release);
    }

    pub(crate) fn set_crossmix_options(&self, options: CrossmixOptions) {
        self.shared.crossmix_options.store(options.pack(), Ordering::Release);
    }

    pub fn set_keep_gapless_albums(&self, on: bool) {
        self.shared.keep_gapless_albums.store(on, Ordering::Release);
    }

    pub fn set_audio_effects(&self, mono: bool, reverb_mix: f32, eight_d: EightDSettings) {
        self.shared.mono.store(mono, Ordering::Relaxed);
        self.shared.reverb_mix.store(reverb_mix.clamp(0.0, 0.6).to_bits(), Ordering::Relaxed);
        self.shared.eight_d.store(eight_d.packed(), Ordering::Relaxed);
    }

    pub fn crossfade(&self) -> f32 {
        self.shared.transition().0 as f32
    }

    pub fn volume(&self) -> f32 {
        self.volume
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
        self.shared.gain.store(self.effective_volume().to_bits(), Ordering::Release);
    }

    pub fn mute_transfer(&mut self, muted: bool) {
        self.transfer_muted = muted;
        self.shared.gain.store(self.effective_volume().to_bits(), Ordering::Release);
    }

    fn effective_volume(&self) -> f32 {
        if self.transfer_muted { 0.0 } else { self.volume }
    }

    // seconds into the song, from what the speaker has actually played
    pub fn position(&self) -> f64 {
        if let Some(stalled) = &self.stalled {
            return stalled.at;
        }
        if self.current.is_none() {
            return 0.0;
        }
        let rate = self.output.as_ref().map_or(48_000, |o| o.rate) as f64;
        let base = self.shared.base_ms.load(Ordering::Acquire) as f64 / 1000.0;
        let played = self.shared.played.load(Ordering::Acquire);
        let tempo = self.shared.active_tempo.load(Ordering::Acquire);
        let overlap = tempo >> 32;
        let release = (played.saturating_sub(overlap) as f64 / rate).min(1.0);
        let shift = (played.min(overlap) as f64 + rate * (release - release * release / 2.0))
            * f64::from(tempo as u32) / 1_000_000.0;
        let position = base + (played as f64 + shift) / rate;
        let duration = self.duration();
        if duration > 0.0 { position.min(duration) } else { position }
    }

    pub fn duration(&self) -> f64 {
        self.current.as_ref().map_or(0.0, |s| s.duration)
    }

    pub(crate) fn incomplete_stream(&self) -> Option<&Arc<StreamBuffer>> {
        let buffer = &self.current.as_ref()?.source;
        (!buffer.is_complete()).then_some(buffer)
    }

    pub fn has_song(&self) -> bool {
        self.current.is_some()
    }

    // waiting for a sound output to come back, so the song isn't stuck, only silent until it does
    pub fn output_stalled(&self) -> bool {
        self.stalled.is_some()
    }

    // the speaker hasn't asked for sound lately (it asks every ~10 ms even with nothing to play), so a song that isn't moving is the output's fault, not the download's
    pub fn speaker_idle(&self) -> bool {
        self.output.is_none() || self.heard.1.elapsed() >= SPEAKER_IDLE
    }

    // active audio path numbers for the stream info sheet
    pub fn stats(&self) -> Option<AudioStats> {
        let out = self.output.as_ref()?;
        let decoded = self.shared.decoded.lock().ok().map(|d| d.clone()).unwrap_or_default();
        Some(AudioStats {
            decoded,
            output_device: out.device_name.clone(),
            output_rate: out.rate,
            output_channels: out.channels,
            volume: self.volume,
            eq_bands: self.eq.enabled.then_some(self.eq.bands.len()),
            crossfade_secs: self.crossfade(),
            crossmix: self.shared.transition().1,
        })
    }

    // a song is loaded and asked to play, but nothing has reached the speaker yet
    pub fn buffering(&self) -> bool {
        self.current.is_some() && !self.paused() && !self.has_played_samples() && self.error().is_none()
    }

    #[cfg(test)]
    pub(crate) fn clear_resumed_pcm(&self) {
        *self.shared.resumed_pcm.lock().unwrap() = None;
    }

    #[cfg(test)]
    pub(crate) fn resumed_pcm(&self) -> Option<(u32, Vec<f32>)> {
        self.shared.resumed_pcm.lock().unwrap().clone()
    }

    pub fn has_played_samples(&self) -> bool {
        self.shared.loaded_generation.load(Ordering::Acquire) == self.shared.load_generation.load(Ordering::Acquire)
            && !self.shared.flush.load(Ordering::Acquire)
            && self.shared.played.load(Ordering::Acquire) > 0
    }

    // true once, when the song has played to its end
    pub fn take_ended(&self) -> bool {
        self.shared.ended.swap(false, Ordering::AcqRel)
    }

    pub fn error(&self) -> Option<String> {
        let failed_download = self.current.as_ref().is_some_and(|s| s.source.failed() && s.source.len() == 0);
        let message = self.shared.error.lock().ok().and_then(|e| e.clone());
        message.or_else(|| failed_download.then(|| "Couldn't play this song. Check your connection and try again.".to_string()))
    }

    // opens the sound output again when it went away, went quiet or the system's default output changed, true when it did
    pub fn keep_output_alive(&mut self) -> bool {
        if self.output.is_none() {
            return self.retry_stalled();
        }
        let lost = self.shared.lost.load(Ordering::Acquire) || self.speaker_went_quiet();
        let moved = !lost && self.device_checked.elapsed() >= DEVICE_CHECK && {
            self.device_checked = Instant::now();
            self.should_move()
        };
        if !lost && !moved {
            return false;
        }
        self.reopen()
    }

    // the speaker in use isn't the right one, the picked one is plugged back in, or nothing is picked and the system's default changed
    fn should_move(&mut self) -> bool {
        let current = self.output_id();
        if let Some(picked) = self.preferred.clone() {
            if current.as_deref() == Some(picked.as_str()) {
                return false;
            }
            if self.picked_checked.elapsed() >= PICKED_CHECK {
                self.picked_checked = Instant::now();
                if output::has_device(&picked) {
                    return true;
                }
            }
        }
        let now = output::default_device().map(|d| d.to_string());
        now.is_some() && current != now
    }

    // a switch that left no output open is tried again every second, so the song isn't stuck silent until it's started over
    fn retry_stalled(&mut self) -> bool {
        let Some(stalled) = &self.stalled else { return false };
        if stalled.tried.elapsed() < OUTPUT_RETRY {
            return false;
        }
        if stalled.since.elapsed() >= OUTPUT_GIVE_UP {
            self.stalled = None;
            self.shared.fail("Couldn't open the sound output. Check your speakers or headphones.".to_string());
            return false;
        }
        self.reopen()
    }

    // the speaker opened again from scratch, with the song and the one queued after it carrying on where they were
    fn reopen(&mut self) -> bool {
        let at = self.position();
        self.shared = self.fresh_shared();
        self.commands = None;
        self.output = None;
        if self.ensure_output().is_err() {
            if self.current.is_some() {
                let now = Instant::now();
                let since = self.stalled.as_ref().map_or(now, |s| s.since);
                self.stalled = Some(Stalled { at, since, tried: now });
            }
            return false;
        }
        self.stalled = None;
        if let Some(song) = self.current.clone() {
            self.send_load(&song, at);
        }
        if let Some(next) = self.queued.clone() {
            self.send(Command::Queue(next));
        }
        true
    }

    // the system stopped asking for sound without any error, which some wakes and output switches do, and every song would then sit at zero
    fn speaker_went_quiet(&mut self) -> bool {
        let beats = self.shared.beats.load(Ordering::Relaxed);
        if beats != self.heard.0 {
            self.heard = (beats, Instant::now());
            return false;
        }
        // A suspended PulseAudio sink can take two seconds to wake. Explicit
        // disconnection errors still trigger immediate recovery in keep_output_alive.
        #[cfg(all(target_os = "linux", target_endian = "little"))]
        if self.output.as_ref().is_some_and(|o| o.uses_pulse()) {
            return self.heard.1.elapsed() >= Duration::from_secs(3);
        }
        self.heard.1.elapsed() >= SPEAKER_SILENT
    }

    // a new shared block keeping the volume, pause, crossfade and eq, so an old decoder thread winding down can't touch the new one's numbers
    fn fresh_shared(&self) -> Arc<Shared> {
        let fresh = Arc::new(Shared::default());
        fresh.paused.store(self.paused(), Ordering::Release);
        fresh.gain.store(self.effective_volume().to_bits(), Ordering::Release);
        fresh.transition.store(self.shared.transition.load(Ordering::Acquire), Ordering::Release);
        fresh.crossmix_style.store(self.shared.crossmix_style.load(Ordering::Acquire), Ordering::Release);
        fresh.crossmix_options.store(self.shared.crossmix_options.load(Ordering::Acquire), Ordering::Release);
        fresh.keep_gapless_albums.store(self.shared.keep_gapless_albums.load(Ordering::Acquire), Ordering::Release);
        fresh.playback_rate.store(self.playback_rate().to_bits(), Ordering::Relaxed);
        fresh.mono.store(self.shared.mono.load(Ordering::Relaxed), Ordering::Relaxed);
        fresh.reverb_mix.store(self.shared.reverb_mix.load(Ordering::Relaxed), Ordering::Relaxed);
        fresh.eight_d.store(self.shared.eight_d.load(Ordering::Relaxed), Ordering::Relaxed);
        fresh.eq.set(self.eq.clone());
        fresh
    }

    fn send(&self, command: Command) {
        if let Some(c) = &self.commands {
            let _ = c.send(command);
        }
    }

    fn send_load(&self, song: &Song, position: f64) {
        let position = if song.duration > 0.0 { position.min((song.duration - 0.05).max(0.0)) } else { position };
        let generation = self.shared.load_generation.fetch_add(1, Ordering::AcqRel) + 1;
        self.send(Command::Load { song: song.clone(), position, generation });
    }

    // the speaker and the decoder thread start with the first song, not with the app
    fn ensure_output(&mut self) -> Result<(), String> {
        if self.output.is_some() {
            return Ok(());
        }
        let (send, receive) = mpsc::channel();
        let shared = self.shared.clone();
        let mut producer = None;
        let output = output::open(shared.clone(), self.preferred.as_deref(), |rate, channels| {
            let capacity = ((rate as f32 * RING_SECONDS) as usize * channels).max(4096);
            let (p, c) = rtrb::RingBuffer::new(capacity);
            producer = Some(p);
            c
        })?;
        let producer = producer.ok_or("Couldn't set up playback.")?;
        let (rate, channels) = (output.rate, output.channels);
        std::thread::Builder::new()
            .name("mochy-decoder".into())
            .spawn(move || decode::run(receive, producer, shared, rate, channels))
            .map_err(|_| "Couldn't start playback. Try restarting the app.".to_string())?;
        self.commands = Some(send);
        self.output = Some(output);
        self.device_checked = Instant::now();
        self.heard = (self.shared.beats.load(Ordering::Relaxed), Instant::now());
        Ok(())
    }
}

const CROSSMIX_FLAG: u32 = 1 << 31;

impl Shared {
    fn crossmix_style(&self) -> Option<CrossmixStyle> {
        self.crossmix_style.load(Ordering::Acquire).checked_sub(1)
            .and_then(|index| CrossmixStyle::ALL.get(index as usize).copied())
    }

    fn transition(&self) -> (f64, bool) {
        let mode = self.transition.load(Ordering::Acquire);
        (f64::from(mode & !CROSSMIX_FLAG) / 1000.0, mode & CROSSMIX_FLAG != 0)
    }
}

// loudness evening, louder songs come down and quiet ones up a little, within limits
fn evening(loudness_db: Option<f64>) -> f32 {
    loudness_db.map_or(1.0, |db| 10f32.powf(-db as f32 / 20.0).clamp(0.18, 1.4))
}
