use std::f32::consts::{FRAC_PI_2, PI};

pub(super) const OPEN_HZ: f32 = 20_000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Style {
    SilkBlend,
    BassSwap,
    FilterSweep,
    HighPassLift,
    EchoOut,
    DubThrow,
    ReverbWash,
    Backspin,
    RewindWash,
    TapeStop,
    PowerDown,
    LoopRoll,
    StutterGate,
    RiserBuild,
    Downlifter,
    PhaserGlide,
    LofiMelt,
    SpatialOrbit,
    DopplerPass,
    VocalHandoff,
    DropCut,
    GateFade,
    HarmonicGlide,
    BreakdownBridge,
    FarAway,
    Dampen,
    ThunderDrop,
}

impl Style {
    pub(crate) const ALL: [Self; 27] = [
        Self::SilkBlend,
        Self::BassSwap,
        Self::FilterSweep,
        Self::HighPassLift,
        Self::EchoOut,
        Self::DubThrow,
        Self::ReverbWash,
        Self::Backspin,
        Self::RewindWash,
        Self::TapeStop,
        Self::PowerDown,
        Self::LoopRoll,
        Self::StutterGate,
        Self::RiserBuild,
        Self::Downlifter,
        Self::PhaserGlide,
        Self::LofiMelt,
        Self::SpatialOrbit,
        Self::DopplerPass,
        Self::VocalHandoff,
        Self::DropCut,
        Self::GateFade,
        Self::HarmonicGlide,
        Self::BreakdownBridge,
        Self::FarAway,
        Self::Dampen,
        Self::ThunderDrop,
    ];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::SilkBlend => "Silk Blend",
            Self::BassSwap => "Bass Swap",
            Self::FilterSweep => "Filter Sweep",
            Self::HighPassLift => "High Pass Lift",
            Self::EchoOut => "Echo Out",
            Self::DubThrow => "Dub Throw",
            Self::ReverbWash => "Reverb Wash",
            Self::Backspin => "Backspin",
            Self::RewindWash => "Rewind Wash",
            Self::TapeStop => "Tape Stop",
            Self::PowerDown => "Power Down",
            Self::LoopRoll => "Loop Roll",
            Self::StutterGate => "Stutter Gate",
            Self::RiserBuild => "Riser Build",
            Self::Downlifter => "Downlifter",
            Self::PhaserGlide => "Phaser Glide",
            Self::LofiMelt => "Lofi Melt",
            Self::SpatialOrbit => "Spatial Orbit",
            Self::DopplerPass => "Doppler Pass",
            Self::VocalHandoff => "Vocal Handoff",
            Self::DropCut => "Drop Cut",
            Self::GateFade => "Gate Fade",
            Self::HarmonicGlide => "Harmonic Glide",
            Self::BreakdownBridge => "Breakdown Bridge",
            Self::FarAway => "Far Away",
            Self::Dampen => "Dampen",
            Self::ThunderDrop => "Thunder Drop",
        }
    }

    pub(super) fn enters_at_end(self) -> bool {
        matches!(
            self,
            Self::HighPassLift
                | Self::EchoOut
                | Self::DubThrow
                | Self::Backspin
                | Self::RewindWash
                | Self::TapeStop
                | Self::PowerDown
                | Self::LoopRoll
                | Self::RiserBuild
                | Self::VocalHandoff
                | Self::DropCut
                | Self::ThunderDrop
        )
    }

    pub(super) fn tail_beats(self) -> usize {
        match self {
            Self::HighPassLift => 2,
            Self::EchoOut => 12,
            Self::DubThrow => 16,
            Self::ReverbWash => 16,
            Self::Backspin => 1,
            Self::RewindWash => 12,
            Self::TapeStop => 1,
            Self::PowerDown => 8,
            Self::LoopRoll => 1,
            Self::StutterGate => 2,
            Self::RiserBuild => 4,
            Self::Downlifter => 8,
            Self::SpatialOrbit => 8,
            Self::VocalHandoff => 8,
            Self::DropCut => 1,
            Self::BreakdownBridge => 4,
            Self::FarAway => 8,
            Self::Dampen => 6,
            Self::ThunderDrop => 12,
            _ => 0,
        }
    }

    // Shared beat-relative curves from the Android CrossMix styles.
    pub(super) fn evaluate(
        self,
        outgoing: bool,
        beat: f32,
        length: f32,
        swap: f32,
        variation: usize,
    ) -> Params {
        let mut out = Params::default();
        let p = (beat / length).clamp(0.0, 1.0);
        let swap_share = (swap / length).clamp(0.1, 1.0);
        match self {
            Self::SilkBlend => {
                if outgoing {
                    // the bass hand-off: whole until the bass goes, then it darkens and falls away
                    out.gain = if beat <= swap {
                        1.0
                    } else {
                        fade_out(ramp(beat, swap, length))
                    };
                    out.high_cut_hz =
                        sweep_down(ramp(beat, swap, length).powf(0.8), OPEN_HZ, 1_600.0);
                } else {
                    out.gain = fade_in(ramp(beat, 0.0, swap));
                    out.low_cut_hz = entry_high_pass(p, 900.0, 0.8 * swap_share);
                }
            }

            Self::BassSwap => {
                if outgoing {
                    // both faders up until the swap, then this one is pulled; only its air goes before that
                    out.gain = if beat <= swap {
                        1.0
                    } else {
                        fade_out(ramp(beat, swap, length))
                    };
                    out.high_cut_hz = sweep_down(ramp(p, 0.3, 1.0), OPEN_HZ, 2_200.0);
                } else {
                    out.gain = fade_in(ramp(beat, 0.0, swap));
                    out.low_cut_hz = entry_high_pass(p, 520.0, 0.9 * swap_share);
                }
            }

            Self::FilterSweep => {
                if outgoing {
                    // front-loaded, so its top is gone early and it settles on a low bed rather than crawling down
                    out.high_cut_hz = sweep_down(p.powf(0.6), OPEN_HZ, 300.0);
                    out.resonance = 0.707 + 0.15 * (PI * p).sin();
                    out.gain = fade_out(ramp(p, 0.6, 1.0));
                } else {
                    out.low_cut_hz = entry_high_pass(p, 1_200.0, 0.6);
                    out.gain = fade_in(ramp(p, 0.0, 0.5));
                }
            }

            Self::HighPassLift => {
                if outgoing {
                    out.low_cut_hz = sweep_up(ramp(p, 0.0, 1.0).powf(1.4), 20.0, 1_900.0);
                    out.resonance = 0.9;
                    out.reverb_send = 0.25 * p;
                    out.gain = cut_at(beat, length);
                } else {
                    out.gain = entry(beat, length, 0.25);
                }
            }

            Self::EchoOut => {
                if outgoing {
                    // the last beat repeats on the beat, so the echoes sound like the song trailing off; it stays open, an echo of a muffled song is only mud
                    out.echo_beats = 1.0;
                    out.echo_send = ramp(beat, length - 1.0, length - 0.05)
                        * cut_at(beat, length + 0.01).max(0.0);
                    out.echo_feedback = 0.45;
                    out.echo_tone = 0.55;
                    out.high_cut_hz =
                        sweep_down(ramp(beat, length - 1.0, length), OPEN_HZ, 9_000.0);
                    out.gain = cut_at(beat, length);
                } else {
                    out.gain = entry(beat, length, 0.5);
                    out.low_cut_hz = sweep_down(ramp(beat, length, length + 2.0), 420.0, 0.0);
                }
            }

            Self::DubThrow => {
                if outgoing {
                    out.echo_beats = 0.5;
                    out.echo_ping_pong = true;
                    out.echo_send = ramp(beat, length - 6.0, length - 1.0)
                        * cut_at(beat, length + 0.01).max(0.0);
                    out.echo_feedback = 0.72;
                    out.echo_tone = 0.25;
                    out.reverb_send = 0.18 * ramp(beat, length - 4.0, length);
                    out.high_cut_hz =
                        sweep_down(ramp(beat, length - 4.0, length), OPEN_HZ, 1_800.0);
                    out.gain = cut_at(beat, length);
                } else {
                    out.gain = entry(beat, length, 1.0);
                    out.high_cut_hz = sweep_up(ramp(beat, length, length + 4.0), 900.0, OPEN_HZ);
                }
            }

            Self::ReverbWash => {
                if outgoing {
                    out.reverb_send = 0.95 * smooth(p);
                    out.reverb_size = 0.9;
                    out.reverb_freeze = ramp(p, 0.8, 1.0) * 0.6;
                    out.high_cut_hz = sweep_down(ramp(p, 0.3, 1.0), OPEN_HZ, 2_200.0);
                    out.gain = fade_out(ramp(p, 0.15, 0.9));
                    out.reverb_send *= cut_at(beat, length + 0.01).max(0.0);
                } else {
                    out.gain = fade_in(ramp(p, 0.35, 1.0));
                    out.high_cut_hz = sweep_up(ramp(p, 0.35, 1.0), 1_200.0, OPEN_HZ);
                    out.reverb_send = 0.3 * (1.0 - ramp(p, 0.6, 1.0));
                }
            }

            Self::Backspin => {
                if outgoing {
                    let spin_beats = if variation % 2 == 0 { 2.0 } else { 1.5 };
                    let t = ramp(beat, length - spin_beats, length);
                    if t > 0.0 {
                        out.deck = Deck::SpinBack;
                        out.deck_amount = t;
                    }
                    out.high_cut_hz = sweep_down(t, OPEN_HZ, 2_400.0);
                    out.gain = cut_at(beat, length);
                } else {
                    out.gain = entry(beat, length, 0.12);
                }
            }

            Self::RewindWash => {
                if outgoing {
                    let t = ramp(beat, length - 2.0, length);
                    if t > 0.0 {
                        out.deck = Deck::SpinBack;
                        out.deck_amount = t;
                    }
                    out.reverb_send = 0.75
                        * ramp(beat, length - 3.0, length - 1.0)
                        * cut_at(beat, length + 0.01).max(0.0);
                    out.reverb_size = 0.92;
                    out.gain = cut_at(beat, length);
                } else {
                    out.gain = entry(beat, length, 0.25);
                    out.high_cut_hz = sweep_up(ramp(beat, length, length + 4.0), 700.0, OPEN_HZ);
                }
            }

            Self::TapeStop => {
                if outgoing {
                    let stop_beats = if variation % 2 == 0 { 2.0 } else { 3.0 };
                    let t = ramp(beat, length - stop_beats, length);
                    if t > 0.0 {
                        out.deck = Deck::TapeStop;
                        out.deck_amount = t;
                    }
                    out.high_cut_hz = sweep_down(t, OPEN_HZ, 1_600.0);
                    out.gain = cut_at(beat, length);
                } else {
                    out.gain = entry(beat, length, 0.12);
                }
            }

            Self::PowerDown => {
                if outgoing {
                    let t = ramp(beat, length - 4.0, length);
                    if t > 0.0 {
                        out.deck = Deck::TapeStop;
                        out.deck_amount = t;
                    }
                    out.high_cut_hz = sweep_down(t, OPEN_HZ, 900.0);
                    out.reverb_send = 0.5 * t * cut_at(beat, length + 0.01).max(0.0);
                    out.gain = cut_at(beat, length);
                } else {
                    out.gain = entry(beat, length, 2.0);
                    out.low_cut_hz = sweep_down(ramp(beat, length, length + 4.0), 650.0, 0.0);
                }
            }

            Self::LoopRoll => {
                if outgoing {
                    // a beat, then half, quarter and eighth beats: the roll speeds up into the drop
                    let roll_start = length - 4.0;
                    if beat >= roll_start {
                        let step = ((beat - roll_start) as i32).clamp(0, 3);
                        out.deck = Deck::Loop;
                        out.deck_amount = 1.0 / (1_u32 << step) as f32;
                        out.deck_mark = roll_start + step as f32;
                    }
                    out.low_cut_hz = sweep_up(ramp(beat, roll_start - 4.0, length), 20.0, 1_300.0);
                    out.gain = cut_at(beat, length);
                } else {
                    out.gain = entry(beat, length, 0.06);
                }
            }

            Self::StutterGate => {
                if outgoing {
                    out.gate_division = if variation % 2 == 0 { 4.0 } else { 2.0 };
                    out.gate_depth = 0.9 * smooth(ramp(p, 0.1, 0.8));
                    out.gate_duty = 0.55 - 0.3 * p;
                    out.echo_send = 0.18 * ramp(p, 0.5, 1.0);
                    out.echo_beats = 0.25;
                    out.gain = fade_out(ramp(p, 0.75, 1.0));
                } else {
                    out.gain = fade_in(ramp(p, 0.35, 0.85));
                }
            }

            Self::RiserBuild => {
                if outgoing {
                    out.noise_level = 0.3 * ramp(p, 0.2, 1.0).powf(1.6) * cut_at(beat, length);
                    out.noise_hz = sweep_up(ramp(p, 0.2, 1.0), 350.0, 9_000.0);
                    out.low_cut_hz = sweep_up(ramp(p, 0.3, 1.0), 20.0, 850.0);
                    out.reverb_send =
                        0.35 * ramp(p, 0.4, 1.0) * cut_at(beat, length + 0.01).max(0.0);
                    out.gain = cut_at(beat, length);
                } else {
                    out.gain = entry(beat, length, 0.03);
                    out.low_band = 1.0 + 0.18 * (1.0 - ramp(beat, length, length + 1.0));
                }
            }

            Self::Downlifter => {
                if outgoing {
                    out.noise_level = 0.22 * (1.0 - ramp(p, 0.05, 0.6)) * ramp(p, 0.0, 0.05);
                    out.noise_hz = sweep_down(ramp(p, 0.0, 0.6), 7_000.0, 280.0);
                    out.high_cut_hz = sweep_down(ramp(p, 0.0, 0.8), OPEN_HZ, 600.0);
                    out.reverb_send = 0.45 * ramp(p, 0.1, 0.7);
                    out.gain = fade_out(ramp(p, 0.2, 1.0));
                } else {
                    out.gain = fade_in(ramp(p, 0.3, 1.0));
                    out.high_cut_hz = sweep_up(ramp(p, 0.3, 1.0), 1_800.0, OPEN_HZ);
                }
            }

            Self::PhaserGlide => {
                if outgoing {
                    out.flanger_mix = 0.65 * smooth(ramp(p, 0.0, 0.6));
                    out.flanger_rate_hz = 0.2 + 0.3 * p;
                    out.gain = fade_out(ramp(p, 0.2, 1.0));
                } else {
                    out.flanger_mix = 0.5 * (1.0 - ramp(p, 0.4, 1.0));
                    out.flanger_rate_hz = 0.35;
                    out.gain = fade_in(ramp(p, 0.0, 0.8));
                }
            }

            Self::LofiMelt => {
                if outgoing {
                    out.crush = 0.85 * smooth(ramp(p, 0.0, 0.8));
                    out.high_cut_hz = sweep_down(ramp(p, 0.0, 1.0), OPEN_HZ, 2_800.0);
                    out.width = 1.0 - 0.6 * p;
                    out.gain = fade_out(ramp(p, 0.25, 1.0));
                } else {
                    out.gain = fade_in(ramp(p, 0.1, 0.9));
                    out.high_cut_hz = sweep_up(ramp(p, 0.1, 1.0), 2_800.0, OPEN_HZ);
                    out.crush = 0.35 * (1.0 - ramp(p, 0.2, 0.7));
                }
            }

            Self::SpatialOrbit => {
                if outgoing {
                    out.orbit = smooth(ramp(p, 0.0, 0.8));
                    out.orbit_beats = if variation % 2 == 0 { 8.0 } else { 16.0 };
                    out.width = 1.0 + 0.6 * p;
                    out.reverb_send =
                        0.55 * ramp(p, 0.2, 1.0) * cut_at(beat, length + 0.01).max(0.0);
                    out.gain = fade_out(ramp(p, 0.3, 1.0));
                } else {
                    // arrives from the other side and settles in the middle, narrow to wide
                    out.pan = -0.75 * (1.0 - smooth(ramp(p, 0.2, 1.0)));
                    out.width = 0.3 + 0.7 * ramp(p, 0.3, 1.0);
                    out.gain = fade_in(ramp(p, 0.15, 0.9));
                }
            }

            Self::DopplerPass => {
                if outgoing {
                    out.pan = 0.85 * smooth(p);
                    out.high_cut_hz = sweep_down(ramp(p, 0.3, 1.0), OPEN_HZ, 1_500.0);
                    out.gain = fade_out(ramp(p, 0.2, 1.0));
                } else {
                    out.pan = -0.85 * (1.0 - smooth(p));
                    out.high_cut_hz = sweep_up(ramp(p, 0.0, 0.7), 1_500.0, OPEN_HZ);
                    out.gain = fade_in(ramp(p, 0.0, 0.8));
                }
            }

            Self::VocalHandoff => {
                if outgoing {
                    // the last line rings out into a room while the song itself steps aside
                    out.reverb_send = 0.7
                        * ramp(beat, length - 1.0, length)
                        * cut_at(beat, length + 1.0).max(0.0);
                    out.reverb_size = 0.88;
                    out.gain = cut_at(beat, length + 0.5);
                    out.high_cut_hz =
                        sweep_down(ramp(beat, length - 1.0, length + 0.5), OPEN_HZ, 3_000.0);
                } else {
                    out.gain = entry(beat, length, 1.0);
                    out.low_cut_hz = sweep_down(ramp(beat, length, length + 2.0), 300.0, 0.0);
                }
            }

            Self::DropCut => {
                if outgoing {
                    out.low_cut_hz = sweep_up(ramp(beat, length - 2.0, length), 20.0, 650.0);
                    out.gain = cut_at(beat, length);
                } else {
                    out.gain = entry(beat, length, 0.03);
                }
            }

            Self::GateFade => {
                if outgoing {
                    out.gate_division = 2.0;
                    out.gate_depth = smooth(ramp(p, 0.0, 0.4));
                    out.gate_duty = 0.9 - 0.75 * p;
                    out.gain = fade_out(ramp(p, 0.6, 1.0));
                } else {
                    out.gain = fade_in(ramp(p, 0.0, 0.6));
                }
            }

            Self::HarmonicGlide => {
                if outgoing {
                    // two songs in keys that sit together: the mids cross over slowly, the bass on the swap
                    out.mid_band = 1.0 - 0.4 * ramp(p, 0.3, 0.7);
                    out.high_cut_hz = sweep_down(ramp(p, 0.4, 1.0), OPEN_HZ, 8_000.0);
                    out.gain = if beat <= swap {
                        1.0
                    } else {
                        fade_out(ramp(beat, swap, length))
                    };
                } else {
                    out.mid_band = 0.5 + 0.5 * ramp(p, 0.3, 0.7);
                    out.gain = fade_in(ramp(beat, 0.0, swap));
                    out.low_cut_hz = entry_high_pass(p, 320.0, 0.8 * swap_share);
                }
            }

            Self::BreakdownBridge => {
                if outgoing {
                    out.high_cut_hz = sweep_down(ramp(p, 0.0, 0.35), OPEN_HZ, 480.0);
                    out.resonance = 0.85;
                    out.reverb_send = 0.3 * ramp(p, 0.2, 0.7);
                    out.gain = fade_out(ramp(p, 0.4, 0.85));
                } else {
                    out.high_cut_hz = sweep_up(ramp(p, 0.6, 1.0), 480.0, OPEN_HZ);
                    out.resonance = 0.85 - 0.15 * ramp(p, 0.6, 1.0);
                    out.gain = fade_in(ramp(p, 0.15, 0.55));
                }
            }

            Self::FarAway => {
                if outgoing {
                    // drifts off to one side getting smaller and further away, while the next one arrives clear in front
                    out.recede(
                        smooth(ramp(p, 0.0, 0.8)),
                        if variation % 2 == 0 { -1.0 } else { 1.0 },
                        1.0,
                    );
                    out.gain *= fade_out(ramp(p, 0.55, 1.0));
                } else {
                    out.gain = fade_in(ramp(p, 0.0, 0.3));
                    out.low_cut_hz = entry_high_pass(p, 700.0, 0.5);
                }
            }

            Self::Dampen => {
                if outgoing {
                    // the way apple music leaves a song: closed off behind a wall, muffled and small, while the next one comes in clear in front
                    out.recede(0.85 * smooth(ramp(p, 0.0, 0.35)), 0.0, 0.6);
                    out.gain *= fade_out(ramp(p, 0.4, 1.0));
                } else {
                    out.gain = fade_in(ramp(p, 0.0, 0.3));
                    out.low_cut_hz = entry_high_pass(p, 500.0, 0.4);
                }
            }

            Self::ThunderDrop => {
                if outgoing {
                    out.low_band = 1.0 - ramp(beat, length - 2.0, length - 1.0);
                    out.echo_beats = 0.75;
                    out.echo_send = 0.7
                        * ramp(beat, length - 2.0, length - 0.5)
                        * cut_at(beat, length + 0.01).max(0.0);
                    out.echo_feedback = 0.55;
                    out.reverb_send = 0.45
                        * ramp(beat, length - 2.0, length)
                        * cut_at(beat, length + 0.01).max(0.0);
                    out.gain = cut_at(beat, length);
                } else {
                    out.gain = entry(beat, length, 0.03);
                    out.low_band = 1.0 + 0.25 * (1.0 - ramp(beat, length, length + 1.0));
                }
            }
        }
        if !self.enters_at_end() {
            let handed = ramp(beat, swap - 0.5, swap);
            out.bass_cut = if outgoing { handed } else { 1.0 - handed };
        }
        if outgoing {
            let feed = cut_at(beat, length + 1.0);
            out.echo_send *= feed;
            out.reverb_send *= feed;
            out.noise_level *= feed;
        } else if beat < 0.0 {
            out.gain = 0.0;
            out.echo_send = 0.0;
            out.reverb_send = 0.0;
            out.noise_level = 0.0;
        }
        out
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Deck {
    Live,
    Loop,
    SpinBack,
    TapeStop,
}

#[derive(Clone, Copy)]
pub(super) struct Params {
    pub gain: f32,
    pub low_cut_hz: f32,
    pub high_cut_hz: f32,
    pub resonance: f32,
    pub low_band: f32,
    pub mid_band: f32,
    pub high_band: f32,
    pub bass_cut: f32,
    pub echo_send: f32,
    pub echo_beats: f32,
    pub echo_feedback: f32,
    pub echo_tone: f32,
    pub echo_ping_pong: bool,
    pub reverb_send: f32,
    pub reverb_size: f32,
    pub reverb_freeze: f32,
    pub gate_depth: f32,
    pub gate_division: f32,
    pub gate_duty: f32,
    pub flanger_mix: f32,
    pub flanger_rate_hz: f32,
    pub crush: f32,
    pub pan: f32,
    pub width: f32,
    pub orbit: f32,
    pub orbit_beats: f32,
    pub noise_level: f32,
    pub noise_hz: f32,
    pub deck: Deck,
    pub deck_amount: f32,
    pub deck_mark: f32,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            gain: 1.0,
            low_cut_hz: 0.0,
            high_cut_hz: OPEN_HZ,
            resonance: 0.707,
            low_band: 1.0,
            mid_band: 1.0,
            high_band: 1.0,
            bass_cut: 0.0,
            echo_send: 0.0,
            echo_beats: 0.75,
            echo_feedback: 0.45,
            echo_tone: 0.6,
            echo_ping_pong: false,
            reverb_send: 0.0,
            reverb_size: 0.84,
            reverb_freeze: 0.0,
            gate_depth: 0.0,
            gate_division: 4.0,
            gate_duty: 0.5,
            flanger_mix: 0.0,
            flanger_rate_hz: 0.3,
            crush: 0.0,
            pan: 0.0,
            width: 1.0,
            orbit: 0.0,
            orbit_beats: 8.0,
            noise_level: 0.0,
            noise_hz: 1000.0,
            deck: Deck::Live,
            deck_amount: 0.0,
            deck_mark: 0.0,
        }
    }
}

impl Params {
    pub(super) fn yield_voice(&mut self, outgoing: bool, beat: f32, length: f32, swap: f32, amount: f32) {
        if amount <= 0.0 {
            return;
        }
        let p = (beat / length).clamp(0.0, 1.0);
        if outgoing {
            let cut = sweep_down(amount * smooth(ramp(p, 0.05, 0.5)), OPEN_HZ, 1_600.0);
            self.high_cut_hz = self.high_cut_hz.min(cut);
            self.gain *= 1.0 - 0.25 * amount * smooth(ramp(p, 0.1, 0.6));
            self.gain *= 1.0 - amount * smooth(ramp(beat, swap, swap + (length - swap) * 0.5));
        } else {
            let open = (swap / length).clamp(0.1, 1.0);
            let top = 700.0 + 1_700.0 * amount;
            let cut = sweep_down(ramp(p, open * (0.3 + 0.4 * amount), open), top, 0.0);
            self.low_cut_hz = self.low_cut_hz.max(cut);
        }
    }

    fn recede(&mut self, distance: f32, side: f32, room: f32) {
        let d = distance.clamp(0.0, 1.0);
        self.gain *= 10.0_f32.powf(-12.0 * d.powf(1.25) / 20.0);
        self.high_cut_hz = self
            .high_cut_hz
            .min(sweep_down(d.powf(0.85), OPEN_HZ, 950.0));
        self.resonance += (0.62 - self.resonance) * d;
        self.mid_band *= 1.0 - 0.4 * d;
        self.width *= 1.0 - 0.8 * d;
        self.pan = (self.pan + side * 0.6 * d).clamp(-1.0, 1.0);
        self.reverb_send = self.reverb_send.max(0.3 * d * room);
    }
}

pub(super) fn ramp(x: f32, a: f32, b: f32) -> f32 {
    ((x - a) / (b - a)).clamp(0.0, 1.0)
}

fn smooth(x: f32) -> f32 {
    x * x * (3.0 - 2.0 * x)
}

fn fade_out(x: f32) -> f32 {
    (x * FRAC_PI_2).cos()
}

fn fade_in(x: f32) -> f32 {
    (x * FRAC_PI_2).sin()
}

fn cut_at(beat: f32, at: f32) -> f32 {
    1.0 - ramp(beat, at - 0.0625, at)
}

fn entry(beat: f32, at: f32, over: f32) -> f32 {
    fade_in(ramp(beat, at, at + over))
}

fn entry_high_pass(p: f32, top: f32, open_by: f32) -> f32 {
    let remain = 1.0 - ramp(p, 0.0, open_by);
    if remain <= 0.0 {
        0.0
    } else {
        20.0 * (top / 20.0).powf(remain.powf(0.35))
    }
}

fn sweep_down(t: f32, from: f32, to: f32) -> f32 {
    sweep_up(t, from, to)
}

fn sweep_up(t: f32, from: f32, to: f32) -> f32 {
    if t <= 0.0 {
        return from;
    }
    if t >= 1.0 || (t >= 0.98 && to <= 0.0) {
        return to;
    }
    let a = from.max(20.0);
    a * (to.max(20.0) / a).powf(t)
}
