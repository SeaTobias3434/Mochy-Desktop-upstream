//! Buffered output for the Linux default PCM. Keep a whole queue of periods
//! ready before starting, including when dmix fixes the period at 1024 frames.
use super::{renderer, Shared};
use alsa::{
    pcm::{Access, Format, HwParams, PCM},
    Direction, ValueOr,
};
use rtrb::Consumer;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

pub(super) struct Stream {
    stop: Arc<AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

fn prefill(capacity: u64, period: u64) -> u64 {
    // Leave one period free for devices whose buffer is not a multiple of the period.
    (capacity / period).saturating_sub(1).clamp(1, 5) * period
}

pub(super) fn open(
    shared: Arc<Shared>,
    make_ring: &mut impl FnMut(u32, usize) -> Consumer<f32>,
) -> Result<(Stream, u32), Box<dyn std::error::Error>> {
    let pcm = PCM::new("default", Direction::Playback, true)?;
    let rate = {
        let hw = HwParams::any(&pcm)?;
        hw.set_access(Access::RWInterleaved)?;
        hw.set_format(Format::float())?;
        hw.set_channels(2)?;
        let rate = hw.set_rate_near(48000, ValueOr::Nearest)?;
        let period = hw.set_period_size_near((rate / 50).into(), ValueOr::Nearest)?;
        hw.set_buffer_size_near(period * 6)?;
        pcm.hw_params(&hw)?;
        rate
    };
    let (capacity, period) = pcm.get_params()?;
    if period == 0 || period > u64::from(rate) / 10 || capacity < 2 * period {
        return Err("unsupported PCM timing".into());
    }
    let threshold = prefill(capacity, period);
    {
        let sw = pcm.sw_params_current()?;
        sw.set_start_threshold(threshold as _)?;
        sw.set_avail_min(period as _)?;
        pcm.sw_params(&sw)?;
    }
    pcm.prepare()?;
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let mut render = renderer(shared.clone(), make_ring(rate, 2), rate, 2);
    let worker = std::thread::Builder::new()
        .name("mochy-alsa".into())
        .spawn(move || {
            let result = (|| -> alsa::Result<()> {
                let io = pcm.io_f32()?;
                let mut data = vec![0.0; period as usize * 2];
                let mut offset = data.len();
                while !flag.load(Ordering::Acquire) {
                    if offset == data.len() {
                        render(&mut data);
                        offset = 0;
                    }
                    // Never discard rendered samples on short writes or EAGAIN.
                    match io.writei(&data[offset..]) {
                        Ok(n) if n > 0 => offset += n * 2,
                        Err(e) if e.errno() != 11 => {
                            crate::diag::log(&format!("ALSA recovery: {e}"));
                            pcm.try_recover(e, true)?;
                        }
                        _ => {
                            pcm.wait(Some(40))?;
                        }
                    }
                }
                Ok(())
            })();
            let _ = pcm.drop();
            if let Err(e) = result {
                crate::diag::log(&format!("ALSA stream error: {e}"));
                shared.lost.store(true, Ordering::Release);
            }
        })?;
    crate::diag::log(&format!(
        "ALSA default: rate={rate} period={period} buffer={capacity} prefill={threshold}"
    ));
    Ok((
        Stream {
            stop,
            worker: Some(worker),
        },
        rate,
    ))
}

#[test]
fn prefill_respects_negotiated_capacity() {
    assert_eq!(prefill(16384, 1024), 5120);
    assert_eq!(prefill(6144, 1024), 5120);
    assert_eq!(prefill(2048, 1024), 1024);
    assert_eq!(prefill(4500, 1024), 3072);
}
