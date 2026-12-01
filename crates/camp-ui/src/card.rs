//! Planks: `.card` and every board cut from the same stock.
//!
//! A plank is a cream face with a transparent 2px border (kept so padding
//! never shifts), a hard corner, and `--plank-shadow`: a solid ledge directly
//! under it and a soft cast below that. Cards with something to say override
//! the ledge colour with one cut from their own fill.

use camp_theme::{Len, Rgba, color, radius, shadow};
use gpui::{Div, div, prelude::*};

use crate::style::{self, css, ledge_of, len};

/// `--plank-shadow` (`Md`), `--plank-shadow-lg` and `--plank-shadow-sm`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Depth {
    Sm,
    #[default]
    Md,
    Lg,
}

impl Depth {
    pub fn shadow(self, ledge: Rgba) -> [camp_theme::Shadow; 2] {
        let mut s = match self {
            Depth::Sm => shadow::PLANK_SM,
            Depth::Md => shadow::PLANK,
            Depth::Lg => shadow::PLANK_LG,
        };
        s[0].color = ledge;
        s
    }
}

/// A plank with every knob exposed. [`card`] and friends are presets.
#[derive(Debug, Clone, Copy)]
pub struct Plank {
    pub fill: Rgba,
    pub ledge: Rgba,
    pub depth: Depth,
    pub radius: Len,
}

impl Default for Plank {
    fn default() -> Self {
        Self {
            fill: color::PAPER_RAISED,
            ledge: color::LEDGE,
            depth: Depth::Md,
            radius: radius::LG,
        }
    }
}

impl Plank {
    pub fn fill(mut self, c: Rgba) -> Self {
        self.fill = c;
        self
    }
    /// Override `--ledge`.
    pub fn ledge(mut self, c: Rgba) -> Self {
        self.ledge = c;
        self
    }
    /// `--ledge: color-mix(in srgb, c p%, black)`, the usual accent ledge.
    pub fn ledge_from(self, c: Rgba, p: f32) -> Self {
        self.ledge(ledge_of(c, p))
    }
    pub fn depth(mut self, d: Depth) -> Self {
        self.depth = d;
        self
    }
    pub fn radius(mut self, r: Len) -> Self {
        self.radius = r;
        self
    }

    /// The board, with no padding.
    pub fn el(self) -> Div {
        div()
            .bg(style::color(self.fill))
            .border(crate::style::bw(camp_theme::PLANK_BORDER.0))
            .border_color(gpui::transparent_black())
            .rounded(len(self.radius))
            .shadow(style::shadows(&self.depth.shadow(self.ledge)))
    }
}

/// `.card`: the board every panel in the app is cut from. Padding 22px.
pub fn card() -> Div {
    Plank::default().el().p(css(22.0))
}

/// `.card.card--flush`: no padding, contents clipped to the corner.
pub fn card_flush() -> Div {
    Plank::default().el().overflow_hidden()
}

/// `.card.rail-card`: the course rail's cards, padding 18px.
pub fn rail_card() -> Div {
    Plank::default().el().p(css(18.0))
}

/// `.setup-card`: accent ledge (55% toward black), padding 18 20 20.
pub fn setup_card(accent: Rgba) -> Div {
    Plank::default()
        .ledge_from(accent, 0.55)
        .el()
        .pt(css(18.0))
        .px(css(20.0))
        .pb(css(20.0))
}

/// `.unit-head`: the sticky signpost over a unit's trail. Radius 7, padding 12 24.
pub fn unit_head() -> Div {
    Plank::default()
        .radius(radius::MD)
        .el()
        .flex()
        .items_center()
        .py(css(12.0))
        .px(css(24.0))
}

/// `.empty`: a dashed outline for an empty list (60px 20px padding).
pub fn empty() -> Div {
    div()
        .border(crate::style::bw(2.0))
        .border_dashed()
        .border_color(style::color(color::BORDER_SOFT))
        .rounded(len(radius::LG))
        .py(css(60.0))
        .px(css(20.0))
        .flex()
        .flex_col()
        .items_center()
}

/// `.notice` (error) and `.notice--info`.
pub fn notice(info: bool) -> Div {
    let (bg, fg, border) = if info {
        (color::ACCENT_SOFT, color::ACCENT_TEXT, Rgba(0xff9d4d55))
    } else {
        (color::WRONG_SOFT, Rgba::rgb(0x8a2c23), Rgba(0xc33d2855))
    };
    div()
        .flex()
        .gap(css(11.0))
        .py(css(14.0))
        .px(css(16.0))
        .rounded(len(radius::MD))
        .text_size(css(13.5))
        .line_height(style::line(1.5))
        .bg(style::color(bg))
        .text_color(style::color(fg))
        .border(crate::style::bw(1.5))
        .border_color(style::color(border))
}

/// `.table-wrap`: a plank holding a `table.data`.
pub fn table_wrap() -> Div {
    Plank::default().el().overflow_hidden()
}
