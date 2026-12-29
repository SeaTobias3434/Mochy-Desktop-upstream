pub(crate) const EIGHT_D_DEFAULT_SPEED: f32 = 0.15;
pub(crate) const EIGHT_D_MIN_SPEED: f32 = 0.05;
pub(crate) const EIGHT_D_MAX_SPEED: f32 = 0.50;
pub(crate) const EIGHT_D_DEFAULT_DEPTH: f32 = 0.85;

#[derive(Clone, Copy)]
pub(crate) struct EightDSettings {
    pub speed_hz: f32,
    // Zero also represents a disabled effect.
    pub depth: f32,
}

impl EightDSettings {
    pub(super) fn packed(self) -> u64 {
        let speed = self.speed_hz.clamp(EIGHT_D_MIN_SPEED, EIGHT_D_MAX_SPEED).to_bits();
        let depth = self.depth.clamp(0.0, 1.0).to_bits();
        (u64::from(speed) << 32) | u64::from(depth)
    }

    pub(super) fn unpack(packed: u64) -> Self {
        Self {
            speed_hz: f32::from_bits((packed >> 32) as u32),
            depth: f32::from_bits(packed as u32),
        }
    }
}

// Effects run on the output thread, with delay buffers allocated when the device opens.
pub(super) struct Effects {
    mono_mix: f32,
    reverb_mix: f32,
    rotation_depth: f32,
    rotation_phase: f64,
    sample_seconds: f64,
    step: f32,
    room: Vec<[Delay; 4]>,
}

impl Effects {
    pub(super) fn new(rate: u32, channels: usize) -> Self {
        Self {
            mono_mix: 0.0,
            reverb_mix: 0.0,
            rotation_depth: 0.0,
            rotation_phase: 0.0,
            sample_seconds: 1.0 / f64::from(rate.max(1)),
            step: 1.0 / (rate as f32 * 0.015).max(1.0),
            room: (0..channels)
                .map(|channel| {
                    [29.7, 37.1, 41.1, 43.7].map(|ms| {
                        let spread = 1.3 * (channel % 2) as f32;
                        Delay::new(((ms + spread) * rate as f32 / 1000.0).round().max(1.0) as usize)
                    })
                })
                .collect(),
        }
    }

    pub(super) fn clear_room(&mut self) {
        if self.reverb_mix == 0.0 {
            return;
        }
        for delays in &mut self.room {
            for delay in delays {
                delay.samples.fill(0.0);
                delay.damped = 0.0;
            }
        }
    }

    pub(super) fn active(&self, mono: bool, reverb: f32, eight_d: EightDSettings) -> bool {
        mono || reverb > 0.0 || self.mono_mix > 0.0 || self.reverb_mix > 0.0
            || self.rotation_depth > 0.0 || (!mono && self.room.len() == 2 && eight_d.depth > 0.0)
    }

    pub(super) fn process_frame(&mut self, frame: &mut [f32], mono: bool, reverb: f32, eight_d: EightDSettings) {
        self.mono_mix = approach(self.mono_mix, if mono { 1.0 } else { 0.0 }, self.step);
        let wet = approach(self.reverb_mix, reverb, self.step);
        if wet > 0.0 {
            for (sample, delays) in frame.iter_mut().zip(&mut self.room) {
                let reflected = delays.iter_mut().map(|delay| delay.process(*sample)).sum::<f32>() * 0.25;
                *sample += (reflected - *sample) * wet;
            }
        } else if self.reverb_mix > 0.0 {
            self.clear_room();
        }
        self.reverb_mix = wet;

        if let [left, right] = frame {
            let target_depth = if mono { 0.0 } else { eight_d.depth };
            self.rotation_depth = approach(self.rotation_depth, target_depth, self.step);
            if self.rotation_depth > 0.0 {
                let pan = (std::f64::consts::TAU * self.rotation_phase).sin() as f32 * self.rotation_depth;
                // Attenuate the far channel so the original stereo image stays centered at zero depth
                // and the rotation cannot add gain above the dry signal.
                *left *= (1.0 - pan.max(0.0)).sqrt();
                *right *= (1.0 + pan.min(0.0)).sqrt();
                self.rotation_phase += f64::from(eight_d.speed_hz) * self.sample_seconds;
                self.rotation_phase = self.rotation_phase.fract();
            } else {
                self.rotation_phase = 0.0;
            }
        }

        if self.mono_mix > 0.0 && frame.len() > 1 {
            let center = frame.iter().sum::<f32>() / frame.len() as f32;
            for sample in frame {
                *sample += (center - *sample) * self.mono_mix;
            }
        }
    }
}

fn approach(current: f32, target: f32, step: f32) -> f32 {
    current + (target - current).clamp(-step, step)
}

struct Delay {
    samples: Vec<f32>,
    cursor: usize,
    damped: f32,
}

impl Delay {
    fn new(frames: usize) -> Self {
        Self { samples: vec![0.0; frames], cursor: 0, damped: 0.0 }
    }

    fn process(&mut self, input: f32) -> f32 {
        let reflected = self.samples[self.cursor];
        self.damped += (reflected - self.damped) * 0.4;
        // Keep sustained wet gain at or below unity and absorb high frequencies on each reflection.
        self.samples[self.cursor] = input * 0.42 + self.damped * 0.58;
        self.cursor += 1;
        if self.cursor == self.samples.len() {
            self.cursor = 0;
        }
        reflected
    }
}

#[cfg(test)]
mod tests {
    use super::{Effects, EightDSettings, EIGHT_D_DEFAULT_SPEED};

    const NO_ROTATION: EightDSettings = EightDSettings { speed_hz: EIGHT_D_DEFAULT_SPEED, depth: 0.0 };

    #[test]
    fn mono_centers_audio_even_with_stereo_reverb_enabled() {
        let mut effects = Effects::new(48_000, 2);
        for _ in 0..3_000 {
            effects.process_frame(&mut [0.0; 2], true, 0.25, NO_ROTATION);
        }
        let mut frame = [0.8, 0.0];
        effects.process_frame(&mut frame, true, 0.25, NO_ROTATION);
        assert!(frame.iter().all(|sample| (sample - 0.3).abs() < f32::EPSILON));
        for _ in 0..3_000 {
            let mut frame = [0.0; 2];
            effects.process_frame(&mut frame, true, 0.25, NO_ROTATION);
            assert!((frame[0] - frame[1]).abs() < f32::EPSILON);
        }
    }

    #[test]
    fn reverb_reflects_audio_and_can_clear_on_seek() {
        let mut effects = Effects::new(48_000, 2);
        for _ in 0..3_000 {
            effects.process_frame(&mut [0.0; 2], false, 0.25, NO_ROTATION);
        }
        let mut impulse = [1.0, 0.0];
        effects.process_frame(&mut impulse, false, 0.25, NO_ROTATION);
        assert_eq!(impulse, [0.75, 0.0]);
        let found_reflection = (0..2_000).any(|_| {
            let mut frame = [0.0; 2];
            effects.process_frame(&mut frame, false, 0.25, NO_ROTATION);
            frame[0] > 0.01
        });
        assert!(found_reflection);
        effects.clear_room();
        for _ in 0..3_000 {
            let mut frame = [0.0; 2];
            effects.process_frame(&mut frame, false, 0.25, NO_ROTATION);
            assert_eq!(frame, [0.0; 2]);
        }
    }

    #[test]
    fn eight_d_rotates_at_the_selected_speed_and_depth() {
        let sample = |speed_hz, depth, time_ms| {
            let settings = EightDSettings { speed_hz, depth };
            let mut effects = Effects::new(1_000, 2);
            for _ in 0..time_ms {
                effects.process_frame(&mut [0.0; 2], false, 0.0, settings);
            }
            let mut frame = [1.0; 2];
            effects.process_frame(&mut frame, false, 0.0, settings);
            frame
        };
        assert_eq!(sample(0.50, 0.0, 500), [1.0; 2]);
        let right = sample(0.50, 1.0, 500);
        assert!(right[0] < 0.01 && right[1] == 1.0);
        let left = sample(0.50, 1.0, 1_500);
        assert!(left[0] == 1.0 && left[1] < 0.01);
        assert!(sample(0.25, 1.0, 500)[0] > 0.5);
        assert!(sample(0.50, 0.25, 500)[0] > 0.85);
    }

    #[test]
    fn eight_d_preserves_mono_and_multichannel_outputs() {
        let settings = EightDSettings { speed_hz: 0.50, depth: 1.0 };
        assert!(!Effects::new(1_000, 1).active(false, 0.0, settings));
        assert!(!Effects::new(1_000, 6).active(false, 0.0, settings));
        let mut effects = Effects::new(1_000, 2);
        for _ in 0..500 {
            effects.process_frame(&mut [1.0, 0.0], true, 0.0, settings);
        }
        let mut frame = [1.0, 0.0];
        effects.process_frame(&mut frame, true, 0.0, settings);
        assert_eq!(frame, [0.5; 2]);
    }
}
