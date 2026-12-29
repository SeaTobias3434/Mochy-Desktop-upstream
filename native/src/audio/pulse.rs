// Use the desktop sound server directly when the default device is an ALSA
// PulseAudio bridge. Explicit device selection and ALSA-only hosts keep CPAL.
use super::Shared;
use libloading::Library;
use std::{
    ffi::{c_char, c_int, c_void},
    ptr,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::Duration,
};

#[repr(C)]
struct Spec {
    format: c_int,
    rate: u32,
    channels: u8,
}
#[repr(C)]
struct Attr {
    maxlength: u32,
    tlength: u32,
    prebuf: u32,
    minreq: u32,
    fragsize: u32,
}
type New = unsafe extern "C" fn(
    *const c_char,
    *const c_char,
    c_int,
    *const c_char,
    *const c_char,
    *const Spec,
    *const c_void,
    *const Attr,
    *mut c_int,
) -> *mut c_void;
type Write = unsafe extern "C" fn(*mut c_void, *const c_void, usize, *mut c_int) -> c_int;
type Free = unsafe extern "C" fn(*mut c_void);

pub(super) struct Stream(Arc<AtomicBool>);
impl Drop for Stream {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

pub(super) fn open(
    shared: Arc<Shared>,
    mut render: impl FnMut(&mut [f32]) + Send + 'static,
) -> Option<Stream> {
    let stop = Arc::new(AtomicBool::new(false));
    let worker_stop = stop.clone();
    let (tx, rx) = mpsc::sync_channel(0);
    std::thread::Builder::new()
        .name("mochy-pulse".into())
        .spawn(move || {
            // Resolve the optional system library at runtime. Only this worker
            // owns the connection. All ABI pointers remain live until free().
            unsafe {
                let Ok(lib) = Library::new("libpulse-simple.so.0") else {
                    return;
                };
                let Ok(new) = lib.get::<New>(b"pa_simple_new\0") else {
                    return;
                };
                let Ok(write) = lib.get::<Write>(b"pa_simple_write\0") else {
                    return;
                };
                let Ok(free) = lib.get::<Free>(b"pa_simple_free\0") else {
                    return;
                };
                // PA_SAMPLE_FLOAT32LE, PA_STREAM_PLAYBACK, 60 ms stereo buffer.
                let spec = Spec {
                    format: 5,
                    rate: 48000,
                    channels: 2,
                };
                let attr = Attr {
                    maxlength: u32::MAX,
                    tlength: 2880 * 8,
                    prebuf: u32::MAX,
                    minreq: 480 * 8,
                    fragsize: u32::MAX,
                };
                let mut error = 0;
                let handle = new(
                    ptr::null(),
                    c"Mochy".as_ptr(),
                    1,
                    ptr::null(),
                    c"Music".as_ptr(),
                    &spec,
                    ptr::null(),
                    &attr,
                    &mut error,
                );
                if handle.is_null() {
                    return;
                }
                if tx.send(()).is_ok() {
                    let mut data = [0.0f32; 960];
                    while !worker_stop.load(Ordering::Acquire) {
                        render(&mut data);
                        if write(
                            handle,
                            data.as_ptr().cast(),
                            std::mem::size_of_val(&data),
                            &mut error,
                        ) < 0
                        {
                            if !worker_stop.load(Ordering::Acquire) {
                                crate::diag::log(&format!(
                                    "PulseAudio disconnected ({error}), reopening output"
                                ));
                                shared.lost.store(true, Ordering::Release);
                            }
                            break;
                        }
                    }
                }
                free(handle);
            }
        })
        .ok()?;
    rx.recv_timeout(Duration::from_millis(600)).ok()?;
    crate::diag::log("audio: PulseAudio native 48000 Hz stereo");
    Some(Stream(stop))
}
