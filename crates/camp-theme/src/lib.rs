//! Design tokens, ported one-for-one from the `:root` block of
//! `packages/ui/src/styles/app.css`.
//!
//! This crate is plain data with no UI dependency, so the renderer, the
//! screenshot-diff harness and the widget validator all read the same values.
//! Lengths are CSS pixels as written in the stylesheet. The web app renders
//! the whole page at [`ZOOM`], so one CSS pixel there is `ZOOM` logical pixels
//! on screen; [`Len::px`] applies that, and the native renderer must always go
//! through it to stay pixel-identical with the web build.
//!
//! When the stylesheet changes, change this file in the same commit.

/// The web app sets `zoom: 1.5` on the body. Every length below is multiplied
/// by this before it reaches the screen.
pub const ZOOM: f32 = 1.5;

/// A length in stylesheet CSS pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Len(pub f32);

impl Len {
    /// Logical pixels on screen, after the app-wide zoom.
    pub const fn px(self) -> f32 {
        self.0 * ZOOM
    }
}

/// An sRGB colour with alpha, `0xRRGGBBAA`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgba(pub u32);

impl Rgba {
    pub const fn rgb(hex: u32) -> Self {
        Self((hex << 8) | 0xff)
    }

    pub const fn with_alpha(self, a: f32) -> Self {
        Self((self.0 & 0xffff_ff00) | ((a * 255.0 + 0.5) as u32 & 0xff))
    }

    pub const fn r(self) -> u8 {
        (self.0 >> 24) as u8
    }
    pub const fn g(self) -> u8 {
        (self.0 >> 16) as u8
    }
    pub const fn b(self) -> u8 {
        (self.0 >> 8) as u8
    }
    pub const fn a(self) -> u8 {
        self.0 as u8
    }

    /// CSS `color-mix(in srgb, self p, other)`: `p` of this colour, the rest `other`.
    pub const fn mix(self, other: Rgba, p: f32) -> Self {
        const fn ch(a: u8, b: u8, p: f32) -> u32 {
            ((a as f32) * p + (b as f32) * (1.0 - p) + 0.5) as u32 & 0xff
        }
        Self(
            (ch(self.r(), other.r(), p) << 24)
                | (ch(self.g(), other.g(), p) << 16)
                | (ch(self.b(), other.b(), p) << 8)
                | ch(self.a(), other.a(), p),
        )
    }

    /// Parse `#rrggbb`, the format course accent colours are stored in.
    pub fn from_hex(s: &str) -> Option<Self> {
        let hex = s.strip_prefix('#')?;
        if hex.len() != 6 {
            return None;
        }
        u32::from_str_radix(hex, 16).ok().map(Self::rgb)
    }
}

/// The palette, sampled off the mockup. Nothing else in the app invents a
/// hue: every colour is one of these, a lightness step along one of their
/// hues, or `WRONG`.
pub mod color {
    use super::Rgba;

    pub const CREAM: Rgba = Rgba::rgb(0xfff4dc);
    pub const OLIVE: Rgba = Rgba::rgb(0x769826);
    pub const LIME: Rgba = Rgba::rgb(0xa1cb35);
    pub const SUN: Rgba = Rgba::rgb(0xffde4e);
    pub const EMBER: Rgba = Rgba::rgb(0xff9d4d);
    /// One step off the cream, for things that must read against cream.
    pub const CREAM_DEEP: Rgba = Rgba::rgb(0xf1e6c5);
    pub const CREAM_DEEPER: Rgba = Rgba::rgb(0xe7d7b1);

    /// The canvas is white and the boards are cream.
    pub const PAPER: Rgba = Rgba::rgb(0xffffff);
    /// The stock for anything raised off the page.
    pub const PAPER_RAISED: Rgba = CREAM;

    pub const INK: Rgba = Rgba::rgb(0x272622);
    pub const INK_SOFT: Rgba = Rgba::rgb(0x5f5b4f);
    pub const INK_FAINT: Rgba = Rgba::rgb(0xa29b86);
    pub const BORDER: Rgba = INK;
    /// Every neutral ledge in the app.
    pub const BORDER_SOFT: Rgba = CREAM_DEEP;
    pub const LOCKED: Rgba = CREAM;

    /// Default interactive accent. Each course's own colour overrides it.
    pub const ACCENT: Rgba = EMBER;
    pub const ACCENT_TEXT: Rgba = INK;
    pub const ACCENT_SOFT: Rgba = Rgba::rgb(0xffe9d6);

    /// Lime means "right"; olive means the path. Kept apart on purpose.
    pub const CORRECT: Rgba = LIME;
    pub const CORRECT_SOFT: Rgba = Rgba::rgb(0xecf4d7);
    /// The one colour from outside the palette: the only thing that means "wrong".
    pub const WRONG: Rgba = Rgba::rgb(0xc33d28);
    pub const WRONG_SOFT: Rgba = Rgba::rgb(0xfbe8e5);
    pub const GOLD: Rgba = SUN;
    pub const FLAME: Rgba = EMBER;

    /// The ledge under every plank.
    pub const LEDGE: Rgba = BORDER_SOFT;

    /// The ink used for every cast shadow, before its alpha.
    pub const SHADOW_INK: Rgba = INK;
}

/// The plank scale: routed boards with a hard corner.
pub mod radius {
    use super::Len;

    pub const LG: Len = Len(9.0);
    pub const MD: Len = Len(7.0);
    pub const SM: Len = Len(5.0);
    pub const PILL: Len = Len(999.0);
}

/// One layer of a CSS `box-shadow`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    pub x: Len,
    pub y: Len,
    pub blur: Len,
    pub color: Rgba,
}

const fn ledge(y: f32) -> Shadow {
    Shadow { x: Len(0.0), y: Len(y), blur: Len(0.0), color: color::LEDGE }
}
const fn cast(x: f32, y: f32, blur: f32, alpha: f32) -> Shadow {
    Shadow { x: Len(x), y: Len(y), blur: Len(blur), color: color::SHADOW_INK.with_alpha(alpha) }
}

/// Box shadows, outermost layer last (CSS order is first-on-top).
pub mod shadow {
    use super::{Shadow, cast, ledge};

    /// A solid ledge under the board plus a soft cast shadow beneath that.
    pub const PLANK: [Shadow; 2] = [ledge(4.0), cast(0.0, 7.0, 14.0, 0.13)];
    pub const PLANK_LG: [Shadow; 2] = [ledge(5.0), cast(0.0, 8.0, 16.0, 0.14)];
    pub const PLANK_SM: [Shadow; 2] = [ledge(2.0), cast(0.0, 4.0, 9.0, 0.12)];

    /// The flat sticker shadows buttons keep.
    pub const STICKER_SM: [Shadow; 1] = [cast(2.0, 3.0, 0.0, 0.14)];
    pub const STICKER: [Shadow; 1] = [cast(3.0, 4.0, 0.0, 0.13)];
    pub const STICKER_LG: [Shadow; 1] = [cast(5.0, 6.0, 0.0, 0.12)];
}

/// Plank borders are 2px and transparent: the border stays in the box so
/// cards keep their size, and the ledge draws the shape.
pub const PLANK_BORDER: Len = Len(2.0);

pub mod font {
    /// Display face. Bundled, variable weight 400..700.
    pub const DISPLAY: &str = "Instrument Sans";
    pub const BODY: &str = "IBM Plex Sans";
    pub const MONO: &str = "IBM Plex Mono";

    /// Fallback stacks, in the stylesheet's order.
    pub const DISPLAY_STACK: &[&str] = &[DISPLAY, BODY, "system-ui", "sans-serif"];
    pub const BODY_STACK: &[&str] = &[BODY, "system-ui", "sans-serif"];
    pub const MONO_STACK: &[&str] = &[MONO, "SF Mono", "Menlo", "monospace"];
}

pub mod layout {
    use super::Len;

    /// Desktop sidebar column width.
    pub const SIDEBAR: Len = Len(232.0);
    /// The page gutter and the progress rail's right edge: one measurement.
    pub const GUTTER: Len = Len(22.0);
    /// The lesson trail column and the unit marker that heads it.
    pub const TRAIL_WIDTH: Len = Len(460.0);
}

pub mod motion {
    /// `cubic-bezier(0.22, 1, 0.36, 1)`, the app's single easing curve.
    pub const EASE: [f32; 4] = [0.22, 1.0, 0.36, 1.0];

    /// Evaluate the ease curve at `t` in 0..1.
    pub fn ease(t: f32) -> f32 {
        cubic_bezier(EASE, t.clamp(0.0, 1.0))
    }

    /// Solve a CSS cubic-bezier for y given x, by Newton's method then bisection.
    pub fn cubic_bezier([x1, y1, x2, y2]: [f32; 4], x: f32) -> f32 {
        let bez = |a: f32, b: f32, t: f32| {
            let u = 1.0 - t;
            3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
        };
        let d_bez = |a: f32, b: f32, t: f32| {
            let u = 1.0 - t;
            3.0 * u * u * a + 6.0 * u * t * (b - a) + 3.0 * t * t * (1.0 - b)
        };
        let mut t = x;
        for _ in 0..8 {
            let err = bez(x1, x2, t) - x;
            if err.abs() < 1e-6 {
                return bez(y1, y2, t);
            }
            let d = d_bez(x1, x2, t);
            if d.abs() < 1e-6 {
                break;
            }
            t -= err / d;
        }
        let (mut lo, mut hi) = (0.0f32, 1.0f32);
        t = x;
        for _ in 0..30 {
            let v = bez(x1, x2, t);
            if (v - x).abs() < 1e-6 {
                break;
            }
            if v < x { lo = t } else { hi = t }
            t = (lo + hi) / 2.0;
        }
        bez(y1, y2, t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors() {
        assert_eq!(color::INK.0, 0x272622ff);
        assert_eq!(color::INK.with_alpha(0.13).a(), 33);
        assert_eq!(Rgba::from_hex("#769826"), Some(color::OLIVE));
        assert_eq!(Rgba::from_hex("769826"), None);
    }

    #[test]
    fn zoom() {
        assert_eq!(layout::SIDEBAR.px(), 348.0);
    }

    #[test]
    fn ease_endpoints() {
        assert!(motion::ease(0.0).abs() < 1e-4);
        assert!((motion::ease(1.0) - 1.0).abs() < 1e-4);
        assert!(motion::ease(0.5) > 0.8, "ease-out curve should be well past halfway");
    }
}
