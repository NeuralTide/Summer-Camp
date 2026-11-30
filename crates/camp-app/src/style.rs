//! Bridge from `camp_theme` tokens to GPUI values.
//!
//! Every length goes through [`len`], which applies the web app's zoom, so a
//! value copied out of `app.css` lands on screen at the same size.

use camp_theme::{Len, Rgba, Shadow};
use gpui::{BoxShadow, Hsla, Pixels, point, px};

pub fn len(l: Len) -> Pixels {
    px(l.px())
}

/// A raw stylesheet length, for values `app.css` writes inline rather than as a token.
pub fn css(v: f32) -> Pixels {
    len(Len(v))
}

pub fn color(c: Rgba) -> Hsla {
    gpui::rgba(c.0).into()
}

/// GPUI's shadow shader integrates a Gaussian over ±3·blur, so a blur of
/// exactly 0 has zero width and paints nothing. CSS treats 0 as a hard edge.
/// A sub-pixel blur gives the same crisp edge GPUI can draw.
const HARD_EDGE_BLUR: f32 = 0.05;

pub fn shadow(s: Shadow) -> BoxShadow {
    BoxShadow {
        color: color(s.color),
        offset: point(len(s.x), len(s.y)),
        blur_radius: if s.blur.0 == 0.0 { px(HARD_EDGE_BLUR) } else { len(s.blur) },
        spread_radius: px(0.0),
    }
}

pub fn shadows(layers: &[Shadow]) -> Vec<BoxShadow> {
    layers.iter().copied().map(shadow).collect()
}
