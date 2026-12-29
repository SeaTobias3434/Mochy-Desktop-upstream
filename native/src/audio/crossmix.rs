use super::crossmix_style::Style;
use rustfft::{num_complex::Complex32, FftPlanner};

// Match the Android analyzer's sample rate, Hann window and spectral flux bands.
pub(super) const ANALYSIS_RATE: u32 = 22_050;
const FRAME_SIZE: usize = 1024;
const HOP_SIZE: usize = 256;
const WINDOWS_PER_SECOND: f64 = ANALYSIS_RATE as f64 / HOP_SIZE as f64;
pub(super) const AUTO_UNMATCHED_SECONDS: f64 = 8.5;
pub(super) const AUTO_TRACK_SECONDS: f64 = 900.0;
pub(crate) const AUTO_ANALYSIS_LEAD_SECONDS: f32 = 24.0;
const MIN_BEAT_CONFIDENCE: f64 = 0.35;
// Android skips CrossMix below this duration. Desktop already blends shorter
// tracks when an overlap fits, even if a full Android beat count does not.
const ANDROID_MIN_TRACK_SECONDS: f64 = 45.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Options {
    pub length: u32,
    pub tempo: u32,
    pub always_mix: bool,
    pub stunts: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self { length: 1, tempo: 2, always_mix: true, stunts: true }
    }
}

impl Options {
    pub fn pack(self) -> u32 {
        self.length.min(2) | (self.tempo.min(2) << 2)
            | (u32::from(self.always_mix) << 4) | (u32::from(self.stunts) << 5)
    }

    pub fn unpack(value: u32) -> Self {
        Self { length: (value & 3).min(2), tempo: ((value >> 2) & 3).min(2), always_mix: value & 16 != 0, stunts: value & 32 != 0 }
    }

    pub(super) fn scale(self) -> f64 {
        [0.6, 1.0, 1.5][self.length as usize]
    }

    fn max_speed_up(self) -> f64 {
        [0.003, 0.04, 0.10][self.tempo as usize]
    }

    pub(super) fn fallback_style(self) -> Style {
        if self.always_mix { Style::FilterSweep } else { Style::Dampen }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Plan {
    pub start: f64,
    pub seconds: f64,
    pub incoming_start: f64,
    pub beat_aligned: bool,
    pub seamless: bool,
    pub incoming_speed: f64,
    pub outgoing_speed: f64,
    pub style: Style,
    pub beat_seconds: f64,
    pub voice_yield: f32,
}

struct BeatGrid {
    period: f64,
    phase: f64,
    downbeat: Option<usize>,
}

pub(super) struct Analysis {
    rms: Vec<f32>,
    flux: Vec<f64>,
    key: Option<Key>,
    voice: Vec<f32>,
    rhythm: Option<AutoRhythm>,
}

struct AutoRhythm {
    tempo: Tempo,
    energy: f32,
    timeline: BeatTimeline,
}

// Android evaluates Acrobatics against the energy of the songs, rather than
// comparing an intro to an outro. Those sections often differ even between
// two songs with the same overall energy.
fn song_energy(track: &Analysis, onset: &[f64]) -> f32 {
    let mut levels = track.rms.clone();
    levels.sort_unstable_by(f32::total_cmp);
    let loud = &levels[levels.len() * 2 / 5..];
    let square = loud.iter().map(|&level| f64::from(level * level)).sum::<f64>() / loud.len().max(1) as f64;
    let loudness = ((10.0 * (square + 1e-12).log10() + 30.0) / 22.0).clamp(0.0, 1.0);
    let peak = onset.iter().copied().fold(0.0, f64::max);
    let hits = onset.iter().filter(|&&value| value > peak * 0.3).count() as f64;
    let density = (hits * WINDOWS_PER_SECOND / (6.0 * onset.len().max(1) as f64)).min(1.0);
    (loudness * 0.65 + density * 0.35) as f32
}

struct Tempo {
    period_frames: f64,
    confidence: f64,
}

struct BeatTimeline {
    beats: Vec<f64>,
}

impl BeatTimeline {
    // Use the same onset-chain cost and sub-frame correction as Android. A
    // fitted pulse near the overlap can differ from the song's overall BPM.
    fn track(onsets: &[f64], tempo: &Tempo) -> Self {
        let peak = onsets.iter().copied().fold(0.0, f64::max);
        if peak <= 0.0 {
            return Self { beats: Vec::new() };
        }
        let period = tempo.period_frames;
        let shortest = (period / 2.0).round().max(1.0) as usize;
        let longest = (period * 2.0).round() as usize;
        let cost: Vec<_> = (0..=longest).map(|gap| {
            if gap == 0 { 0.0 } else { -400.0 * (gap as f64 / period).ln().powi(2) }
        }).collect();
        let mut score = vec![0.0; onsets.len()];
        let mut back = vec![None; onsets.len()];
        for (i, &onset) in onsets.iter().enumerate() {
            let mut best = 0.0;
            if i >= shortest {
                for previous in i.saturating_sub(longest)..=i - shortest {
                    let total = score[previous] + cost[i - previous];
                    if total > best {
                        best = total;
                        back[i] = Some(previous);
                    }
                }
            }
            score[i] = onset / peak + best;
        }
        let mut cursor = (onsets.len().saturating_sub(period.round() as usize)..onsets.len())
            .rev().max_by(|&a, &b| score[a].total_cmp(&score[b]));
        let mut beats = Vec::new();
        while let Some(i) = cursor {
            let left = i.checked_sub(1).map_or(0.0, |j| onsets[j]);
            let right = onsets.get(i + 1).copied().unwrap_or_default();
            let curve = left - 2.0 * onsets[i] + right;
            let shift = if curve < 0.0 { (0.5 * (left - right) / curve).clamp(-0.5, 0.5) } else { 0.0 };
            let ms = ((i as f64 + shift + 0.77 * FRAME_SIZE as f64 / HOP_SIZE as f64)
                * 1_000.0 / WINDOWS_PER_SECOND).floor();
            beats.push(ms / 1_000.0);
            cursor = back[i];
        }
        beats.reverse();
        Self { beats }
    }

    fn period_at(&self, seconds: f64) -> Option<f64> {
        let nearest = (0..self.beats.len()).min_by(|&a, &b| {
            (self.beats[a] - seconds).abs().total_cmp(&(self.beats[b] - seconds).abs())
        })?;
        let beats = &self.beats[nearest.saturating_sub(12)..(nearest + 13).min(self.beats.len())];
        if beats.len() < 4 {
            return None;
        }
        let center = (beats.len() - 1) as f64 * 0.5;
        let (xy, xx) = beats.iter().enumerate().fold((0.0, 0.0), |(xy, xx), (i, &y)| {
            let x = i as f64 - center;
            (xy + x * y, xx + x * x)
        });
        let period = xy / xx;
        (0.2..1.5).contains(&period).then_some(period)
    }
}

impl Tempo {
    fn period(&self) -> f64 {
        self.period_frames / WINDOWS_PER_SECOND
    }

    fn reliable(&self, frames: usize) -> bool {
        self.confidence >= MIN_BEAT_CONFIDENCE && frames as f64 >= 16.0 * self.period_frames
    }
}

pub(super) fn plan_automatic(
    out: &Analysis, head: &Analysis, end: f64, limit: f64,
    out_lines: &[(f64, f64)], in_lines: &[(f64, f64)], options: Options,
) -> Option<Plan> {
    let rhythms = out.rhythm.as_ref().zip(head.rhythm.as_ref());
    let max_ratio = 1.0 + options.max_speed_up();
    let compatible = rhythms.filter(|(out, head)| {
        let ratio = head.tempo.period() / out.tempo.period();
        out.timeline.beats.len() >= 16 && head.timeline.beats.len() >= 16
            && [1.0, 2.0, 0.5].into_iter().any(|factor| (1.0 / max_ratio..=max_ratio).contains(&(ratio / factor)))
    });
    let bounds = |analysis: &Analysis| {
        let threshold = analysis.rms.iter().copied().fold(0.0, f32::max) * 0.0056;
        let first = analysis.rms.iter().position(|&value| value > threshold)?;
        let last = analysis.rms.iter().rposition(|&value| value > threshold)?;
        let time = |frame: usize| {
            let center = FRAME_SIZE as f64 * 0.77 / f64::from(ANALYSIS_RATE);
            ((frame as f64 / WINDOWS_PER_SECOND + center) * 1000.0).floor() / 1000.0
        };
        Some((time(first), time(last + 1)))
    };
    let (_, trailing_silence) = bounds(out)?;
    let (incoming_start, _) = bounds(head)?;
    let covered_ending = end <= AUTO_TRACK_SECONDS;
    let natural_end = if covered_ending && trailing_silence > end / 2.0 { end.min(trailing_silence) } else { end };
    let seamless = covered_ending && end - natural_end <= 0.4 && incoming_start <= 0.4;
    if let Some((out_rhythm, in_rhythm)) = compatible.filter(|_| covered_ending) {
        // The global estimate gates beat matching. Fit the actual landing to the
        // nearby beats, since a song can drift from its average tempo.
        let last = ((natural_end - 0.15) * WINDOWS_PER_SECOND).round() as usize;
        let last = last.min(out.flux.len());
        let first = last.saturating_sub((30.0 * WINDOWS_PER_SECOND) as usize);
        let energies = (out_rhythm.energy, in_rhythm.energy);
        if let Some(mut matched) = plan_with_grid(out, 0.0, first, head, natural_end, limit, out_lines, in_lines, Some(incoming_start), options, Some(energies))
            .filter(|plan| plan.beat_aligned)
        {
            if natural_end >= ANDROID_MIN_TRACK_SECONDS {
                fit_overlap_tempo(&mut matched, out_rhythm, in_rhythm, options, limit, natural_end);
            }
            return Some(Plan { seamless, ..matched });
        }
    }

    // Android's default forced blend always spans 16 beats at the outgoing
    // tempo, limited to 8.5 seconds. Even a low-confidence estimate sets the
    // beat length, but it cannot authorize speeding up either track.
    let cap = (AUTO_UNMATCHED_SECONDS * options.scale()).min(limit).min(natural_end);
    let period = if options.always_mix {
        out.rhythm.as_ref().map_or(cap / 16.0, |rhythm| rhythm.tempo.period().min(cap / 16.0))
    } else { cap / 16.0 };
    let seconds = (period * 16_000.0).ceil() / 1000.0;
    let latest = (natural_end - seconds).max(0.0);
    let earliest = (end - 30.0).max(0.0);
    let start = out_lines.iter().map(|&(_, end)| end).filter(|end| (earliest..=latest).contains(end))
        .max_by(f64::total_cmp).unwrap_or(latest).max(earliest);
    Some(Plan {
        start, seconds, incoming_start: incoming_start.min(120.0), beat_aligned: false, seamless,
        incoming_speed: 1.0, outgoing_speed: 1.0, style: options.fallback_style(), beat_seconds: period, voice_yield: 0.0,
    })
}

fn fit_overlap_tempo(plan: &mut Plan, out: &AutoRhythm, head: &AutoRhythm, options: Options, limit: f64, end: f64) {
    let beats = (plan.seconds / plan.beat_seconds).round();
    let swap = beats - (beats / 2.0).min(8.0);
    let out_swap = plan.start + swap * plan.beat_seconds * plan.outgoing_speed;
    let in_swap = plan.incoming_start + swap * plan.beat_seconds * plan.incoming_speed;
    let Some((out_period, in_period)) = out.timeline.period_at(out_swap).zip(head.timeline.period_at(in_swap)) else { return };
    let max_ratio = 1.0 + options.max_speed_up();
    let global = head.tempo.period() / out.tempo.period();
    let Some(factor) = [1.0, 2.0, 0.5].into_iter().find(|factor| (max_ratio.recip()..=max_ratio).contains(&(global / factor))) else { return };
    let ratio = in_period / factor / out_period;
    if !(max_ratio.recip()..=max_ratio).contains(&ratio) {
        return;
    }
    let (out_speed, in_speed) = if options.tempo == 0 || (ratio - 1.0).abs() < 0.003 {
        (1.0, 1.0)
    } else {
        (ratio.recip().max(1.0), ratio.max(1.0))
    };
    let seconds = beats * out_period / out_speed;
    if !(1.0..=limit).contains(&seconds) {
        return;
    }
    let start = out_swap - swap * out_period;
    if start < 0.0 || start + beats * out_period > end {
        return;
    }
    plan.start = start;
    plan.incoming_start = (in_swap - swap * in_period / factor).max(0.0);
    plan.seconds = seconds;
    plan.outgoing_speed = out_speed;
    plan.incoming_speed = in_speed;
    plan.beat_seconds = out_period / out_speed;
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Key {
    tonic: usize,
    minor: bool,
}

impl Key {
    fn compatible(self, other: Self) -> bool {
        let distance = (12 + other.tonic - self.tonic) % 12;
        if self.minor == other.minor {
            matches!(distance, 0 | 5 | 7)
        } else if self.minor {
            distance == 3
        } else {
            distance == 9
        }
    }

    fn estimate(chroma: [f64; 12]) -> Option<Self> {
        const MAJOR: [f64; 12] = [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88];
        const MINOR: [f64; 12] = [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17];
        let centered = |values: [f64; 12]| {
            let mean = values.iter().sum::<f64>() / 12.0;
            let norm = values.iter().map(|v| (v - mean).powi(2)).sum::<f64>().sqrt().max(1e-9);
            values.map(|v| (v - mean) / norm)
        };
        let chroma = centered(chroma);
        let mut scores = Vec::with_capacity(24);
        for (minor, profile) in [(false, MAJOR), (true, MINOR)] {
            let profile = centered(profile);
            for tonic in 0..12 {
                let score = (0..12).map(|i| chroma[(i + tonic) % 12] * profile[i]).sum::<f64>();
                scores.push((score, Self { tonic, minor }));
            }
        }
        scores.sort_by(|a, b| b.0.total_cmp(&a.0));
        let ((score, key), runner_up) = (scores[0], scores[1].0);
        (score >= 0.55 && score - runner_up >= 0.06).then_some(key)
    }
}

pub(super) fn analyze(samples: &[f32]) -> Option<Analysis> {
    if samples.len() < ANALYSIS_RATE as usize * 4 {
        return None;
    }
    let mut planner = FftPlanner::new();
    let fft = planner.plan_fft_forward(FRAME_SIZE);
    let window: Vec<_> = (0..FRAME_SIZE)
        .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / (FRAME_SIZE - 1) as f32).cos())
        .collect();
    let mut spectrum = vec![Complex32::default(); FRAME_SIZE];
    let mut scratch = vec![Complex32::default(); fft.get_inplace_scratch_len()];
    let mut previous = [0.0; FRAME_SIZE / 2];
    let bands: Vec<_> = (1..FRAME_SIZE / 2).map(|bin| {
        let hz = bin as u32 * ANALYSIS_RATE / FRAME_SIZE as u32;
        [160, 600, 3_000].partition_point(|&edge| edge <= hz)
    }).collect();
    let mut counts = [0; 4];
    for &band in &bands {
        counts[band] += 1;
    }
    let mut rms = Vec::new();
    let mut flux = Vec::new();
    let mut chroma = [0.0; 12];
    let mut voice_frames = Vec::new();
    for start in (0..=samples.len() - FRAME_SIZE).step_by(HOP_SIZE) {
        let frame = &samples[start..start + FRAME_SIZE];
        rms.push((frame.iter().map(|s| s * s).sum::<f32>() / FRAME_SIZE as f32).sqrt());
        for ((bin, sample), tap) in spectrum.iter_mut().zip(frame).zip(&window) {
            *bin = Complex32::new(sample * tap, 0.0);
        }
        fft.process_with_scratch(&mut spectrum, &mut scratch);
        let voice_bins = &spectrum[46..=186];
        let voice_power = voice_bins.iter().map(|bin| bin.norm_sqr()).sum::<f32>();
        let log_power = voice_bins.iter().map(|bin| (bin.norm_sqr() + 1e-10).ln()).sum::<f32>();
        let total_power = spectrum[1..FRAME_SIZE / 2].iter().map(|bin| bin.norm_sqr()).sum::<f32>();
        let flatness = (log_power / voice_bins.len() as f32).exp()
            / (voice_power / voice_bins.len() as f32).max(1e-10);
        voice_frames.push([voice_power, voice_power / total_power.max(1e-10), 1.0 - flatness.min(1.0)]);
        if (start / HOP_SIZE) % 4 == 0 {
            // Spectral peaks above the low bass give a less ambiguous chroma profile.
            for bin in 7..140 {
                let (left, center, right) = (spectrum[bin - 1].norm(), spectrum[bin].norm(), spectrum[bin + 1].norm());
                if center > left && center > right {
                    let offset = (0.5 * (left - right) / (left - 2.0 * center + right)).clamp(-0.5, 0.5);
                    let hz = (bin as f64 + f64::from(offset)) * f64::from(ANALYSIS_RATE) / FRAME_SIZE as f64;
                    let note = (69.0 + 12.0 * (hz / 440.0).log2()).round() as usize;
                    chroma[note % 12] += f64::from(center);
                }
            }
        }
        let mut rise = [0.0; 4];
        for (bin, (&band, history)) in spectrum[1..FRAME_SIZE / 2].iter().zip(bands.iter().zip(&mut previous[1..])) {
            let magnitude = (bin.norm() * 1_000.0).ln_1p();
            rise[band] += (magnitude - *history).max(0.0);
            *history = magnitude;
        }
        let weights = [1.0, 0.8, 0.55, 0.2];
        let sum: f32 = (0..4).map(|i| rise[i] * weights[i] / counts[i] as f32).sum();
        flux.push(if start == 0 { 0.0 } else { f64::from(sum) });
    }
    let voice = voice_curve(&voice_frames, &rms);
    Some(Analysis { rms, flux, key: Key::estimate(chroma), voice, rhythm: None })
}

pub(super) fn analyze_automatic(samples: &[f32]) -> Option<Analysis> {
    let mut analysis = analyze(samples)?;
    let onset = onsets(&analysis.flux);
    if let Some(tempo) = estimate_tempo(&onset) {
        let timeline = if tempo.reliable(onset.len()) {
            BeatTimeline::track(&onset, &tempo)
        } else {
            BeatTimeline { beats: Vec::new() }
        };
        analysis.rhythm = Some(AutoRhythm { tempo, energy: song_energy(&analysis, &onset), timeline });
    }
    Some(analysis)
}

fn voice_curve(frames: &[[f32; 3]], rms: &[f32]) -> Vec<f32> {
    let peak = rms.iter().copied().fold(0.0, f32::max);
    let columns: Vec<_> = (0..(frames.len() as f64 / WINDOWS_PER_SECOND).ceil() as usize).map(|i| {
        let start = (i as f64 * WINDOWS_PER_SECOND) as usize;
        let end = (((i + 1) as f64 * WINDOWS_PER_SECOND) as usize).min(frames.len());
        let count = (end - start).max(1) as f32;
        let mut mean = [0.0; 3];
        for frame in &frames[start..end] {
            for (sum, value) in mean.iter_mut().zip(frame) {
                *sum += value / count;
            }
        }
        mean[0] = 10.0 * (mean[0] + 1e-12).log10();
        let audible = rms[start..end].iter().any(|&level| level > (peak * 0.03).max(1e-6));
        (mean, audible)
    }).collect();
    if columns.is_empty() {
        return Vec::new();
    }
    let ranges = [0, 1, 2].map(|channel| {
        let mut sorted: Vec<_> = columns.iter().map(|(mean, _)| mean[channel]).collect();
        sorted.sort_by(f32::total_cmp);
        (sorted[sorted.len() / 5], sorted[sorted.len() * 95 / 100])
    });
    let raw: Vec<_> = columns.iter().map(|(mean, audible)| {
        let norm = |i: usize| ((mean[i] - ranges[i].0) / (ranges[i].1 - ranges[i].0).max(1e-5)).clamp(0.0, 1.0);
        if *audible { 0.45 * norm(0) + 0.35 * norm(1) + 0.20 * norm(2) } else { 0.0 }
    }).collect();
    (0..raw.len()).map(|i| (raw[i.saturating_sub(1)] + 2.0 * raw[i] + raw[(i + 1).min(raw.len() - 1)]) / 4.0).collect()
}

struct Voice<'a> {
    lines: &'a [(f64, f64)],
    curve: &'a [f32],
    start: f64,
}

impl Voice<'_> {
    fn at(&self, time: f64) -> f32 {
        if !self.lines.is_empty() {
            return f32::from(self.lines.iter().any(|&(start, end)| time >= start - 0.2 && time < end));
        }
        self.curve.get((time - self.start).max(0.0) as usize).map_or(0.35, |voice| 0.85 * voice)
    }
}

pub(super) fn plan(out: &Analysis, tail_start: f64, head: &Analysis, end: f64, limit: f64, out_lines: &[(f64, f64)], in_lines: &[(f64, f64)], options: Options) -> Option<Plan> {
    plan_with_grid(out, tail_start, 0, head, end, limit, out_lines, in_lines, None, options, None)
}

fn plan_with_grid(out: &Analysis, tail_start: f64, grid_first: usize, head: &Analysis, end: f64, limit: f64, out_lines: &[(f64, f64)], in_lines: &[(f64, f64)], cue: Option<f64>, options: Options, energies: Option<(f32, f32)>) -> Option<Plan> {
    if tail_start + 0.1 >= end {
        return None;
    }
    let limit = limit.min(end * 0.49);
    if limit < 1.0 {
        return None;
    }
    let maximum = |data: &[f32]| data.iter().copied().fold(0.0, f32::max);
    let (out_max, head_max) = (maximum(&out.rms), maximum(&head.rms));
    if out_max < 0.0001 || head_max < 0.0001 {
        return None;
    }

    // Use the mobile silence threshold. Bound the cue to silence and keep a
    // short lead-in so the next track's first attack remains audible.
    let intro_first = head.rms.iter().position(|&v| v > head_max * 0.0056)?;
    let incoming_start = cue.unwrap_or_else(|| (intro_first as f64 / WINDOWS_PER_SECOND - 0.08).clamp(0.0, 3.0));
    let last = out.rms.iter().rposition(|&v| v > out_max * 0.0056)?;
    let seamless = tail_start + (last + 1) as f64 / WINDOWS_PER_SECOND >= end - 0.4
        && intro_first as f64 / WINDOWS_PER_SECOND <= 0.4;
    let audible_end = (tail_start + (last + 1) as f64 / WINDOWS_PER_SECOND + 0.10).clamp((end - 3.0).max(0.0), end);
    let n = (limit * WINDOWS_PER_SECOND) as usize;
    let out_end = (((audible_end - tail_start) * WINDOWS_PER_SECOND).round() as usize).min(out.rms.len());
    let outro = &out.rms[out_end.saturating_sub(n)..out_end];
    let intro = &head.rms[intro_first..head.rms.len().min(intro_first + n)];
    let mean = |data: &[f32]| data.iter().sum::<f32>() / data.len().max(1) as f32;
    let tail_energy = mean(outro) / out_max;
    let head_energy = mean(intro) / head_max;
    let out_voice = Voice { lines: out_lines, curve: &out.voice, start: tail_start };
    let in_voice = Voice { lines: in_lines, curve: &head.voice, start: 0.0 };
    let clash = |start: f64, seconds: f64, out_speed: f64, in_speed: f64| {
        (2..=7).map(|i| {
            let offset = seconds * f64::from(i) / 10.0;
            out_voice.at(start + offset * out_speed) * in_voice.at(incoming_start + offset * in_speed)
        }).sum::<f32>() / 6.0
    };

    // Busy endings and beginnings sound clearer with less overlap. Leave more
    // time when one side gets quiet, but only inside the listener's limit.
    let desired = (limit * (0.95 - 0.45 * f64::from(tail_energy.min(head_energy)))).clamp(1.0, limit);
    if let (Some(a), Some(b)) = (beat_grid(&out.flux[grid_first..]), beat_grid(&head.flux[..head.flux.len().min((30.0 * WINDOWS_PER_SECOND) as usize)])) {
        let max_ratio = 1.0 + options.max_speed_up();
        let factor = [1.0, 2.0, 0.5].into_iter().find(|factor| {
            (1.0 / max_ratio..=max_ratio).contains(&(b.period / a.period / factor))
        });
        if let Some(factor) = factor {
            let incoming_period = b.period / factor;
            let ratio = incoming_period / a.period;
            let (incoming_speed, outgoing_speed) = if options.tempo == 0 || (ratio - 1.0).abs() < 0.003 {
                (1.0, 1.0)
            } else {
                (ratio.max(1.0), ratio.recip().max(1.0))
            };
            let compatible_key = out.key.zip(head.key).is_some_and(|(a, b)| a.compatible(b));
            let ordinary_style = if compatible_key {
                Style::HarmonicGlide
            } else if tail_energy.min(head_energy) > 0.20 {
                Style::BassSwap
            } else {
                Style::SilkBlend
            };
            let chosen = energies.and_then(|(out, next)| {
                let overlap = clash((audible_end - desired).max(0.0), desired, outgoing_speed, incoming_speed);
                let preferred = if !options.always_mix && overlap >= 0.42 {
                    Some(Style::Dampen)
                } else {
                    energy_stunt(options, next - out, overlap)
                };
                let beat = a.period / outgoing_speed;
                preferred.into_iter().chain([ordinary_style, Style::BassSwap]).find_map(|style| {
                    matched_overlap(style, beat, limit, out.max(next), options).map(|seconds| (style, seconds))
                })
            });
            if energies.is_some() && chosen.is_none() && end >= ANDROID_MIN_TRACK_SECONDS {
                return None;
            }
            let wanted = chosen.map_or(desired, |(_, seconds)| seconds);
            // A fixed beat count needs the whole overlap after the snapped start.
            let start = audible_end - wanted * outgoing_speed - if chosen.is_some() { a.period } else { 0.0 };
            let incoming_beat = (b.phase - incoming_start).rem_euclid(incoming_period);
            let grid_start = tail_start + grid_first as f64 / WINDOWS_PER_SECOND;
            let origin = grid_start + a.phase - incoming_beat / incoming_speed * outgoing_speed;
            let beat_start = origin + ((start - origin) / a.period).ceil() * a.period;
            let aligned = match a.downbeat.zip(b.downbeat).filter(|_| factor == 1.0) {
                Some((out_bar, in_bar)) => {
                    let in_origin = b.phase + in_bar as f64 * b.period;
                    let first_bar = (in_origin - incoming_start).rem_euclid(b.period * 4.0);
                    let bar_origin = grid_start + a.phase + out_bar as f64 * a.period
                        - first_bar / incoming_speed * outgoing_speed;
                    let bar = a.period * 4.0;
                    let bar_start = bar_origin + ((start - bar_origin) / bar).ceil() * bar;
                    let required = if chosen.is_some() { wanted } else { 3.0 };
                    if (audible_end - bar_start) / outgoing_speed >= required { bar_start } else { beat_start }
                }
                None => beat_start,
            };
            let available = (audible_end - aligned) / outgoing_speed;
            let seconds = chosen.map_or(available, |(_, duration)| duration.min(available));
            if aligned >= 0.0 && (1.0..=limit).contains(&seconds) {
                let overlap = clash(aligned, seconds, outgoing_speed, incoming_speed);
                let style = if let Some((style, _)) = chosen {
                    style
                } else if overlap >= 0.42 && (tail_energy + head_energy) * 0.5 < 0.14 {
                    Style::FarAway
                } else if overlap >= 0.42 {
                    Style::Dampen
                } else {
                    ordinary_style
                };
                return Some(Plan {
                    start: aligned, seconds, incoming_start, beat_aligned: true, seamless, incoming_speed, outgoing_speed, style,
                    beat_seconds: a.period / outgoing_speed,
                    voice_yield: ((overlap - 0.18) / 0.35).clamp(0.0, 0.75),
                });
            }
        }
    }
    let start = (audible_end - desired).max(0.0);
    let start = out_lines.iter().map(|&(_, end)| end).filter(|&end| end >= (audible_end - limit).max(start - 1.5) && end <= start)
        .max_by(f64::total_cmp).unwrap_or(start);
    let seconds = audible_end - start;
    let overlap = clash(start, seconds, 1.0, 1.0);
    let final_line = out_lines.iter().any(|&(start, end)| start < audible_end && end > audible_end - 1.2);
    let style = if final_line && overlap >= 0.42 {
        Style::VocalHandoff
    } else if overlap >= 0.42 {
        Style::Dampen
    } else if final_line && head_energy < 0.12 {
        Style::EchoOut
    } else if head_energy > tail_energy + 0.35 {
        Style::HighPassLift
    } else {
        Style::FilterSweep
    };
    Some(Plan {
        start, seconds, incoming_start, beat_aligned: false, seamless, incoming_speed: 1.0, outgoing_speed: 1.0, style,
        beat_seconds: (seconds / 16.0).min(beat_grid(&out.flux).map_or(f64::INFINITY, |grid| grid.period)),
        voice_yield: ((overlap - 0.18) / 0.35).clamp(0.0, 0.75),
    })
}

fn matched_overlap(style: Style, beat: f64, limit: f64, energy: f32, options: Options) -> Option<f64> {
    let lengths: &[u32] = match style {
        Style::BassSwap => &[8, 16, 32],
        Style::HarmonicGlide => &[16, 32],
        _ => &[8, 16],
    };
    let calm = energy < 0.45;
    let min: f64 = if options.always_mix || 60.0 / beat >= 140.0 { 6.0 } else { 3.5 };
    let max = ((if calm { 24.0 } else { 16.0 }) * options.scale()).max(min * 1.35).min(limit);
    let available = lengths.iter().copied().filter(|&beats| {
        (beats < 32 || calm || options.length == 2) && (min..=max).contains(&(f64::from(beats) * beat))
    });
    let beats = if energy <= 0.6 { available.last() } else { available.into_iter().next() }?;
    Some(f64::from(beats) * beat)
}

fn energy_stunt(options: Options, energy_change: f32, vocal_overlap: f32) -> Option<Style> {
    if !options.stunts || vocal_overlap >= 0.42 {
        None
    } else if energy_change >= 0.30 && !options.always_mix {
        Some(Style::HighPassLift)
    } else if energy_change <= -0.30 {
        Some(Style::Downlifter)
    } else {
        None
    }
}

fn onsets(raw: &[f64]) -> Vec<f64> {
    let half = (WINDOWS_PER_SECOND / 2.0).round() as usize;
    let prefix: Vec<_> = std::iter::once(0.0).chain(raw.iter().scan(0.0, |sum, &v| {
        *sum += v;
        Some(*sum)
    })).collect();
    raw.iter().enumerate().map(|(i, &v)| {
        let from = i.saturating_sub(half);
        let to = (i + half).min(raw.len());
        (v - (prefix[to] - prefix[from]) / (to - from) as f64).max(0.0)
    }).collect()
}

fn estimate_tempo(flux: &[f64]) -> Option<Tempo> {
    let min = (WINDOWS_PER_SECOND * 0.30).round() as usize;
    let max = (WINDOWS_PER_SECOND.round() as usize).min(flux.len() / 3);
    if max <= min + 2 { return None; }
    let mut correlation = vec![0.0; max + 2];
    for (lag, score) in correlation.iter_mut().enumerate().skip(min) {
        *score = flux.iter().zip(&flux[lag..]).map(|(x, y)| x * y).sum::<f64>() / (flux.len() - lag) as f64;
    }
    let weighted = |lag: usize| {
        let bpm = 60.0 * WINDOWS_PER_SECOND / lag as f64;
        correlation[lag] * (-0.5 * ((bpm / 120.0).log2() / 0.9).powi(2)).exp()
    };
    let lag = (min..=max).max_by(|&a, &b| weighted(a).total_cmp(&weighted(b)))?;
    let mean = correlation[min..=max].iter().sum::<f64>() / (max - min + 1) as f64;
    if mean <= 0.0 {
        return None;
    }
    let (left, center, right) = (correlation[lag - 1], correlation[lag], correlation[lag + 1]);
    let slope = 2.0 * center - left - right;
    let offset = if slope > 0.0 { (0.5 * (right - left) / slope).clamp(-0.5, 0.5) } else { 0.0 };
    let mut period = lag as f64 + offset;
    while 60.0 * WINDOWS_PER_SECOND / period < 78.0 { period *= 0.5; }
    while 60.0 * WINDOWS_PER_SECOND / period > 168.0 { period *= 2.0; }
    Some(Tempo { period_frames: period, confidence: ((correlation[lag] / mean - 1.2) / 2.5).clamp(0.0, 1.0) })
}

fn beat_grid(raw: &[f64]) -> Option<BeatGrid> {
    let flux = onsets(raw);
    let peak = flux.iter().copied().fold(0.0, f64::max);
    if peak < 0.001 || flux.iter().filter(|&&v| v > peak * 0.2).count() < 5 {
        return None;
    }
    let tempo = estimate_tempo(&flux)?;
    if tempo.confidence < MIN_BEAT_CONFIDENCE {
        return None;
    }
    let period = tempo.period_frames;
    let sum = flux.iter().sum::<f64>();
    let (mut sin, mut cos) = (0.0, 0.0);
    for (i, &value) in flux.iter().enumerate() {
        let theta = std::f64::consts::TAU * (i as f64 + FRAME_SIZE as f64 / (2.0 * HOP_SIZE as f64)) / period;
        sin += value * theta.sin();
        cos += value * theta.cos();
    }
    if sin.hypot(cos) < 0.20 * sum {
        return None;
    }
    let phase = period * sin.atan2(cos).rem_euclid(std::f64::consts::TAU) / std::f64::consts::TAU;
    let mut accents = [0.0; 4];
    let window = (period * 0.10).round() as usize;
    let bars = (flux.len() as f64 / (period * 4.0)) as usize;
    for beat in 0..bars * 4 {
        let center = (phase + period * beat as f64 - FRAME_SIZE as f64 / (2.0 * HOP_SIZE as f64)).max(0.0) as usize;
        let from = center.saturating_sub(window).min(flux.len());
        let to = (center + window + 1).min(flux.len());
        accents[beat % 4] += flux[from..to].iter().copied().fold(0.0, f64::max);
    }
    let strongest = (0..4).max_by(|&a, &b| accents[a].total_cmp(&accents[b]))?;
    let second = (0..4).filter(|&i| i != strongest).map(|i| accents[i]).fold(0.0, f64::max);
    let downbeat = (bars >= 4 && second > 0.0 && accents[strongest] > 1.25 * second).then_some(strongest);
    Some(BeatGrid { period: period / WINDOWS_PER_SECOND, phase: phase / WINDOWS_PER_SECOND, downbeat })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(out: &Analysis, start: f64, head: &Analysis, end: f64, limit: f64) -> Option<Plan> {
        super::plan(out, start, head, end, limit, &[], &[], Options::default())
    }

    fn pulses(period: f64, phase: f64) -> Analysis {
        let samples: Vec<_> = (0..ANALYSIS_RATE as usize * 16).map(|i| {
            let t = i as f64 / f64::from(ANALYSIS_RATE);
            let level = 0.08 + 0.7 * (-55.0 * (t - phase).rem_euclid(period)).exp();
            (level * (std::f64::consts::TAU * 130.0 * t).sin()) as f32
        }).collect();
        analyze_automatic(&samples).unwrap()
    }

    #[test]
    fn aligns_close_tempos_to_the_incoming_beat() {
        let result = plan(&pulses(0.50, 0.20), 20.0, &pulses(0.50, 0.10), 36.0, 6.0).unwrap();
        assert!(result.beat_aligned);
        let beats = (result.start - 20.1) / 0.5;
        assert!((beats - beats.round()).abs() < 0.12, "{result:?}");
        assert!((1.0..=6.0).contains(&result.seconds));
    }

    #[test]
    fn raises_only_the_slower_track_inside_the_mobile_tempo_limit() {
        let fast = pulses(0.50, 0.20);
        let slow = pulses(0.53, 0.10);
        let incoming = plan(&fast, 0.0, &slow, 16.0, 6.0).unwrap();
        assert!(incoming.beat_aligned, "{incoming:?}");
        assert!((incoming.incoming_speed - 1.06).abs() < 0.015);
        assert_eq!(incoming.outgoing_speed, 1.0);
        let outgoing = plan(&slow, 0.0, &fast, 16.0, 6.0).unwrap();
        assert!(outgoing.beat_aligned, "{outgoing:?}");
        assert!((outgoing.outgoing_speed - 1.06).abs() < 0.015);
        assert_eq!(outgoing.incoming_speed, 1.0);
    }

    #[test]
    fn shortens_busy_blends_and_falls_back_when_beats_disagree() {
        let length = (16.0 * WINDOWS_PER_SECOND).ceil() as usize;
        let constant = Analysis { rms: vec![0.7; length], flux: vec![], key: None, rhythm: None, voice: vec![] };
        let quiet_ending = Analysis {
            rms: (0..length).map(|i| if i < 850 { 0.7 } else { 0.06 }).collect(),
            flux: vec![], key: None, rhythm: None, voice: vec![],
        };
        let busy = plan(&constant, 0.0, &constant, 16.0, 6.0).unwrap();
        let quiet = plan(&quiet_ending, 0.0, &constant, 16.0, 6.0).unwrap();
        assert!(quiet.seconds > busy.seconds);
        assert!(!busy.beat_aligned);
        assert!(!plan(&pulses(0.50, 0.20), 0.0, &pulses(0.64, 0.10), 16.0, 6.0).unwrap().beat_aligned);
        let missing = Analysis { rms: Vec::new(), flux: Vec::new(), key: None, rhythm: None, voice: vec![] };
        assert!(plan(&missing, 0.0, &constant, 16.0, 6.0).is_none());
    }

    #[test]
    fn keeps_continuous_albums_and_sets_a_safe_cue_for_a_silent_intro() {
        let length = (16.0 * WINDOWS_PER_SECOND).ceil() as usize;
        let continuous = Analysis { rms: vec![0.3; length], flux: Vec::new(), key: None, rhythm: None, voice: vec![] };
        assert!(plan(&continuous, 0.0, &continuous, 16.0, 6.0).unwrap().seamless);
        let mut intro = vec![0.3; length];
        intro[..WINDOWS_PER_SECOND.round() as usize].fill(0.0);
        let intro = Analysis { rms: intro, flux: Vec::new(), key: None, rhythm: None, voice: vec![] };
        let result = plan(&continuous, 0.0, &intro, 16.0, 6.0).unwrap();
        assert!(!result.seamless);
        assert!((0.89..0.95).contains(&result.incoming_start), "{result:?}");
    }

    #[test]
    fn timed_vocals_override_the_estimate_and_choose_a_handoff() {
        let frames = (16.0 * WINDOWS_PER_SECOND).ceil() as usize;
        let analysis = Analysis {
            rms: vec![0.4; frames], flux: Vec::new(), key: None, rhythm: None, voice: vec![0.0; 16],
        };
        let timed = super::plan(&analysis, 0.0, &analysis, 16.0, 6.0, &[(11.0, 16.0)], &[(0.0, 5.0)], Options::default()).unwrap();
        assert_eq!(timed.style, Style::VocalHandoff);
        let without_lyrics = plan(&analysis, 0.0, &analysis, 16.0, 6.0).unwrap();
        assert_eq!(without_lyrics.style, Style::FilterSweep);
    }

    #[test]
    fn automatic_fallback_uses_sixteen_beats_with_the_android_medium_cap() {
        let incoming = Analysis {
            rms: vec![0.4; (16.0 * WINDOWS_PER_SECOND) as usize], flux: vec![],
            key: None, rhythm: None, voice: vec![],
        };
        let slower = plan_automatic(&pulses(0.67, 0.20), &incoming, 16.0, 24.0, &[], &[], Options::default()).unwrap();
        let faster = plan_automatic(&pulses(0.445, 0.20), &incoming, 16.0, 24.0, &[], &[], Options::default()).unwrap();
        assert_eq!(slower.seconds, 8.5);
        assert!((faster.seconds - 7.12).abs() < 0.04, "{faster:?}");
        for mix in [slower, faster] {
            assert_eq!(mix.style, Style::FilterSweep);
            assert_eq!((mix.outgoing_speed, mix.incoming_speed), (1.0, 1.0));
            assert!(!mix.beat_aligned);
        }
    }

    #[test]
    fn automatic_length_and_always_mix_change_the_fallback() {
        let out = pulses(0.67, 0.20);
        let no_grid = Analysis { rms: out.rms.clone(), flux: vec![], key: None, rhythm: None, voice: vec![] };
        let plan = |length, always_mix| plan_automatic(&out, &no_grid, 16.0, 24.0, &[], &[],
            Options { length, always_mix, ..Options::default() }).unwrap();
        assert!(plan(0, true).seconds < plan(1, true).seconds);
        assert!(plan(1, true).seconds < plan(2, true).seconds);
        assert_eq!(plan(1, true).style, Style::FilterSweep);
        assert_eq!(plan(1, false).style, Style::Dampen);
    }

    #[test]
    fn tempo_limit_controls_whether_the_automatic_plan_stretches() {
        let out = pulses(0.5, 0.20);
        let six_percent = pulses(0.53, 0.15);
        let two_percent = pulses(0.51, 0.15);
        let plan = |head, tempo| plan_automatic(&out, head, 16.0, 24.0, &[], &[],
            Options { tempo, ..Options::default() }).unwrap();
        assert!(!plan(&two_percent, 0).beat_aligned);
        assert!(plan(&two_percent, 1).incoming_speed > 1.0);
        assert!(!plan(&six_percent, 1).beat_aligned);
        assert!(plan(&six_percent, 2).incoming_speed > 1.04);
    }

    #[test]
    fn stunts_require_a_sharp_energy_change_and_respect_always_mix() {
        let defaults = Options::default();
        assert_eq!(Options::unpack(defaults.pack()), defaults);
        assert_eq!(energy_stunt(defaults, -0.45, 0.0), Some(Style::Downlifter));
        assert_eq!(energy_stunt(Options { stunts: false, ..defaults }, -0.45, 0.0), None);
        assert_eq!(energy_stunt(defaults, 0.45, 0.0), None);
        assert_eq!(energy_stunt(Options { always_mix: false, ..defaults }, 0.45, 0.0), Some(Style::HighPassLift));
    }

    #[test]
    fn automatic_busy_bass_swap_uses_sixteen_beats() {
        let options = Options::default();
        assert_eq!(matched_overlap(Style::BassSwap, 0.43, 24.0, 0.65, options), Some(16.0 * 0.43));
        assert_eq!(matched_overlap(Style::BassSwap, 0.52, 24.0, 0.40, options), Some(32.0 * 0.52));
        assert_eq!(energy_stunt(options, 0.62 - 0.63, 0.0), None);
    }
}
