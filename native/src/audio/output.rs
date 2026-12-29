// the speaker, the system calls this for every few milliseconds of sound and it hands over whatever's queued in the ring

use super::Shared;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use rtrb::Consumer;
use std::sync::atomic::Ordering;
use std::sync::Arc;

// how many samples a pause or resume fades over, so the sound never stops or starts with a click
const FADE_FRAMES: f32 = 480.0;

#[cfg(all(target_os = "linux", target_endian = "little"))]
#[path = "pulse.rs"]
mod pulse;

#[cfg(target_os = "linux")]
#[path = "alsa_default.rs"]
mod alsa_default;

pub(crate) struct Output {
    // never read, only held, since the sound stops the moment the stream is dropped
    #[cfg(target_os = "linux")]
    _alsa: Option<alsa_default::Stream>,
    _stream: Option<cpal::Stream>,
    #[cfg(all(target_os = "linux", target_endian = "little"))]
    _pulse: Option<pulse::Stream>,
    pub rate: u32,
    pub channels: usize,
    // which device this plays on, so a change of default output can be followed
    pub device: Option<cpal::DeviceId>,
    pub device_name: Option<String>,
}

// a speaker someone can pick, its id as text so it keeps in the settings, and its name
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputChoice {
    pub id: String,
    pub name: String,
}

// the system's current default output, to compare against the one in use
pub(crate) fn default_device() -> Option<cpal::DeviceId> {
    cpal::default_host().default_output_device().and_then(|d| d.id().ok())
}

// every speaker the system has right now, slow on some linux setups so it's never asked from a frame
pub fn devices() -> Vec<OutputChoice> {
    let Ok(found) = cpal::default_host().output_devices() else { return Vec::new() };
    found
        .filter_map(|d| {
            let id = d.id().ok()?.to_string();
            let name = d.description().ok().map(|n| n.name().to_string()).unwrap_or_else(|| id.clone());
            Some(OutputChoice { id, name })
        })
        .collect()
}

// the picked speaker when it's plugged in, otherwise the system's default one
fn pick(host: &cpal::Host, preferred: Option<&str>) -> Option<cpal::Device> {
    let chosen = preferred.and_then(|p| p.parse::<cpal::DeviceId>().ok()).and_then(|id| host.device_by_id(&id));
    chosen.or_else(|| host.default_output_device())
}

// true when the picked speaker is plugged in, so a player on the default one can move back to it
pub(crate) fn has_device(id: &str) -> bool {
    id.parse::<cpal::DeviceId>().ok().is_some_and(|id| cpal::default_host().device_by_id(&id).is_some())
}

// the picked or default output device at its own rate, so the system never switches the hardware's rate under other apps
pub(crate) fn open(shared: Arc<Shared>, preferred: Option<&str>, mut make_ring: impl FnMut(u32, usize) -> Consumer<f32>) -> Result<Output, String> {
    let host = cpal::default_host();
    let device = pick(&host, preferred).ok_or("There's no sound output on this computer.")?;
    #[cfg(all(target_os = "linux", target_endian = "little"))]
    if preferred.is_none() && (std::env::var_os("PULSE_SERVER").is_some() ||
        std::env::var_os("XDG_RUNTIME_DIR").is_some_and(|p| std::path::PathBuf::from(p).join("pulse/native").exists())) {
        let render = renderer(shared.clone(), make_ring(48000, 2), 48000, 2);
        if let Some(stream) = pulse::open(shared.clone(), render) {
            return Ok(Output { _alsa: None, _stream: None, _pulse: Some(stream), rate: 48000, channels: 2,
                device: device.id().ok(), device_name: device.description().ok().map(|d| d.name().to_string()) });
        }
        crate::diag::log("PulseAudio unavailable, using ALSA");
    }
    #[cfg(target_os = "linux")]
    if preferred.is_none() {
        match alsa_default::open(shared.clone(), &mut make_ring) {
            Ok((stream, rate)) => return Ok(Output {
                _stream: None, _alsa: Some(stream),
                #[cfg(target_endian = "little")]
                _pulse: None,
                rate, channels: 2, device: device.id().ok(),
                device_name: device.description().ok().map(|d| d.name().to_string()),
            }),
            Err(e) => crate::diag::log(&format!("ALSA default unavailable, trying CPAL: {e}")),
        }
    }
    let first = match open_on(&device, shared.clone(), &mut make_ring, cfg!(target_os = "linux")) {
        Ok(output) => return Ok(output),
        Err(e) => e,
    };
    // windows' follow-the-default device can refuse while a bluetooth output is still settling, and the same endpoint opened directly often works
    match default_device().and_then(|id| host.device_by_id(&id)) {
        Some(direct) => open_on(&direct, shared, &mut make_ring, false).map_err(|_| first),
        None => Err(first),
    }
}

// what went wrong goes in the log with the device's name, the message people see stays plain
fn refused(device: &cpal::Device, step: &str, error: impl std::fmt::Display, message: &str) -> String {
    let name = device.description().ok().map(|d| d.name().to_string()).unwrap_or_else(|| "?".into());
    crate::diag::log(&format!("sound output {name}: {step} failed: {error}"));
    message.to_string()
}

fn open_on(device: &cpal::Device, shared: Arc<Shared>, make_ring: &mut impl FnMut(u32, usize) -> Consumer<f32>, fixed_period: bool) -> Result<Output, String> {
    let supported = device
        .default_output_config()
        .map_err(|e| refused(device, "config", e, "Couldn't use the sound output. Check your speakers or headphones."))?;
    let rate = supported.sample_rate();
    let channels = supported.channels() as usize;
    let mut config = supported.config();
    // An explicit period avoids the second ALSA hw_params negotiation on startup.
    if fixed_period {
        let frames = (rate / 40).next_power_of_two();
        config.buffer_size = cpal::BufferSize::Fixed(match *supported.buffer_size() {
            cpal::SupportedBufferSize::Range { min, max } => frames.clamp(min, max),
            _ => frames,
        });
    }
    // ALSA plugins such as dmix may only reveal the actual period constraint
    // after format, channels and rate are set. Retry on this same PCM, with
    // the driver's own period and buffer, before considering another device.
    let mut build = |config| {
        let ring = make_ring(rate, channels);
        let mut render = renderer(shared.clone(), ring, rate, channels);
        let callback = move |out: &mut [f32], _: &cpal::OutputCallbackInfo| render(out);
        // a device unplugged or switched off ends the stream, and the player rebuilds it on the next frame
        let lost = shared.clone();
        let errors = move |e: cpal::Error| {
            // CPAL prepares ALSA again after an underrun. The watchdog still detects a stalled stream.
            #[cfg(target_os = "linux")]
            if e.kind() == cpal::ErrorKind::Xrun {
                crate::diag::log(&format!("audio underrun, recovering: {e}"));
                return;
            }
            if !lost.lost.swap(true, Ordering::AcqRel) {
                crate::diag::log(&format!("sound output stream error: {e}"));
            }
        };
        device.build_output_stream::<f32, _, _>(config, callback, errors, None)
    };
    let stream = match build(config) {
        Err(e) if fixed_period && e.kind() == cpal::ErrorKind::UnsupportedConfig => {
            crate::diag::log("ALSA: negotiating period and buffer with the device");
            build(supported.config())
        }
        result => result,
    }
    .map_err(|e| refused(device, "open", e, "Couldn't open the sound output. Check your speakers or headphones."))?;
    stream.play().map_err(|e| refused(device, "start", e, "Couldn't start the sound output. Check your speakers or headphones."))?;
    let device_name = device.description().ok().map(|d| d.name().to_string());
    Ok(Output { _stream: Some(stream),
        #[cfg(target_os = "linux")]
        _alsa: None,
        #[cfg(all(target_os = "linux", target_endian = "little"))]
        _pulse: None, rate, channels, device: device.id().ok(), device_name })
}

// Empty callbacks continue while the next stream is being opened. Consume
// the decoder's EOF once, even if the UI has already taken the event.
fn signal_drained(shared: &Shared) {
    if shared.decoded_all.swap(false, Ordering::AcqRel) {
        shared.ended.store(true, Ordering::Release);
    }
}

#[test]
fn one_end_event_per_decoded_track() {
    let shared = Shared::default();
    for _ in 0..3 {
        shared.decoded_all.store(true, Ordering::Release);
        signal_drained(&shared);
        assert!(shared.ended.swap(false, Ordering::AcqRel));
        for _ in 0..12 {
            signal_drained(&shared);
            assert!(!shared.ended.swap(false, Ordering::AcqRel));
        }
    }
}

fn renderer(shared: Arc<Shared>, mut ring: Consumer<f32>, rate: u32, channels: usize) -> impl FnMut(&mut [f32]) + Send {
    let mut level = 0.0f32;
    let mut gain = 1.0f32;
    let mut equalizer = super::eq::Equalizer::new(rate, channels);
    let mut effects = super::effects::Effects::new(rate, channels);
    // frames taken out of the ring since it was made, played or dropped, matching the decoder's count of frames put in
    let mut consumed: u64 = 0;
    let mut source_phase = 0.0_f64;
    let mut low = 0.0_f32;
    let mut upper_mid = 0.0_f32;
    let smoothing = |hz: f32| 1.0 - (-std::f32::consts::TAU * hz / rate as f32).exp();
    let low_step = smoothing(180.0);
    let mid_step = smoothing(2500.0);
    let mut meters = [0.0_f32; 4];

    let callback_shared = shared.clone();
    move |out: &mut [f32]| {
        let shared = &callback_shared;
        shared.beats.fetch_add(1, Ordering::Relaxed);
        let ch = channels.max(1);
        if shared.flush.load(Ordering::Acquire) {
            let queued = ring.slots();
            if let Ok(chunk) = ring.read_chunk(queued) {
                chunk.commit_all();
            }
            consumed += (queued / ch) as u64;
            shared.played.store(0, Ordering::Release);
            shared.active_tempo.store(0, Ordering::Release);
            source_phase = 0.0;
            effects.clear_room();
            shared.flush.store(false, Ordering::Release);
        }
        let frames = out.len() / ch;
        let paused = shared.paused.load(Ordering::Acquire);
        // a paused speaker that has already faded out takes nothing from the ring, so the song waits where it was
        if paused && level <= 0.0 {
            out.fill(0.0);
            shared.theme_audio.store(0, Ordering::Relaxed);
            meters = [0.0; 4];
            return;
        }
        let target_gain = f32::from_bits(shared.gain.load(Ordering::Acquire));
        let mono = shared.mono.load(Ordering::Relaxed);
        let reverb = f32::from_bits(shared.reverb_mix.load(Ordering::Relaxed));
        let eight_d = super::EightDSettings::unpack(shared.eight_d.load(Ordering::Relaxed));
        let effects_active = effects.active(mono, reverb, eight_d);
        let available = (ring.slots() / ch) * ch;
        let rate = f64::from(f32::from_bits(shared.playback_rate.load(Ordering::Relaxed)));
        let needed = ((source_phase + frames as f64 * rate).ceil() as usize + 1).saturating_mul(ch);
        let read = available.min(needed);
        let step_level = if paused { -1.0 / FADE_FRAMES } else { 1.0 / FADE_FRAMES };
        let step_gain = (target_gain - gain) / frames.max(1) as f32;
        let mut n = 0;
        let mut taken = 0;
        if let Ok(chunk) = ring.read_chunk(read) {
            let (a, b) = chunk.as_slices();
            let source_frames = read / ch;
            let eof = shared.decoded_all.load(Ordering::Acquire);
            let sample = |index: usize| if index < a.len() { a[index] } else { b[index - a.len()] };
            let measure = shared.measure_theme_audio.load(Ordering::Relaxed);
            let mut energy = [0.0_f32; 4];
            for frame in out[..frames * ch].chunks_exact_mut(ch) {
                let index = source_phase as usize;
                let fraction = source_phase.fract() as f32;
                if index >= source_frames || (!eof && fraction > 0.0 && index + 1 == source_frames) {
                    break;
                }
                let next = (index + 1).min(source_frames - 1);
                level = (level + step_level).clamp(0.0, 1.0);
                gain += step_gain;
                for (channel, target) in frame.iter_mut().enumerate() {
                    let from = sample(index * ch + channel);
                    let to = sample(next * ch + channel);
                    let input = from + (to - from) * fraction;
                    if measure && channel == 0 {
                        low += low_step * (input - low);
                        upper_mid += mid_step * (input - upper_mid);
                        for (sum, band) in energy.iter_mut().zip([low, upper_mid - low, input - upper_mid, input]) {
                            *sum += band * band;
                        }
                    }
                    *target = if effects_active { input } else { input * level * gain };
                }
                if effects_active {
                    effects.process_frame(frame, mono, reverb, eight_d);
                    for target in frame {
                        *target = *target * level * gain;
                    }
                }
                source_phase += rate;
                n += ch;
            }
            if measure {
                for (meter, sum) in meters.iter_mut().zip(energy) {
                    let rms = (sum / frames.max(1) as f32).sqrt();
                    *meter += ((rms * 3.0).min(1.0) - *meter) * 0.45;
                }
                shared.theme_audio.store(u32::from_le_bytes(meters.map(|v| (v * 255.0) as u8)), Ordering::Relaxed);
            } else {
                meters = [0.0; 4];
                shared.theme_audio.store(0, Ordering::Relaxed);
            }
            taken = (source_phase as usize).min(source_frames) as u64;
            source_phase -= taken as f64;
            chunk.commit(taken as usize * ch);
        }
        equalizer.process(&shared.eq, &mut out[..n]);
        out[n..].fill(0.0);
        gain = target_gain;
        // the next song starts somewhere in these frames, and from there on the position counts it
        let switch_at = shared.switch_at.load(Ordering::Acquire);
        if switch_at != u64::MAX && consumed + taken >= switch_at {
            shared.switch_at.store(u64::MAX, Ordering::Release);
            shared.base_ms.store(shared.switch_base_ms.load(Ordering::Relaxed), Ordering::Release);
            shared.active_tempo.store(shared.switch_tempo.load(Ordering::Relaxed), Ordering::Release);
            shared.played.store(consumed + taken - switch_at, Ordering::Release);
            shared.switched.store(true, Ordering::Release);
        } else {
            shared.played.fetch_add(taken, Ordering::AcqRel);
        }
        consumed += taken;
        if n < out.len() && shared.decoded_all.load(Ordering::Acquire) && ring.is_empty() {
            signal_drained(shared);
        }
    }
}

#[cfg(all(target_os = "linux", target_endian = "little"))]
impl Output {
    pub(super) fn uses_pulse(&self) -> bool { self._pulse.is_some() }
}
