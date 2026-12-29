// the phone's TransitionPicture, two songs as rounded bars in a bow tie with the old one narrowing into the crossing while the next opens out of it

use crate::gfx::{Color, Fill, Rect};
use crate::ui::{paint, sub, Curve, El, Id, Painter, Ui};

// overlap is how much of the width the blend takes (0 for gapless), and active lets a soft light drift along the songs
pub(super) fn picture<'a>(ui: &mut Ui, me: Id, overlap: f32, active: bool) -> El<'a> {
    preview(ui, me, overlap, active, true, None)
}

pub(super) fn crossmix<'a>(ui: &mut Ui, me: Id, overlap: f32, active: bool, animate: bool, level: f32) -> El<'a> {
    preview(ui, me, overlap, active, animate, Some(if animate && active { level } else { 0.0 }))
}

fn preview<'a>(ui: &mut Ui, me: Id, overlap: f32, active: bool, animate: bool, knot: Option<f32>) -> El<'a> {
    let span = ui.anim(sub(me, 1), overlap.clamp(0.02, 0.9), 0.55, Curve::Ios);
    let on = ui.anim(sub(me, 2), if active { 1.0 } else { 0.0 }, 0.5, Curve::Ease);
    let time = if active && animate { ui.time() } else { 0.0 };
    // the drifting light needs frames only while it shows
    if animate && on > 0.01 {
        ui.keep_moving();
    }
    paint(move |p: &mut Painter<'_>, r: Rect| draw(p, r, span, on, time, knot))
}

fn draw(p: &mut Painter<'_>, r: Rect, span: f32, on: f32, time: f32, knot: Option<f32>) {
    if r.w <= 24.0 || r.h <= 0.0 {
        return;
    }
    let left = r.x + (r.w * 0.06).clamp(10.0, 22.0);
    let right = r.right() - (left - r.x);
    let wide = right - left;
    let cy = r.y + r.h * 0.5;
    let half = r.h * 0.3;
    let fade_start = left + wide * (1.0 - span) * 0.5;
    let fade = (wide * span).max(1.0);
    let mid = left + wide * 0.5;
    // 1 while only the old song plays, -1 once only the new one does, eased so the lines leave and land flat
    let opening = |x: f32| {
        let t = ((x - fade_start) / fade).clamp(0.0, 1.0);
        1.0 - 2.0 * (t * t * t * (t * (t * 6.0 - 15.0) + 10.0))
    };
    let sweep = left + (((time * 0.16) % 1.0) * 1.3 - 0.15) * wide;
    let sweep_w = wide * 0.08;

    if let Some(level) = knot {
        p.scene.fill(r, 14.0, Color::BLACK.with_alpha(0.34));
        let pulse = (0.5 + 0.5 * (time * 2.8).sin()).powi(2);
        p.scene.fill(r, 14.0, Fill::Radial {
            center: (mid, cy), radius: (fade * 0.5, r.h * 0.48),
            inner: Color::WHITE.with_alpha(0.07 + on * (0.06 + 0.09 * pulse + 0.10 * level)),
            outer: Color::WHITE.with_alpha(0.0), eased: true,
        });
    }
    let step = 4.5;
    let bar_w = 1.8;
    let count = ((wide - step) / step) as i32;
    let start = left + (wide - count as f32 * step) * 0.5;
    for i in 0..=count {
        let x = start + i as f32 * step;
        let u = (x - left) / wide;
        let open = opening(x).abs();
        let loud = bar_level(i, if x < mid { 0.0 } else { 2.9 });
        let near = if on > 0.01 { (-((x - sweep) / sweep_w).powi(2)).exp() * on } else { 0.0 };
        // the ends fade out instead of stopping on a hard bar
        let edge = smooth((u / 0.08).clamp(0.0, 1.0)) * smooth(((1.0 - u) / 0.08).clamp(0.0, 1.0));
        let reach = (half * open * loud * (1.0 + 0.14 * near)).max(0.8);
        let alpha = ((0.22 + 0.5 * open) * edge + 0.35 * near).min(1.0);
        p.scene.fill(Rect::new(x - bar_w * 0.5, cy - reach, bar_w, reach * 2.0), bar_w * 0.5, Color::WHITE.with_alpha(alpha));
    }

    if knot.is_some() {
        // Three phase-shifted strands weave where the two envelopes cross.
        let reach = (fade * 0.55 + 8.0).min(wide * 0.5);
        for strand in 0..3 {
            let phase = strand as f32 * std::f32::consts::TAU / 3.0 + time * 1.4;
            let mut offset = -reach;
            while offset <= reach {
                let d = offset / reach;
                let bell = (1.0 - d * d).powi(2);
                let y = cy + half * 0.5 * bell * (d * 7.5 + phase).sin();
                let x = mid + offset;
                p.scene.fill(Rect::new(x - 2.4, y - 2.4, 4.8, 4.8), 2.4, Color::WHITE.with_alpha((0.035 + 0.025 * on) * bell));
                p.scene.fill(Rect::new(x - 0.85, y - 0.85, 1.7, 1.7), 0.85, Color::WHITE.with_alpha((0.14 + 0.19 * on) * bell));
                offset += 1.2;
            }
        }
    }

    // the volume as two smooth lines crossing in the middle, drawn as a run of small dots
    let alpha = 0.5 + 0.3 * on;
    let mut x = left;
    while x <= right {
        let o = opening(x);
        for sign in [1.0f32, -1.0] {
            let y = cy - sign * half * o;
            p.scene.fill(Rect::new(x - 0.9, y - 0.9, 1.8, 1.8), 0.9, Color::WHITE.with_alpha(alpha));
        }
        x += 1.2;
    }
}

// a made-up but steady song shape, a slow swell, a gentler ripple and a little grain so no two bars match
fn bar_level(index: i32, seed: f32) -> f32 {
    let i = index as f32;
    let swell = 0.5 + 0.5 * (i * 0.31 + seed).sin();
    let ripple = 0.5 + 0.5 * (i * 0.83 + seed * 1.7).sin();
    0.38 + 0.36 * swell + 0.16 * ripple + 0.1 * grain(index + (seed * 100.0) as i32)
}

fn grain(index: i32) -> f32 {
    let mut h = index.wrapping_mul(374_761_393).wrapping_add(668_265_263) as u32;
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    ((h ^ (h >> 16)) & 0xFFFF) as f32 / 65535.0
}

fn smooth(x: f32) -> f32 {
    x * x * (3.0 - 2.0 * x)
}
