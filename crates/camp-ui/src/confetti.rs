//! `Confetti` from Chrome.tsx: 40 ink-edged pieces fall from just above the
//! top edge to below the bottom over 1.6–2.7s each, fading as they go. The
//! caller supplies the elapsed time and redraws each frame. GPUI cannot rotate
//! a box, so the pieces fall without spinning.

use crate::style::{self, css};
use camp_theme::{Rgba, color};
use gpui::{Div, div, prelude::*, relative};

/// The longest a piece can take: 0.35s delay plus 2.7s fall.
pub const DURATION: f32 = 3.05;

/// A small deterministic stream, so a burst looks the same on every frame.
fn noise(i: usize, salt: u32) -> f32 {
    let mut x = (i as u32).wrapping_mul(0x9E37_79B9) ^ salt.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    (x as f32) / (u32::MAX as f32)
}

/// CSS `cubic-bezier(x1, y1, x2, y2)` at time fraction `x`.
fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let bez = |a: f32, b: f32, t: f32| 3.0 * a * t * (1.0 - t).powi(2) + 3.0 * b * t * t * (1.0 - t) + t.powi(3);
    // Bisect for the parameter whose x matches, then read its y.
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if bez(x1, x2, mid) < x { lo = mid } else { hi = mid }
    }
    bez(y1, y2, (lo + hi) / 2.0)
}

/// The confetti overlay at `elapsed` seconds, in `colors` (cycled).
pub fn burst(elapsed: f32, colors: &[Rgba]) -> Div {
    let mut overlay = div().absolute().top_0().left_0().size_full().overflow_hidden();
    if colors.is_empty() || !(0.0..DURATION).contains(&elapsed) {
        return overlay;
    }
    for i in 0..40 {
        let left = noise(i, 1);
        let delay = noise(i, 2) * 0.35;
        let duration = 1.6 + noise(i, 3) * 1.1;
        let size = 6.0 + noise(i, 4) * 7.0;
        let t = ((elapsed - delay) / duration).clamp(0.0, 1.0);
        if t >= 1.0 {
            continue;
        }
        let eased = cubic_bezier(0.3, 0.7, 0.6, 1.0, t);
        overlay = overlay.child(
            div()
                .absolute()
                .left(relative(left))
                // From top: -6% to -6% + 108vh.
                .top(relative(-0.06 + 1.08 * eased))
                .w(css(size))
                .h(css(size * 0.55))
                .bg(style::color(colors[i % colors.len()]))
                .border(crate::style::bw(1.0))
                .border_color(style::color(color::INK))
                .rounded(css(2.0))
                .opacity(1.0 - t),
        );
    }
    overlay
}

#[cfg(test)]
mod tests {
    #[test]
    fn easing_hits_its_endpoints() {
        assert!(super::cubic_bezier(0.3, 0.7, 0.6, 1.0, 0.0).abs() < 1e-3);
        assert!((super::cubic_bezier(0.3, 0.7, 0.6, 1.0, 1.0) - 1.0).abs() < 1e-3);
        // An ease-out: well past halfway at the halfway mark.
        assert!(super::cubic_bezier(0.3, 0.7, 0.6, 1.0, 0.5) > 0.6);
    }
}
