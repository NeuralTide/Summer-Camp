//! The button family (`.btn`, `.nav-item`, `.tab-btn` in app.css).
//!
//! No drawn edge: a 1.5px transparent border keeps the box size, and the shape
//! reads from its ledge. Hover lifts the face 2px into its ledge; press sinks
//! it all the way so it bottoms out flush. Members set only the face fill and
//! the ledge colour; typography, padding and radius belong to each member.

use camp_theme::{Len, Rgba, color};
use gpui::{Div, ElementId, Stateful, Styled, div, prelude::*};

use crate::style::{css, len};

#[derive(Clone, Copy)]
pub struct Physics {
    pub fill: Rgba,
    pub hover_fill: Rgba,
    pub ledge: Rgba,
    pub ledge_h: f32,
}

impl Default for Physics {
    fn default() -> Self {
        Self { fill: color::PAPER, hover_fill: color::PAPER, ledge: color::BORDER_SOFT, ledge_h: 4.0 }
    }
}

/// `--btn-shadow` at a given lift.
fn btn_shadow(p: Physics, lift: f32) -> Vec<gpui::BoxShadow> {
    vec![
        camp_theme::Shadow { x: Len(0.0), y: Len(p.ledge_h - lift), blur: Len(0.0), color: p.ledge },
        camp_theme::Shadow {
            x: Len(0.0),
            y: Len(7.0 - lift),
            blur: Len(14.0 - 2.0 * lift),
            color: color::SHADOW_INK.with_alpha(0.16),
        },
    ]
    .into_iter()
    // The ledge is drawn first in CSS (on top); GPUI paints in order, so reverse.
    .rev()
    .map(crate::style::shadow)
    .collect()
}

pub fn pressable(id: impl Into<ElementId>, p: Physics) -> Stateful<Div> {
    let hover_lift = 2.0;
    let press_lift = p.ledge_h;
    div()
        .id(id)
        .relative()
        .border(camp_ui::style::bw(1.5))
        .border_color(gpui::transparent_black())
        .bg(crate::style::color(p.fill))
        .top(len(Len(0.0)))
        .shadow(btn_shadow(p, 0.0))
        .cursor_pointer()
        .hover(move |s| s.bg(crate::style::color(p.hover_fill)).top(css(hover_lift)).shadow(btn_shadow(p, hover_lift)))
        .active(move |s| s.top(css(press_lift)).shadow(btn_shadow(p, press_lift)))
}
