use super::{
    ActiveEventLoop, Window, WindowAttributes, MIN_HEIGHT, MIN_WIDTH, WINDOW_HEIGHT, WINDOW_WIDTH,
};
use winit::{
    dpi::{PhysicalPosition, PhysicalSize},
    platform::windows::MonitorHandleExtWindows,
};

#[repr(C)]
#[derive(Default)]
struct MonitorInfo {
    size: u32,
    monitor: [i32; 4],
    work: [i32; 4],
    flags: u32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetMonitorInfoW(handle: isize, info: *mut MonitorInfo) -> i32;
}

fn path() -> std::path::PathBuf {
    mochy_core::profiles::active_data_dir().join("window.json")
}

pub fn save(window: &Window) {
    if window.is_maximized() || window.is_minimized() == Some(true) || window.fullscreen().is_some()
    {
        return;
    }
    let Ok(pos) = window.outer_position() else {
        return;
    };
    let size = window.inner_size();
    if size.width > 0 && size.height > 0 {
        let bounds = [pos.x, pos.y, size.width as i32, size.height as i32];
        let _ = std::fs::write(path(), serde_json::json!(bounds).to_string());
    }
}

fn axis(
    start: i32,
    end: i32,
    scale: f32,
    min: f32,
    default: f32,
    saved: Option<(i32, i32)>,
) -> (i32, i32, i32) {
    let span = (end - start).max(1);
    let minimum = ((min * scale).round() as i32).clamp(1, span);
    let (pos, size) = saved.unwrap_or_else(|| {
        let size = ((default * scale) as i32)
            .min(span - (48.0 * scale) as i32)
            .max(minimum);
        (start + (span - size) / 2, size)
    });
    let size = size.clamp(minimum, span);
    (pos.clamp(start, end - size), size, minimum)
}

pub fn restore(event_loop: &ActiveEventLoop, attrs: WindowAttributes) -> WindowAttributes {
    let mut saved = std::fs::read(path())
        .ok()
        .and_then(|v| serde_json::from_slice::<[i32; 4]>(&v).ok());
    let previous = saved.and_then(|[x, y, w, h]| {
        event_loop.available_monitors().find(|m| {
            let p = m.position();
            let size = m.size();
            (p.x..p.x + size.width as i32).contains(&x.saturating_add(w / 2))
                && (p.y..p.y + size.height as i32).contains(&y.saturating_add(h / 2))
        })
    });
    if previous.is_none() {
        saved = None;
    }
    let Some(m) = previous.or_else(|| event_loop.primary_monitor()) else {
        return attrs;
    };
    let mut info = MonitorInfo {
        size: std::mem::size_of::<MonitorInfo>() as u32,
        ..Default::default()
    };
    // SAFETY: winit provides the monitor handle and info matches the Win32 MONITORINFO layout.
    if unsafe { GetMonitorInfoW(m.hmonitor() as isize, &mut info) } == 0 {
        return attrs;
    }
    let [l, t, r, b] = info.work;
    let scale = m.scale_factor() as f32;
    let (x, w, mw) = axis(
        l,
        r,
        scale,
        MIN_WIDTH,
        WINDOW_WIDTH,
        saved.map(|a| (a[0], a[2])),
    );
    let (y, h, mh) = axis(
        t,
        b,
        scale,
        MIN_HEIGHT,
        WINDOW_HEIGHT,
        saved.map(|a| (a[1], a[3])),
    );
    attrs
        .with_min_inner_size(PhysicalSize::new(mw as u32, mh as u32))
        .with_inner_size(PhysicalSize::new(w as u32, h as u32))
        .with_position(PhysicalPosition::new(x, y))
}

#[test]
fn centers_and_fits_work_area() {
    assert_eq!(axis(-1920, 0, 1., 640., 1240., None), (-1580, 1240, 640));
    assert_eq!(axis(40, 740, 1.5, 540., 800., None), (40, 700, 700));
    assert_eq!(
        axis(0, 1200, 1., 640., 1240., Some((500, 900))),
        (300, 900, 640)
    );
}
