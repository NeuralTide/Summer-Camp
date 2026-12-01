//! CSS transitions for GPUI.
//!
//! GPUI's `hover`/`active` styles switch instantly, while app.css eases almost
//! every state change (`top 0.1s var(--ease)`, `background 0.12s ease`). A
//! [`Tween`] is one transitioned property: set a new target and it eases there
//! from wherever it currently is, exactly as a CSS transition retargets
//! mid-flight. Components keep their tweens in element state
//! (`window.use_keyed_state`) and call `window.request_animation_frame()`
//! while any of them is moving.

use std::time::{Duration, Instant};

use camp_theme::motion::{EASE, cubic_bezier};

/// A CSS timing function.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Curve {
    /// `var(--ease)`, `cubic-bezier(0.22, 1, 0.36, 1)`.
    App,
    /// The CSS keyword `ease`, `cubic-bezier(0.25, 0.1, 0.25, 1)`.
    Ease,
    /// `ease-in-out`.
    EaseInOut,
    Linear,
    Bezier([f32; 4]),
}

impl Curve {
    pub fn at(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Curve::App => cubic_bezier(EASE, t),
            Curve::Ease => cubic_bezier([0.25, 0.1, 0.25, 1.0], t),
            Curve::EaseInOut => cubic_bezier([0.42, 0.0, 0.58, 1.0], t),
            Curve::Linear => t,
            Curve::Bezier(b) => cubic_bezier(b, t),
        }
    }
}

/// `transition: <property> <dur> <curve>` for one numeric property.
#[derive(Debug, Clone, Copy)]
pub struct Tween {
    from: f32,
    to: f32,
    start: Instant,
    pub dur: Duration,
    pub curve: Curve,
}

impl Tween {
    pub fn new(value: f32, dur_ms: u64, curve: Curve) -> Self {
        Self {
            from: value,
            to: value,
            start: Instant::now(),
            dur: Duration::from_millis(dur_ms),
            curve,
        }
    }

    pub fn value(&self) -> f32 {
        self.value_at(Instant::now())
    }

    pub fn value_at(&self, now: Instant) -> f32 {
        if self.dur.is_zero() {
            return self.to;
        }
        let t = now.saturating_duration_since(self.start).as_secs_f32() / self.dur.as_secs_f32();
        if t >= 1.0 {
            self.to
        } else {
            self.from + (self.to - self.from) * self.curve.at(t)
        }
    }

    pub fn target(&self) -> f32 {
        self.to
    }

    /// Retarget. A no-op when already heading there, so it is safe to call
    /// every frame with the current state.
    pub fn set(&mut self, to: f32) {
        if (to - self.to).abs() < f32::EPSILON {
            return;
        }
        let now = Instant::now();
        self.from = self.value_at(now);
        self.to = to;
        self.start = now;
    }

    /// Jump without animating.
    pub fn snap(&mut self, to: f32) {
        self.from = to;
        self.to = to;
    }

    pub fn is_animating(&self) -> bool {
        Instant::now().saturating_duration_since(self.start) < self.dur
            && (self.from - self.to).abs() > f32::EPSILON
    }
}

/// Linear interpolation, for blending colours by a tween's progress.
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tween_settles_on_target() {
        let mut t = Tween::new(0.0, 0, Curve::App);
        t.set(2.0);
        assert_eq!(t.value(), 2.0);
        let mut t = Tween::new(0.0, 100, Curve::App);
        t.set(4.0);
        assert!(t.value() < 4.0);
        assert!(t.is_animating());
    }
}
