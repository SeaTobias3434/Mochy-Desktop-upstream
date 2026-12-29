// Waveform-similarity overlap-add. Grains play at their original sample rate;
// only the distance between source grains changes.
pub(super) struct Stretch {
    speed: f64,
    hop: usize,
    overlap: usize,
    search: usize,
    source: Vec<f32>,
    position: f64,
    tail: Vec<f32>,
    eof: bool,
}

impl Stretch {
    pub(super) fn set_speed(&mut self, speed: f64) {
        self.speed = speed;
    }

    pub(super) fn new(rate: u32, speed: f64) -> Option<Self> {
        (speed > 1.0005).then(|| Self {
            speed,
            hop: (rate / 50) as usize,
            overlap: (rate / 100) as usize,
            search: (rate / 80) as usize,
            source: Vec::new(),
            position: 0.0,
            tail: Vec::new(),
            eof: false,
        })
    }

    pub(super) fn render(&mut self, limit: usize, mut read: impl FnMut() -> Option<Vec<f32>>) -> Option<Vec<f32>> {
        let nominal = self.position.round() as usize;
        let frames = limit.min(self.hop);
        let required = nominal + self.search + frames + self.overlap;
        while self.source.len() / 2 < required && !self.eof {
            match read() {
                Some(samples) => self.source.extend(samples),
                None => self.eof = true,
            }
        }
        let available = self.source.len() / 2;
        if nominal >= available || frames == 0 {
            return None;
        }
        let start = if self.tail.is_empty() || available < required {
            nominal
        } else {
            let candidates = nominal.saturating_sub(self.search)..=nominal + self.search;
            candidates.step_by(4).max_by(|&a, &b| self.similarity(a, nominal).total_cmp(&self.similarity(b, nominal))).unwrap_or(nominal)
        };
        let count = frames.min(available - start);
        let mut output = self.source[start * 2..(start + count) * 2].to_vec();
        Self::overlap(&self.tail, &mut output);
        let end = start + count;
        self.tail.clear();
        self.tail.extend_from_slice(&self.source[end * 2..(end + self.overlap).min(available) * 2]);
        self.position += count as f64 * self.speed;
        let discard = (self.position.floor() as usize).saturating_sub(self.search).min(available);
        self.source.drain(..discard * 2);
        self.position -= discard as f64;
        Some(output)
    }

    fn similarity(&self, start: usize, nominal: usize) -> f32 {
        let candidate = &self.source[start * 2..];
        let mut dot = 0.0;
        let mut energy = 0.0;
        let mut reference = 0.0;
        for i in (0..self.tail.len()).step_by(8) {
            for ch in 0..2 {
                let (a, b) = (self.tail[i + ch], candidate[i + ch]);
                dot += a * b;
                energy += b * b;
                reference += a * a;
            }
        }
        dot / (reference * energy).sqrt().max(1e-12)
            - 0.02 * start.abs_diff(nominal) as f32 / self.search.max(1) as f32
    }

    fn overlap(tail: &[f32], output: &mut [f32]) {
        let frames = (tail.len() / 2).max(1) as f32;
        for (i, (previous, sample)) in tail.iter().zip(output).enumerate() {
            let weight = ((i / 2) as f32 + 1.0) / frames;
            *sample = previous * (1.0 - weight) + *sample * weight;
        }
    }

    pub(super) fn finish(mut self) -> Vec<f32> {
        let frame = (self.position.round() as usize).min(self.source.len() / 2);
        self.source.drain(..frame * 2);
        Self::overlap(&self.tail, &mut self.source);
        self.source
    }
}

#[cfg(test)]
mod tests {
    use super::Stretch;

    #[test]
    fn shortens_audio_and_keeps_its_pitch() {
        let rate = 24_000;
        let speed = 1.10;
        let tone = |i: usize| (std::f64::consts::TAU * 440.0 * i as f64 / f64::from(rate)).sin() as f32;
        let source: Vec<_> = (0..rate as usize * 3).flat_map(|i| [tone(i), tone(i)]).collect();
        let mut chunks = source.chunks(1024);
        let mut stretch = Stretch::new(rate, speed).unwrap();
        let mut result = Vec::new();
        while let Some(grain) = stretch.render(1024, || chunks.next().map(<[f32]>::to_vec)) {
            result.extend(grain);
        }
        let expected = rate as f64 * 3.0 / speed;
        assert!((result.len() as f64 / 2.0 - expected).abs() < 100.0);
        let crossings = result.chunks_exact(2).map(|frame| frame[0]).collect::<Vec<_>>()
            .windows(2).filter(|pair| pair[0] < 0.0 && pair[1] >= 0.0).count();
        let pitch = crossings as f64 * f64::from(rate) / (result.len() as f64 / 2.0);
        assert!((pitch - 440.0).abs() < 5.0, "{pitch}");
    }
}
