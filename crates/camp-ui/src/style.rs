//! Bridge from `camp_theme` tokens to GPUI values.
//!
//! Every length goes through [`len`], which applies the web app's zoom, so a
//! value copied out of `app.css` lands on screen at the same size.

use camp_theme::{Len, Rgba, Shadow, color as tok};
use gpui::{BoxShadow, DefiniteLength, FontWeight, Hsla, Pixels, point, px, relative};

pub fn len(l: Len) -> Pixels {
    px(l.px())
}

/// A raw stylesheet length, for values `app.css` writes inline rather than as a token.
pub fn css(v: f32) -> Pixels {
    len(Len(v))
}

/// A border width as Chromium draws it: after zoom, floored to whole pixels
/// and never thinner than one. A 1.5px border is 2 on screen, not 2.25, and
/// the difference adds up down a column of bordered boxes.
pub fn bw(v: f32) -> Pixels {
    let w = Len(v).px();
    px(if w <= 0.0 { 0.0 } else { w.floor().max(1.0) })
}

pub fn color(c: Rgba) -> Hsla {
    gpui::rgba(c.0).into()
}

/// CSS `black`, for `color-mix(in srgb, X p%, black)` ledges.
pub const BLACK: Rgba = Rgba::rgb(0x000000);
/// CSS `transparent`.
pub const TRANSPARENT: Rgba = Rgba(0);

/// `color-mix(in srgb, a p, b)`.
pub fn mix(a: Rgba, b: Rgba, p: f32) -> Rgba {
    a.mix(b, p)
}

/// `color-mix(in srgb, c p%, black)`: the ledge every coloured face carries.
pub fn ledge_of(c: Rgba, p: f32) -> Rgba {
    c.mix(BLACK, p)
}

/// `color-mix(in srgb, c p%, transparent)`. Mixing toward transparent black in
/// sRGB with premultiplied alpha keeps the hue and scales the alpha.
pub fn fade(c: Rgba, p: f32) -> Rgba {
    c.with_alpha(c.a() as f32 / 255.0 * p)
}

/// `rgba(39, 38, 34, a)`: every cast shadow and scrim in the stylesheet.
pub fn ink_alpha(a: f32) -> Rgba {
    tok::SHADOW_INK.with_alpha(a)
}

/// Unitless CSS line-height (`line-height: 1.6`).
pub fn line(h: f32) -> DefiniteLength {
    relative(h)
}

pub const W400: FontWeight = FontWeight(400.0);
pub const W500: FontWeight = FontWeight(500.0);
pub const W600: FontWeight = FontWeight(600.0);
pub const W700: FontWeight = FontWeight(700.0);

/// GPUI's shadow shader integrates a Gaussian over ±3·blur, so a blur of
/// exactly 0 has zero width and paints nothing. CSS treats 0 as a hard edge.
/// A sub-pixel blur gives the same crisp edge GPUI can draw.
const HARD_EDGE_BLUR: f32 = 0.05;

pub fn shadow(s: Shadow) -> BoxShadow {
    BoxShadow {
        color: color(s.color),
        offset: point(len(s.x), len(s.y)),
        // CSS defines a shadow's blur radius as twice the Gaussian's standard
        // deviation. GPUI's shader uses `blur_radius` as the deviation itself
        // (it integrates `gaussian(y, blur_radius)` over ±3·blur_radius), so
        // the CSS number is halved on the way through.
        blur_radius: if s.blur.0 == 0.0 {
            px(HARD_EDGE_BLUR)
        } else {
            len(s.blur) / 2.0
        },
        spread_radius: px(0.0),
    }
}

/// A CSS `box-shadow` list, written in stylesheet order (first layer on top).
/// GPUI paints shadows in list order, the first at the bottom, so this
/// reverses them: pass layers exactly as `app.css` lists them.
pub fn shadows(layers: &[Shadow]) -> Vec<BoxShadow> {
    layers.iter().rev().copied().map(shadow).collect()
}

/// One CSS shadow layer from raw stylesheet numbers.
pub const fn sh(x: f32, y: f32, blur: f32, c: Rgba) -> Shadow {
    Shadow {
        x: Len(x),
        y: Len(y),
        blur: Len(blur),
        color: c,
    }
}

/// `--plank-shadow` with a ledge cut from a given colour (cards that override `--ledge`).
pub fn plank_with_ledge(ledge: Rgba) -> [Shadow; 2] {
    let mut s = camp_theme::shadow::PLANK;
    s[0].color = ledge;
    s
}
