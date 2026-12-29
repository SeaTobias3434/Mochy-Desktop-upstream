use super::crossmix_style::{ramp, Deck, Params, Style, OPEN_HZ};
use super::eq::{Band, BandKind, Coeffs, State};
use std::f32::consts::TAU;

#[derive(Default)]
struct SampleHistory {
    samples: Vec<[f32; 2]>,
    cursor: u64,
}

impl SampleHistory {
    fn new(capacity: usize) -> Self {
        Self {
            samples: vec![[0.0; 2]; capacity],
            cursor: 0,
        }
    }

    fn push(&mut self, frame: [f32; 2]) {
        if !self.samples.is_empty() {
            let index = self.cursor as usize % self.samples.len();
            self.samples[index] = frame;
            self.cursor += 1;
        }
    }

    fn read(&self, position: f64) -> [f32; 2] {
        let get = |index: u64| {
            if index >= self.cursor || self.cursor - index > self.samples.len() as u64 {
                [0.0; 2]
            } else {
                self.samples[index as usize % self.samples.len()]
            }
        };
        if self.samples.is_empty() || position < 0.0 {
            return [0.0; 2];
        }
        let index = position as u64;
        let t = position.fract() as f32;
        let (a, b) = (get(index), get(index + 1));
        std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t)
    }

    fn delayed(&self, frames: f32) -> [f32; 2] {
        self.read(self.cursor as f64 - f64::from(frames))
    }
}

struct Room {
    reflections: [SampleHistory; 4],
    delays: [f32; 4],
    low: [[f32; 2]; 4],
}

impl Room {
    fn new(rate: f32) -> Self {
        let delays = [29.7, 37.1, 41.1, 43.7].map(|ms| (ms * rate / 1_000.0).round());
        Self {
            reflections: delays.map(|n| SampleHistory::new(n as usize + 2)),
            delays,
            low: [[0.0; 2]; 4],
        }
    }

    fn mix(&mut self, input: [f32; 2], size: f32, freeze: f32) -> [f32; 2] {
        let mut wet = [0.0; 2];
        let feedback = (0.38 + size * 0.26) * (1.0 - freeze) + 0.94 * freeze;
        for (i, echo) in self.reflections.iter_mut().enumerate() {
            let reflected = echo.delayed(self.delays[i]);
            let mut feed = [0.0; 2];
            for ch in 0..2 {
                self.low[i][ch] += (reflected[ch ^ (i % 2)] - self.low[i][ch]) * 0.4;
                feed[ch] = input[ch] * (1.0 - feedback) + self.low[i][ch] * feedback;
                wet[ch] += reflected[ch] * 0.25;
            }
            echo.push(feed);
        }
        wet
    }
}

#[derive(Default)]
struct StereoFilter {
    coeffs: Option<Coeffs>,
    state: [State; 2],
}

impl StereoFilter {
    fn run(&mut self, frame: [f32; 2]) -> [f32; 2] {
        self.coeffs.map_or(frame, |c| {
            std::array::from_fn(|ch| self.state[ch].process(c, frame[ch]))
        })
    }
}

struct DeckHistory {
    history: SampleHistory,
    mode: Deck,
    playhead: f64,
}

impl DeckHistory {
    fn frame(&mut self, input: [f32; 2], p: Params, beat: f32, frames_per_beat: f32) -> [f32; 2] {
        let at = self.history.cursor as f64;
        self.history.push(input);
        if p.deck != self.mode {
            self.mode = p.deck;
            self.playhead = at;
        }
        let position = match p.deck {
            Deck::Live => return input,
            Deck::Loop => {
                let progress = (beat - p.deck_mark).max(0.0);
                at - f64::from((progress - progress.rem_euclid(p.deck_amount)) * frames_per_beat)
            }
            Deck::SpinBack => {
                self.playhead -= f64::from(0.7 + 4.0 * p.deck_amount);
                self.playhead
            }
            Deck::TapeStop => {
                self.playhead += f64::from((1.0 - p.deck_amount).powi(2));
                self.playhead
            }
        };
        let sample = self.history.read(position);
        // Enter deck effects and restart shortened loops without a discontinuity.
        let blend = match p.deck {
            Deck::Loop => {
                let phase = (beat - p.deck_mark).max(0.0).rem_euclid(p.deck_amount);
                ramp(phase, 0.0, 0.008) * (1.0 - ramp(phase, p.deck_amount - 0.008, p.deck_amount))
            }
            _ => ramp(p.deck_amount, 0.0, 0.02),
        };
        std::array::from_fn(|ch| input[ch] + (sample[ch] - input[ch]) * blend)
    }
}

struct Lane {
    high: StereoFilter,
    low: StereoFilter,
    shelves: [StereoFilter; 3],
    bass: StereoFilter,
    noise_filter: StereoFilter,
    deck: Option<DeckHistory>,
    echo: SampleHistory,
    echo_damped: [f32; 2],
    flanger: SampleHistory,
    room: Option<Room>,
    random: u32,
    gate: f32,
    crushed: [f32; 2],
}

impl Lane {
    fn new(style: Style, outgoing: bool, rate: f32) -> Self {
        let deck = outgoing
            && matches!(
                style,
                Style::Backspin
                    | Style::RewindWash
                    | Style::TapeStop
                    | Style::PowerDown
                    | Style::LoopRoll
            );
        let echo = outgoing
            && matches!(
                style,
                Style::EchoOut | Style::DubThrow | Style::ThunderDrop | Style::StutterGate
            );
        let room = matches!(style, Style::ReverbWash)
            || outgoing && matches!(style, Style::DubThrow | Style::RewindWash | Style::PowerDown
                | Style::RiserBuild | Style::Downlifter | Style::SpatialOrbit | Style::VocalHandoff
                | Style::BreakdownBridge | Style::FarAway | Style::Dampen | Style::ThunderDrop | Style::HighPassLift);
        Self {
            high: StereoFilter::default(),
            low: StereoFilter::default(),
            shelves: std::array::from_fn(|_| StereoFilter::default()),
            bass: StereoFilter {
                coeffs: Some(Coeffs::cut(200.0, rate, 0.707, false)),
                state: [State::default(); 2],
            },
            noise_filter: StereoFilter::default(),
            deck: deck.then(|| DeckHistory {
                history: SampleHistory::new((rate * 9.0) as usize),
                mode: Deck::Live,
                playhead: 0.0,
            }),
            echo: if echo {
                SampleHistory::new((rate * 2.0) as usize + 2)
            } else {
                SampleHistory::default()
            },
            echo_damped: [0.0; 2],
            flanger: if matches!(style, Style::PhaserGlide) {
                SampleHistory::new((rate * 0.020) as usize + 2)
            } else {
                SampleHistory::default()
            },
            room: room.then(|| Room::new(rate)),
            random: 0x4855_17cb,
            gate: 1.0,
            crushed: [0.0; 2],
        }
    }

    fn tune(&mut self, p: Params, rate: f32) {
        self.high.coeffs =
            (p.high_cut_hz < OPEN_HZ).then(|| Coeffs::cut(p.high_cut_hz, rate, p.resonance, false));
        self.low.coeffs =
            (p.low_cut_hz > 0.0).then(|| Coeffs::cut(p.low_cut_hz, rate, p.resonance, true));
        self.noise_filter.coeffs =
            (p.noise_level > 0.0).then(|| Coeffs::cut(p.noise_hz, rate, 0.85, false));
        for (filter, (kind, freq, gain)) in self.shelves.iter_mut().zip([
            (BandKind::LowShelf, 190.0, p.low_band),
            (BandKind::Peak, 1_100.0, p.mid_band),
            (BandKind::HighShelf, 4_500.0, p.high_band),
        ]) {
            filter.coeffs = Coeffs::design(
                &Band {
                    kind,
                    freq,
                    gain_db: 20.0 * gain.max(0.064).log10(),
                    q: 0.65,
                    enabled: true,
                },
                rate,
            );
        }
    }

    fn render(
        &mut self,
        mut dry: [f32; 2],
        p: Params,
        beat: f32,
        time: &MixTime,
    ) -> ([f32; 2], [f32; 2]) {
        if let Some(deck) = &mut self.deck {
            dry = deck.frame(dry, p, beat, time.frames_per_beat);
        }
        dry = self.high.run(self.low.run(dry));
        for shelf in &mut self.shelves {
            dry = shelf.run(dry);
        }
        if p.bass_cut > 0.0 {
            let bass = self.bass.run(dry);
            dry = std::array::from_fn(|ch| dry[ch] - p.bass_cut * bass[ch]);
        }
        if p.crush > 0.0 {
            let steps = 2.0_f32.powf(16.0 - 12.0 * p.crush);
            if time.frame % (1.0 + 14.0 * p.crush) as u64 == 0 {
                self.crushed = dry.map(|sample| (sample * steps).round() / steps);
            }
            dry = std::array::from_fn(|ch| dry[ch] + (self.crushed[ch] - dry[ch]) * p.crush);
        }
        if !self.flanger.samples.is_empty() {
            let phase = time.frame as f32 / time.rate * p.flanger_rate_hz * TAU;
            let delayed = self
                .flanger
                .delayed(time.rate * (0.004 + 0.003 * phase.sin()));
            self.flanger.push(dry);
            dry = std::array::from_fn(|ch| {
                dry[ch] * (1.0 - p.flanger_mix * 0.3) + delayed[ch] * p.flanger_mix * 0.65
            });
        }
        if p.noise_level > 0.0 {
            self.random = self
                .random
                .wrapping_mul(1_664_525)
                .wrapping_add(1_013_904_223);
            let noise = self.random as f32 / u32::MAX as f32 * 2.0 - 1.0;
            let noise = self.noise_filter.run([noise; 2]);
            dry = std::array::from_fn(|ch| dry[ch] + p.noise_level * noise[ch]);
        }
        let step = (beat * p.gate_division).rem_euclid(1.0);
        let gate_target = if step < p.gate_duty {
            1.0
        } else {
            1.0 - p.gate_depth
        };
        self.gate += (gate_target - self.gate) * 0.08;
        let mid = (dry[0] + dry[1]) * 0.5;
        let side = (dry[0] - dry[1]) * 0.5 * p.width;
        let pan = (p.pan + p.orbit * (beat * TAU / p.orbit_beats).sin()).clamp(-1.0, 1.0);
        dry = [
            (mid + side) * (1.0 - pan.max(0.0)),
            (mid - side) * (1.0 + pan.min(0.0)),
        ];
        dry = dry.map(|sample| sample * self.gate);

        let mut wet = [0.0; 2];
        if !self.echo.samples.is_empty() {
            let delayed = self.echo.delayed(
                (p.echo_beats * time.frames_per_beat).min(self.echo.samples.len() as f32 - 2.0),
            );
            let mut feedback = [0.0; 2];
            for ch in 0..2 {
                let tap = if p.echo_ping_pong {
                    delayed[1 - ch]
                } else {
                    delayed[ch]
                };
                self.echo_damped[ch] += (tap - self.echo_damped[ch]) * (0.05 + 0.7 * p.echo_tone);
                feedback[ch] = dry[ch] * p.echo_send + self.echo_damped[ch] * p.echo_feedback;
                wet[ch] = delayed[ch] * 0.55;
            }
            self.echo.push(feedback);
        }
        if let Some(room) = &mut self.room {
            let reverb = room.mix(
                dry.map(|sample| sample * p.reverb_send),
                p.reverb_size,
                p.reverb_freeze,
            );
            wet = std::array::from_fn(|ch| wet[ch] + reverb[ch] * 0.75);
        }
        (dry, wet)
    }
}

struct MixTime {
    frame: u64,
    rate: f32,
    frames_per_beat: f32,
}

pub(super) struct MixEffects {
    time: MixTime,
    style: Style,
    length: f32,
    swap: f32,
    total: u64,
    out: Lane,
    incoming: Lane,
    voice_yield: f32,
}

impl MixEffects {
    pub(super) fn new(
        style: Style,
        rate: u32,
        dry_frames: u64,
        total: u64,
        beat_seconds: f64,
        voice_yield: f32,
    ) -> Self {
        let rate = rate as f32;
        let frames_per_beat = (beat_seconds as f32 * rate).max(1.0);
        let length = dry_frames as f32 / frames_per_beat;
        let swap = if style.enters_at_end() {
            length
        } else {
            length - 8.0_f32.min(length / 2.0)
        };
        Self {
            time: MixTime {
                frame: 0,
                rate,
                frames_per_beat,
            },
            style,
            length,
            swap,
            total,
            out: Lane::new(style, true, rate),
            incoming: Lane::new(style, false, rate),
            voice_yield,
        }
    }

    pub(super) fn mix(&mut self, outgoing: [f32; 2], incoming: [f32; 2]) -> [f32; 2] {
        let (a, b, beat) = self.params();
        if self.time.frame % 32 == 0 {
            self.out.tune(a, self.time.rate);
            self.incoming.tune(b, self.time.rate);
        }
        let (out, out_wet) = self.out.render(outgoing, a, beat, &self.time);
        let (inc, in_wet) = self.incoming.render(incoming, b, beat, &self.time);
        let normalization = (a.gain.powi(2) + b.gain.powi(2)).max(1.0).sqrt();
        // End with untouched incoming audio, including for styles with a longer filter return on Android.
        let release = (self.time.frames_per_beat * 0.2) as u64;
        let end = self.total.saturating_sub(self.time.frame);
        let settle = 1.0 - end.min(release) as f32 / release.max(1) as f32;
        self.time.frame += 1;
        std::array::from_fn(|ch| {
            let processed = (out[ch] * a.gain + inc[ch] * b.gain) / normalization;
            processed * (1.0 - settle)
                + incoming[ch] * settle
                + out_wet[ch]
                + in_wet[ch] * (1.0 - settle)
        })
    }

    fn params(&self) -> (Params, Params, f32) {
        let beat = self.time.frame as f32 / self.time.frames_per_beat;
        let mut out = self.style.evaluate(true, beat, self.length, self.swap, 0);
        let mut incoming = self.style.evaluate(false, beat, self.length, self.swap, 0);
        if !self.style.enters_at_end() {
            out.yield_voice(true, beat, self.length, self.swap, self.voice_yield);
            incoming.yield_voice(false, beat, self.length, self.swap, self.voice_yield);
        }
        (out, incoming, beat)
    }

    pub(super) fn tail(mut self, audio: &mut [f32]) -> Option<Self> {
        let tail_frames = (self.style.tail_beats() as f32 * self.time.frames_per_beat) as u64;
        let end = self.total + tail_frames;
        for stereo in audio.chunks_exact_mut(2) {
            if self.time.frame >= end {
                return None;
            }
            let (mut out, _, beat) = self.params();
            out.echo_send = 0.0;
            out.reverb_send = 0.0;
            let (_, wet) = self.out.render([0.0; 2], out, beat, &self.time);
            let fade = (end - self.time.frame).min(256) as f32 / 256.0;
            stereo[0] += wet[0] * fade;
            stereo[1] += wet[1] * fade;
            self.time.frame += 1;
        }
        (tail_frames > 0 && self.time.frame < end).then_some(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_style_renders_audio_and_releases_into_the_dry_track() {
        let rate = 8_000;
        let length = 16_000;
        for style in Style::ALL {
            let total = if style.enters_at_end() { length + 4_000 } else { length };
            let mut effects = MixEffects::new(style, rate, length, total, 0.25, 0.6);
            let mut energy = 0.0;
            let mut last = [0.0; 2];
            for frame in 0..total {
                let sample = (TAU * 240.0 * frame as f32 / rate as f32).sin() * 0.2;
                let outgoing = if frame < length { [sample; 2] } else { [0.0; 2] };
                let incoming = if !style.enters_at_end() || frame >= length { [0.1, -0.1] } else { [0.0; 2] };
                last = effects.mix(outgoing, incoming);
                assert!(last.iter().all(|x| x.is_finite() && x.abs() < 2.0), "{style:?}: {last:?}");
                energy += last.iter().map(|x| x * x).sum::<f32>();
            }
            assert!(energy > 1.0 && last[0] > -0.3, "{style:?}: {energy}, {last:?}");
        }
    }
}
