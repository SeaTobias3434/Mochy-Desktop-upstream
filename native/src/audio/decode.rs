// one long-lived thread that turns the current song into samples at the speaker's rate, fades into the next one, and keeps the ring topped up

use super::crossmix::{self, Plan};
use super::crossmix_fx::MixEffects;
use super::stretch::Stretch;
use super::stream::{Reader, StreamBuffer};
use super::{QueuedSong, Shared, Song, VocalLines};
use rtrb::Producer;
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};
use std::f32::consts::FRAC_PI_2;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::common::Tier;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::Time;

// the resampler takes the song this many frames at a time
const CHUNK: usize = 1024;

// the next song only opens once this much of it has arrived, so opening it never stalls the one still playing
const NEXT_READY_BYTES: usize = 192 * 1024;
const CROSSMIX_WINDOW_SECS: f64 = 30.0;
const CROSSMIX_HEAD_SECS: f64 = 150.0;
static ANALYZING_TRANSITION: AtomicBool = AtomicBool::new(false);

pub(super) enum Command {
    Load { song: Song, position: f64, generation: u64 },
    // the song to fade into (or follow with no gap) once this one nears its end
    Queue(QueuedSong),
    Unqueue,
    Vocals { source: Arc<StreamBuffer>, vocals: VocalLines },
    Seek(f64, Option<Sender<bool>>),
    Stop,
}

// the song being decoded, its demuxer, its decoder and the resampler between its rate and the speaker's
struct Session {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track: u32,
    meta: super::DecodedMeta,
    resampler: Option<Fft<f32>>,
    // decoded stereo waiting to fill a resampler chunk
    pending: Vec<f32>,
    // frames to throw away after a seek, which lands a little before where it was asked to
    skip: u64,
    scratch: Vec<f32>,
}

// a song with what it needs around its session, its bytes, its loudness evening, its length and how far it has been decoded
struct Track {
    session: Session,
    buffer: Arc<StreamBuffer>,
    gain: f32,
    duration: f64,
    // output frames made from it so far, which says where in the song the decoder is
    frames: u64,
    carry: Vec<f32>,
    release: Option<TempoRelease>,
    vocals: VocalLines,
    tail: Option<MixEffects>,
}

struct TempoRelease {
    stretch: Stretch,
    speed: f64,
    frames: usize,
    extra: f64,
}

impl Track {
    fn release_tempo(&mut self, rate: u32) -> Option<Vec<f32>> {
        let mut release = self.release.take()?;
        let total = rate as usize;
        let hop = (total / 50).min(total - release.frames);
        let midpoint = (release.frames as f64 + hop as f64 / 2.0) / total as f64;
        let speed = 1.0 + (release.speed - 1.0) * (1.0 - midpoint);
        release.stretch.set_speed(speed);
        let stereo = self.next_stereo(Some(&mut release.stretch), hop)?;
        let frames = stereo.len() / 2;
        let extra = release.extra + (speed - 1.0) * frames as f64;
        self.frames += frames as u64 + (extra.round() - release.extra.round()) as u64;
        release.extra = extra;
        release.frames += frames;
        if release.frames < total {
            self.release = Some(release);
        } else {
            self.carry = release.stretch.finish();
        }
        Some(stereo)
    }

    fn read(&mut self) -> Option<Vec<f32>> {
        if self.carry.is_empty() {
            self.session.next_stereo()
        } else {
            Some(std::mem::take(&mut self.carry))
        }
    }

    fn next_stereo(&mut self, stretch: Option<&mut Stretch>, limit: usize) -> Option<Vec<f32>> {
        let mut stereo = match stretch {
            Some(stretch) => stretch.render(limit, || self.read())?,
            None => self.read()?,
        };
        self.condition_stereo(&mut stereo);
        Some(stereo)
    }

    fn condition_stereo(&mut self, stereo: &mut [f32]) {
        scale(stereo, self.gain);
        if let Some(tail) = self.tail.take() {
            self.tail = tail.tail(stereo);
        }
    }
}

// two songs overlapping, the outgoing one fading down while the next one comes up
struct Fade {
    next: Track,
    effects: Option<MixEffects>,
    out_stretch: Option<Stretch>,
    in_stretch: Option<Stretch>,
    incoming_speed: f64,
    outgoing_speed: f64,
    done: u64,
    total: u64,
    out: Vec<f32>,
    inc: Vec<f32>,
    out_ended: bool,
    incoming_delay: u64,
    same_album: bool,
}

#[derive(Default)]
enum CrossmixAnalysis {
    #[default]
    Waiting,
    Running { automatic: bool, result: Receiver<Option<AnalyzedPair>> },
    Complete { automatic: bool, pair: Option<AnalyzedPair>, plan: Option<(f64, crossmix::Options, Option<Plan>)> },
}

struct AnalyzedPair {
    tail: crossmix::Analysis,
    start: f64,
    head: crossmix::Analysis,
}

impl CrossmixAnalysis {
    fn for_pair(&mut self, current: &Track, next: &Song, limit: f64, automatic: bool, options: crossmix::Options) -> Option<Plan> {
        if matches!(self, Self::Running { automatic: analyzed, .. } | Self::Complete { automatic: analyzed, .. } if *analyzed != automatic) {
            *self = Self::Waiting;
        }
        if let Self::Running { result, .. } = self {
            let pair = match result.try_recv() {
                Ok(pair) => pair,
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => None,
            };
            *self = Self::Complete { automatic, pair, plan: None };
        }
        match self {
            Self::Complete { pair, plan, .. } => {
                if let Some((_, _, cached)) = plan.filter(|(analyzed, previous, _)| *analyzed == limit && *previous == options) {
                    return cached;
                }
                let computed = pair.as_ref().and_then(|pair| {
                    if automatic {
                        crossmix::plan_automatic(&pair.tail, &pair.head, current.duration, limit, &current.vocals, &next.vocals, options)
                    } else {
                        crossmix::plan(&pair.tail, pair.start, &pair.head, current.duration, limit.min(16.0 * options.scale()), &current.vocals, &next.vocals, options)
                    }
                });
                *plan = Some((limit, options, computed));
                return computed;
            }
            _ => {}
        }
        if current.buffer.is_complete() && next.source.is_complete()
            && ANALYZING_TRANSITION.compare_exchange(false, true, Ordering::AcqRel, Ordering::Relaxed).is_ok()
        {
            let out = current.buffer.clone();
            let incoming = next.source.clone();
            let end = current.duration;
            let (send, result) = mpsc::channel();
            let worker = std::thread::Builder::new().name("mochy-crossmix".into()).spawn(move || {
                struct ReleaseWorker;
                impl Drop for ReleaseWorker {
                    fn drop(&mut self) { ANALYZING_TRANSITION.store(false, Ordering::Release); }
                }
                let _guard = ReleaseWorker;
                let (start, out_limit, in_limit) = if automatic {
                    (0.0, crossmix::AUTO_TRACK_SECONDS, CROSSMIX_HEAD_SECS)
                } else {
                    ((end - CROSSMIX_WINDOW_SECS).max(0.0), CROSSMIX_WINDOW_SECS, CROSSMIX_WINDOW_SECS)
                };
                let pair = envelope(out, start, out_limit, automatic).and_then(|tail|
                    envelope(incoming, 0.0, in_limit, automatic).map(|head| AnalyzedPair { tail, start, head }));
                let _ = send.send(pair);
            });
            if worker.is_ok() {
                *self = Self::Running { automatic, result };
            } else {
                ANALYZING_TRANSITION.store(false, Ordering::Release);
                *self = Self::Complete { automatic, pair: None, plan: None };
            }
        }
        None
    }
}

struct Decoder {
    shared: Arc<Shared>,
    rate: u32,
    channels: usize,
    current: Option<Track>,
    queued: Option<QueuedSong>,
    fade: Option<Fade>,
    crossmix: CrossmixAnalysis,
    // samples ready for the ring, and the frames written into it so far
    ready: Vec<f32>,
    written: u64,
}

pub(super) fn run(commands: Receiver<Command>, mut ring: Producer<f32>, shared: Arc<Shared>, out_rate: u32, out_channels: usize) {
    let mut d = Decoder { shared, rate: out_rate, channels: out_channels, current: None, queued: None, fade: None, crossmix: CrossmixAnalysis::default(), ready: Vec::new(), written: 0 };
    loop {
        // when idle it sleeps until told to do something, and when busy it only glances at the mailbox between chunks
        let command = if d.current.is_none() && d.ready.is_empty() {
            match commands.recv() {
                Ok(c) => Some(c),
                Err(_) => return,
            }
        } else {
            match commands.recv_timeout(Duration::ZERO) {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        };
        if let Some(command) = command {
            d.obey(command);
            continue;
        }

        // samples go into the ring in whole frames, as many as fit, and the rest waits for the speaker to make room
        if !d.ready.is_empty() {
            let fits = (ring.slots() / d.channels) * d.channels;
            let n = fits.min(d.ready.len());
            if n == 0 {
                // A full ring holds half a second. Batch refills while still servicing commands immediately.
                match commands.recv_timeout(Duration::from_millis(40)) {
                    Ok(command) => d.obey(command),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
                continue;
            }
            if let Ok(chunk) = ring.write_chunk_uninit(n) {
                chunk.fill_from_iter(d.ready.drain(..n));
                d.written += (n / d.channels) as u64;
            }
            continue;
        }
        d.produce();
    }
}

impl Decoder {
    fn obey(&mut self, command: Command) {
        match command {
            Command::Load { song, position, generation } => {
                let Song { source: buffer, duration, gain, vocals } = song;
                self.ready.clear();
                self.fade = None;
                self.queued = None;
                self.crossmix = CrossmixAnalysis::Waiting;
                self.current = None;
                self.flush(0.0);
                self.shared.decoded_all.store(false, Ordering::Release);
                self.shared.ended.store(false, Ordering::Release);
                self.current = match open(buffer.clone(), self.rate) {
                    Ok(mut session) => {
                        if position > 0.0 && !session.seek(position) {
                            if !buffer.dropped() {
                                self.shared.fail("Couldn't start this song at the requested position.".into());
                            }
                            return;
                        }
                        if position > 0.0 {
                            self.flush(position);
                        }
                        if let Ok(mut slot) = self.shared.decoded.lock() {
                            *slot = session.meta.clone();
                        }
                        self.shared.loaded_generation.store(generation, Ordering::Release);
                        Some(Track { session, buffer, gain, duration, frames: (position * self.rate as f64) as u64, carry: Vec::new(), release: None, vocals, tail: None })
                    }
                    // a song skipped while it was still opening goes quietly, or its error would land on the next one
                    Err(e) => {
                        if !buffer.dropped() {
                            self.shared.fail(e);
                        }
                        None
                    }
                };
            }
            Command::Queue(next) => {
                if self.fade.is_none() {
                    self.queued = Some(next);
                    self.crossmix = CrossmixAnalysis::Waiting;
                }
            }
            Command::Unqueue => {
                if self.fade.is_none() {
                    self.queued = None;
                    self.crossmix = CrossmixAnalysis::Waiting;
                }
            }
            Command::Vocals { source, vocals } => {
                if let Some(track) = self.current.as_mut().filter(|track| Arc::ptr_eq(&track.buffer, &source)) {
                    track.vocals = vocals.clone();
                }
                if let Some(fade) = self.fade.as_mut().filter(|fade| Arc::ptr_eq(&fade.next.buffer, &source)) {
                    fade.next.vocals = vocals.clone();
                }
                if let Some(next) = self.queued.as_mut().filter(|next| Arc::ptr_eq(&next.song.source, &source)) {
                    next.song.vocals = vocals;
                }
                if let CrossmixAnalysis::Complete { plan, .. } = &mut self.crossmix {
                    *plan = None;
                }
            }
            Command::Seek(seconds, result) => {
                // a switch the speaker hasn't reached yet happens now, so the ui and the sound agree on which song this seek is in
                if self.shared.switch_at.swap(u64::MAX, Ordering::AcqRel) != u64::MAX {
                    self.shared.switched.store(true, Ordering::Release);
                }
                // The handoff owns the incoming track from the first mixed frame.
                if let Some(fade) = self.fade.take() {
                    if fade.done < fade.incoming_delay {
                        let next = fade.next;
                        let song = Song { source: next.buffer, duration: next.duration, gain: next.gain, vocals: next.vocals };
                        self.queued = Some(QueuedSong { song, same_album: fade.same_album });
                    } else {
                        if let Ok(mut slot) = self.shared.decoded.lock() {
                            *slot = fade.next.session.meta.clone();
                        }
                        self.current = Some(fade.next);
                    }
                }
                let mut positioned = false;
                if let Some(track) = &mut self.current {
                    self.ready.clear();
                    if track.session.seek(seconds) {
                        track.carry.clear();
                        track.release = None;
                        track.tail = None;
                        track.frames = (seconds * self.rate as f64) as u64;
                        self.flush(seconds);
                        self.shared.decoded_all.store(false, Ordering::Release);
                        self.shared.ended.store(false, Ordering::Release);
                        positioned = !self.shared.flush.load(Ordering::Acquire);
                    }
                }
                if let Some(result) = result {
                    let _ = result.send(positioned);
                }
            }
            Command::Stop => {
                self.current = None;
                self.queued = None;
                self.crossmix = CrossmixAnalysis::Waiting;
                self.fade = None;
                self.ready.clear();
                self.flush(0.0);
            }
        }
    }

    // empties what's queued for the speaker and starts counting the position again from seconds
    fn flush(&self, seconds: f64) {
        self.shared.switch_at.store(u64::MAX, Ordering::Release);
        self.shared.base_ms.store((seconds * 1000.0) as u64, Ordering::Release);
        self.shared.flush.store(true, Ordering::Release);
        // the speaker drops what's queued on its next pass, which is a few milliseconds away
        for _ in 0..100 {
            if !self.shared.flush.load(Ordering::Acquire) {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    // where in the output the next sample to be made will land
    fn produced(&self) -> u64 {
        self.written + (self.ready.len() / self.channels) as u64
    }

    fn produce(&mut self) {
        if self.fade.is_some() {
            self.produce_fade();
            return;
        }
        if let Some(stereo) = self.current.as_mut().and_then(|track| track.release_tempo(self.rate)) {
            spread(&stereo, self.channels, &mut self.ready);
            return;
        }
        let Some(track) = &self.current else { return };
        // close enough to the end with the next song in hand, so start fading
        let same_album = self.queued.as_ref().is_some_and(|next| next.same_album);
        let (mut fade, crossmix) = self.shared.transition();
        let options = crossmix::Options::unpack(self.shared.crossmix_options.load(Ordering::Acquire));
        let automatic = crossmix && self.shared.crossmix_style().is_none();
        let protect_album = same_album && self.shared.keep_gapless_albums.load(Ordering::Acquire);
        let mut plan = None;
        if crossmix && fade > 0.0 {
            fade = fade.min(track.duration * 0.49);
            if let Some(next) = &self.queued {
                if next.song.duration > 0.0 {
                    fade = fade.min(next.song.duration * 0.49);
                }
                if fade >= 1.0 {
                    plan = self.crossmix.for_pair(track, &next.song, fade, automatic, options);
                }
            }
        }
        if crossmix && plan.is_none() {
            let cap = if automatic { crossmix::AUTO_UNMATCHED_SECONDS } else { 16.0 };
            fade = fade.min(cap * options.scale());
        }
        if protect_album && (!crossmix || plan.is_none_or(|p| p.seamless)) {
            fade = 0.0;
            plan = None;
        }
        let at = track.frames as f64 / self.rate as f64;
        let (start, length, incoming_start, planned_out_speed) = match plan {
            Some(p) => (p.start, p.seconds, p.incoming_start, p.outgoing_speed),
            None => {
                let speed = f64::from(f32::from_bits(self.shared.playback_rate.load(Ordering::Relaxed)));
                let length = if crossmix { fade } else { fade * speed };
                (track.duration - length, length, 0.0, 1.0)
            }
        };
        let remaining_media = (start + length * planned_out_speed - at).min(length * planned_out_speed);
        let remaining = remaining_media / planned_out_speed;
        let due = length > 0.05 && start > 0.0 && at >= start && remaining >= 0.35;
        if due && self.queued.as_ref().is_some_and(|q| q.song.source.has_enough(NEXT_READY_BYTES)) {
            if let Some(mut next) = self.open_queued() {
                let mut aligned = plan.is_some_and(|p| p.beat_aligned) && at - start < 0.08;
                if incoming_start > 0.0 {
                    if next.session.seek(incoming_start) {
                        next.frames = (incoming_start * self.rate as f64) as u64;
                    } else {
                        aligned = false;
                    }
                }
                let style = self.shared.crossmix_style().or_else(|| plan.map(|p| p.style)).unwrap_or_else(|| options.fallback_style());
                let (incoming_speed, outgoing_speed) = plan.filter(|_| aligned)
                    .map_or((1.0, 1.0), |p| (p.incoming_speed, p.outgoing_speed));
                let remaining = (remaining_media / outgoing_speed).min(length);
                let dry_frames = ((remaining * self.rate as f64) as u64).max(1);
                let beat_seconds = plan.map_or(remaining / 8.0, |p| p.beat_seconds).max(0.15);
                let incoming_delay = if crossmix && style.enters_at_end() { dry_frames } else { 0 };
                let release = if incoming_delay > 0 { (beat_seconds * 2.0 * self.rate as f64) as u64 } else { 0 };
                let total = dry_frames + release;
                let voice_yield = plan.map_or(0.0, |p| p.voice_yield);
                if incoming_delay == 0 {
                    self.mark_switch(next.frames, total, incoming_speed);
                }
                if crossmix {
                    crate::diag::log(&format!("CrossMix: {remaining:.2} s, beat aligned: {aligned}, {style:?}, tempo {outgoing_speed:.3}→{incoming_speed:.3}, voice yield: {voice_yield:.2}, cue: {:.2} s, planned: {length:.3} s",
                        next.frames as f64 / self.rate as f64));
                }
                self.fade = Some(Fade {
                    next, effects: crossmix.then(|| MixEffects::new(style, self.rate, dry_frames, total, beat_seconds, voice_yield)), done: 0,
                    in_stretch: Stretch::new(self.rate, incoming_speed),
                    out_stretch: Stretch::new(self.rate, outgoing_speed),
                    incoming_speed, outgoing_speed, total, out: Vec::new(), inc: Vec::new(), out_ended: false,
                    incoming_delay, same_album,
                });
                return;
            }
        }
        let boundary = plan.filter(|_| automatic && at < start)
            .filter(|_| self.queued.as_ref().is_some_and(|next| next.song.source.has_enough(NEXT_READY_BYTES)))
            .map(|_| (start * f64::from(self.rate)).ceil() as u64);
        let Some(track) = &mut self.current else { return };
        match track.read() {
            Some(mut stereo) => {
                #[cfg(test)]
                if self.shared.base_ms.load(Ordering::Acquire) > 0 {
                    let mut slot = self.shared.resumed_pcm.lock().unwrap();
                    let (_, data) = slot.get_or_insert_with(|| (self.rate, Vec::new()));
                    data.extend(stereo.iter().step_by(2).take(self.rate as usize / 2 - data.len()).copied());
                }
                if let Some(boundary) = boundary {
                    let frames = boundary.saturating_sub(track.frames);
                    if frames > 0 && frames < (stereo.len() / 2) as u64 {
                        track.carry = stereo.split_off(frames as usize * 2);
                    }
                }
                track.condition_stereo(&mut stereo);
                track.frames += (stereo.len() / 2) as u64;
                spread(&stereo, self.channels, &mut self.ready);
            }
            None => self.finish_current(),
        }
    }

    // the song ran out, a failed download says so unless the song was skipped, a queued song follows with no gap, otherwise the speaker plays out what's left
    fn finish_current(&mut self) {
        if let Some(track) = self.current.as_ref().filter(|t| t.buffer.failed()) {
            let skipped = track.buffer.dropped();
            self.current = None;
            if !skipped {
                self.shared.fail("The connection dropped partway through this song.".into());
            }
            return;
        }
        if self.queued.is_some() {
            if let Some(next) = self.open_queued() {
                if let Ok(mut slot) = self.shared.decoded.lock() {
                    *slot = next.session.meta.clone();
                }
                self.mark_switch(0, 0, 1.0);
                self.current = Some(next);
                return;
            }
        }
        self.current = None;
        self.shared.decoded_all.store(true, Ordering::Release);
    }

    fn open_queued(&mut self) -> Option<Track> {
        let song = self.queued.take()?.song;
        self.crossmix = CrossmixAnalysis::Waiting;
        match open(song.source.clone(), self.rate) {
            Ok(session) => Some(Track { session, buffer: song.source, gain: song.gain, duration: song.duration, frames: 0, carry: Vec::new(), release: None, vocals: song.vocals, tail: None }),
            Err(_) => None,
        }
    }

    // the speaker counts the next song from here on
    fn mark_switch(&self, start_frame: u64, length: u64, speed: f64) {
        let millis = (start_frame as f64 * 1000.0 / f64::from(self.rate)).round() as u64;
        self.shared.switch_base_ms.store(millis, Ordering::Relaxed);
        let tempo = (length << 32) | ((speed - 1.0) * 1_000_000.0).round() as u64;
        self.shared.switch_tempo.store(tempo, Ordering::Relaxed);
        self.shared.switch_at.store(self.produced(), Ordering::Release);
    }

    // both songs, mixed on equal-power curves, one chunk at a time
    fn produce_fade(&mut self) {
        if let Some(fade) = self.fade.as_ref().filter(|fade| fade.incoming_delay > 0 && fade.done == fade.incoming_delay) {
            self.mark_switch(fade.next.frames, fade.total - fade.incoming_delay, fade.incoming_speed);
        }
        let Some(fade) = &mut self.fade else { return };
        let Some(cur) = &mut self.current else {
            // nothing to fade from any more, the next song simply carries on
            if let Some(f) = self.fade.take() {
                self.current = Some(f.next);
            }
            return;
        };
        let waiting = fade.done < fade.incoming_delay;
        let end = if waiting { fade.incoming_delay } else { fade.total };
        let want = (end - fade.done).min(CHUNK as u64) as usize * 2;
        while fade.out.len() < want && !fade.out_ended {
            match cur.next_stereo(fade.out_stretch.as_mut(), (want - fade.out.len()) / 2) {
                Some(s) => fade.out.extend_from_slice(&s),
                None => fade.out_ended = true,
            }
        }
        let mut next_ended = false;
        while !waiting && fade.inc.len() < want {
            match fade.next.next_stereo(fade.in_stretch.as_mut(), (want - fade.inc.len()) / 2) {
                Some(s) => fade.inc.extend_from_slice(&s),
                None => {
                    next_ended = true;
                    break;
                }
            }
        }
        let available_out = if fade.out_ended { want } else { fade.out.len() };
        let paired = if waiting { available_out } else { available_out.min(fade.inc.len()) };
        let frames = paired.min(want) / 2;
        let mut mixed = Vec::with_capacity(frames * 2);
        for k in 0..frames {
            let frame = fade.done + k as u64;
            let a = [fade.out.get(k * 2).copied().unwrap_or(0.0), fade.out.get(k * 2 + 1).copied().unwrap_or(0.0)];
            let b = if waiting { [0.0; 2] } else { [fade.inc[k * 2], fade.inc[k * 2 + 1]] };
            let result = if let Some(effects) = &mut fade.effects {
                effects.mix(a, b)
            } else {
                let angle = frame as f32 / fade.total as f32 * FRAC_PI_2;
                let (up, down) = angle.sin_cos();
                [a[0] * down + b[0] * up, a[1] * down + b[1] * up]
            };
            mixed.extend_from_slice(&result);
        }
        fade.out.drain(..(frames * 2).min(fade.out.len()));
        if !waiting {
            fade.inc.drain(..frames * 2);
        }
        let media_delta = |speed: f64| {
            (((fade.done + frames as u64) as f64 * speed).round() - (fade.done as f64 * speed).round()) as u64
        };
        if !waiting {
            fade.next.frames += media_delta(fade.incoming_speed);
        }
        cur.frames += media_delta(fade.outgoing_speed);
        fade.done += frames as u64;
        spread(&mixed, self.channels, &mut self.ready);
        let over = fade.done >= fade.total || next_ended;
        if over {
            if let Some(mut f) = self.fade.take() {
                f.next.tail = f.effects;
                if let Some(stretch) = f.in_stretch {
                    f.next.release = Some(TempoRelease { stretch, speed: f.incoming_speed, frames: 0, extra: 0.0 });
                }
                if !f.inc.is_empty() {
                    if let Some(tail) = f.next.tail.take() {
                        f.next.tail = tail.tail(&mut f.inc);
                    }
                    f.next.frames += (f.inc.len() / 2) as u64;
                    spread(&f.inc, self.channels, &mut self.ready);
                }
                if let Ok(mut slot) = self.shared.decoded.lock() {
                    *slot = f.next.session.meta.clone();
                }
                self.current = Some(f.next);
            }
        }
    }
}

fn envelope(buffer: Arc<StreamBuffer>, start: f64, limit: f64, automatic: bool) -> Option<crossmix::Analysis> {
    let mut session = open_with_rate(buffer, (!automatic).then_some(crossmix::ANALYSIS_RATE)).ok()?;
    if start > 0.0 && !session.seek(start) {
        return None;
    }
    let max_samples = (limit * f64::from(crossmix::ANALYSIS_RATE)) as usize;
    let mut mono = Vec::new();
    let step = f64::from(session.meta.sample_rate.unwrap_or(44_100)) / f64::from(crossmix::ANALYSIS_RATE);
    let mut previous = 0.0;
    let mut position = 0.0;
    while let Some(samples) = session.next_stereo() {
        if automatic {
            for frame in samples.chunks_exact(2) {
                let pcm16 = |value: f32| (value * 32_768.0).round().clamp(-32_768.0, 32_767.0);
                let sample = (pcm16(frame[0]) + pcm16(frame[1])) / 65_536.0;
                while position <= 1.0 {
                    mono.push(previous + (sample - previous) * position as f32);
                    position += step;
                }
                position -= 1.0;
                previous = sample;
            }
        } else {
            mono.extend(samples.chunks_exact(2).map(|frame| (frame[0] + frame[1]) * 0.5));
        }
        if mono.len() >= max_samples {
            mono.truncate(max_samples);
            break;
        }
    }
    if automatic { crossmix::analyze_automatic(&mono) } else { crossmix::analyze(&mono) }
}

fn scale(stereo: &mut [f32], gain: f32) {
    if (gain - 1.0).abs() > 1e-4 {
        stereo.iter_mut().for_each(|s| *s *= gain);
    }
}

// symphonia's own decoders plus opus, built once, so a phone's opus files and webm downloads play like any other song
fn codecs() -> &'static CodecRegistry {
    static CODECS: OnceLock<CodecRegistry> = OnceLock::new();
    CODECS.get_or_init(|| {
        let mut registry = CodecRegistry::new();
        symphonia::default::register_enabled_codecs(&mut registry);
        registry.register_audio_decoder_at_tier::<symphonia_opus::OpusDecoder>(Tier::Fallback);
        registry
    })
}

pub(super) fn verify(buffer: Arc<StreamBuffer>) -> Result<(), String> {
    let mut decoder = open(buffer, 48_000)?;
    decoder.next_stereo().filter(|samples| !samples.is_empty())
        .map(|_| ()).ok_or_else(|| "The downloaded file has no playable audio.".into())
}

fn open(buffer: Arc<StreamBuffer>, out_rate: u32) -> Result<Session, String> {
    open_with_rate(buffer, Some(out_rate))
}

fn open_with_rate(buffer: Arc<StreamBuffer>, requested_rate: Option<u32>) -> Result<Session, String> {
    let failed = buffer.clone();
    let source = MediaSourceStream::new(Box::new(Reader::new(buffer)), MediaSourceStreamOptions::default());
    let mut hint = Hint::new();
    hint.with_extension("m4a");
    let format = symphonia::default::get_probe().probe(&hint, source, FormatOptions::default(), MetadataOptions::default()).map_err(|_| {
        if failed.failed() {
            "Couldn't download this song. Check your connection and try again.".to_string()
        } else {
            "This song's file looks damaged, so it can't play.".to_string()
        }
    })?;
    let track = format.default_track(TrackType::Audio).ok_or("This song has no sound in it.")?;
    let track_id = track.id;
    let params = track.codec_params.as_ref().and_then(|p| p.audio()).ok_or("This song has no sound in it.")?.clone();
    let decoder = codecs()
        .make_audio_decoder(&params, &AudioDecoderOptions::default())
        .map_err(|_| "This song comes in a format the app can't play yet.".to_string())?;
    let in_rate = params.sample_rate.unwrap_or(44_100);
    let out_rate = requested_rate.unwrap_or(in_rate);
    let channels = params.channels.as_ref().map(|c| c.count()).filter(|&n| n > 0);
    let meta = super::DecodedMeta {
        codec: Some(decoder.codec_info().short_name.to_uppercase()),
        sample_rate: params.sample_rate,
        channels,
        bit_depth: params.bits_per_sample,
        resampled_from: (in_rate != out_rate).then_some(in_rate),
        resampled_to: (in_rate != out_rate).then_some(out_rate),
    };
    let resampler = if in_rate == out_rate {
        None
    } else {
        Some(Fft::<f32>::new(in_rate as usize, out_rate as usize, CHUNK, 2, FixedSync::Input).map_err(|_| "Couldn't match the speaker's sample rate.".to_string())?)
    };
    Ok(Session { format, decoder, track: track_id, meta, resampler, pending: Vec::new(), skip: 0, scratch: Vec::new() })
}

impl Session {
    fn seek(&mut self, seconds: f64) -> bool {
        let Some(time) = Time::try_from_secs_f64(seconds.max(0.0)) else { return false };
        let Ok(seeked) = self.format.seek(SeekMode::Accurate, SeekTo::Time { time, track_id: Some(self.track) }) else { return false };
        self.skip = seeked.required_ts.get().saturating_sub(seeked.actual_ts.get()) as u64;
        self.decoder.reset();
        self.pending.clear();
        if let Some(r) = &mut self.resampler {
            r.reset();
        }
        true
    }

    // the next stretch of the song as interleaved stereo at the speaker's rate, or none at the end
    fn next_stereo(&mut self) -> Option<Vec<f32>> {
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(p)) => p,
                Ok(None) | Err(_) => return self.drain(),
            };
            if packet.track_id != self.track {
                continue;
            }
            // a damaged packet is skipped rather than ending the song
            let Ok(decoded) = self.decoder.decode(&packet) else { continue };
            let channels = decoded.spec().channels().count().max(1);
            self.scratch.clear();
            decoded.copy_to_vec_interleaved::<f32>(&mut self.scratch);
            let mut stereo = to_stereo(&self.scratch, channels);
            if self.skip > 0 {
                let drop = (self.skip as usize).min(stereo.len() / 2);
                stereo.drain(..drop * 2);
                self.skip -= drop as u64;
            }
            let out = self.resample(stereo, false);
            if !out.is_empty() {
                return Some(out);
            }
        }
    }

    // whatever the resampler is still holding once the song has run out
    fn drain(&mut self) -> Option<Vec<f32>> {
        if self.resampler.is_none() || self.pending.is_empty() {
            return None;
        }
        let out = self.resample(Vec::new(), true);
        (!out.is_empty()).then_some(out)
    }

    fn resample(&mut self, stereo: Vec<f32>, last: bool) -> Vec<f32> {
        let Some(resampler) = &mut self.resampler else { return stereo };
        self.pending.extend_from_slice(&stereo);
        let mut out = Vec::new();
        let mut chunk_out = vec![0.0f32; resampler.output_frames_max() * 2];
        while self.pending.len() >= CHUNK * 2 || (last && !self.pending.is_empty()) {
            let frames = (self.pending.len() / 2).min(CHUNK);
            let mut input = self.pending[..frames * 2].to_vec();
            // the final short chunk is padded with silence because the resampler only takes whole chunks
            input.resize(CHUNK * 2, 0.0);
            let Ok(input_adapter) = InterleavedSlice::new(&input, 2, CHUNK) else { break };
            let out_frames = resampler.output_frames_max();
            let Ok(mut output_adapter) = InterleavedSlice::new_mut(&mut chunk_out, 2, out_frames) else { break };
            let Ok((_, produced)) = resampler.process_into_buffer(&input_adapter, &mut output_adapter, None) else { break };
            out.extend_from_slice(&chunk_out[..produced * 2]);
            self.pending.drain(..frames * 2);
        }
        out
    }
}

fn to_stereo(samples: &[f32], channels: usize) -> Vec<f32> {
    match channels {
        2 => samples.to_vec(),
        1 => samples.iter().flat_map(|s| [*s, *s]).collect(),
        n => samples.chunks(n).flat_map(|f| [f[0], f[1]]).collect(),
    }
}

// stereo laid out for however many channels the speaker has, left and right first and any others silent
fn spread(stereo: &[f32], channels: usize, out: &mut Vec<f32>) {
    if channels == 2 {
        out.extend_from_slice(stereo);
        return;
    }
    for frame in stereo.chunks(2) {
        match channels {
            1 => out.push((frame[0] + frame[1]) * 0.5),
            _ => {
                out.push(frame[0]);
                out.push(frame[1]);
                out.extend(std::iter::repeat_n(0.0, channels - 2));
            }
        }
    }
}

#[cfg(test)]
pub(crate) fn reference_pcm(buffer: Arc<StreamBuffer>) -> Vec<i16> {
    let mut session = open(buffer, 48000).unwrap();
    let mut pcm = Vec::new();
    while let Some(chunk) = session.next_stereo() {
        pcm.extend(chunk.iter().step_by(2).map(|sample| (sample * 32768.0).round() as i16));
    }
    pcm
}