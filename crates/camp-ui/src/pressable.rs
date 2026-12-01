//! The gumdrop physics shared by `.btn`, `.nav-item` and `.tab-btn`.
//!
//! No drawn edge: a 1.5px transparent border keeps the box size, and the shape
//! reads from its ledge. Hover lifts the face 2px into its ledge; press sinks
//! it all the way so it bottoms out flush. Members set the face fill, the
//! ledge colour and depth; typography, padding and radius belong to each
//! member.
//!
//! Transitions follow app.css: `top` and `box-shadow` over 0.1s on the app
//! curve, `background` and `color` over 0.12s `ease`. State lives in element
//! state keyed by the element id, so a pressable must have a stable id.

use camp_theme::{Rgba, color};
use gpui::{App, BoxShadow, Div, ElementId, MouseButton, Stateful, Window, div, prelude::*};

use crate::motion::{Curve, Tween};
use crate::style::{self, css, ink_alpha, sh};

/// What a member of the family sets. Everything else is shared.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Physics {
    /// `--btn-fill` at rest.
    pub fill: Rgba,
    /// The face on `:hover`.
    pub hover_fill: Rgba,
    /// `--btn-ledge`.
    pub ledge: Rgba,
    /// `--btn-ledge-h` in CSS px.
    pub ledge_h: f32,
    pub text: Rgba,
    pub hover_text: Rgba,
    /// `--btn-lift` on hover. 0 for ghost buttons.
    pub hover_lift: f32,
    /// Whether the face sinks into its ledge on press. Ghost does not.
    pub sinks: bool,
    /// Whether the ledge and cast shadow are drawn at all (`.btn--ghost`: no).
    pub shadow: bool,
    /// Opacity when disabled (`.btn` 0.45, `.tab-btn` 0.4).
    pub disabled_opacity: f32,
    /// `.btn:disabled` keeps the ledge and drops the cast; `.tab-btn` keeps both.
    pub disabled_drops_cast: bool,
    /// What the button sits on. CSS fades a disabled button as one group;
    /// GPUI fades each layer and paints the ledge under the whole face, so a
    /// translucent face would show the ledge through it. Disabled colours
    /// are mixed against this instead.
    pub surface: Rgba,
}

impl Default for Physics {
    /// `.btn` at rest: a white face on the cream ledge.
    fn default() -> Self {
        Self {
            fill: color::PAPER,
            hover_fill: color::PAPER,
            ledge: color::BORDER_SOFT,
            ledge_h: 4.0,
            text: color::INK,
            hover_text: color::INK,
            hover_lift: 2.0,
            sinks: true,
            shadow: true,
            disabled_opacity: 0.45,
            disabled_drops_cast: true,
            // Most buttons that can be disabled sit on a card.
            surface: color::PAPER_RAISED,
        }
    }
}

/// `--btn-shadow` at a given lift: the ledge, then a soft cast under it.
pub fn btn_shadow(p: &Physics, lift: f32) -> Vec<BoxShadow> {
    style::shadows(&[
        sh(0.0, p.ledge_h - lift, 0.0, p.ledge),
        sh(0.0, 7.0 - lift, 14.0 - 2.0 * lift, ink_alpha(0.16)),
    ])
}

/// Hover and press, as transitioned values.
pub struct PressState {
    hovered: bool,
    pressed: bool,
    lift: Tween,
    hover: Tween,
}

impl PressState {
    fn new() -> Self {
        Self {
            hovered: false,
            pressed: false,
            lift: Tween::new(0.0, 100, Curve::App),
            hover: Tween::new(0.0, 120, Curve::Ease),
        }
    }

    fn retarget(&mut self, p: &Physics) {
        let lift = if self.pressed && p.sinks {
            p.ledge_h
        } else if self.hovered {
            p.hover_lift
        } else {
            0.0
        };
        self.lift.set(lift);
        self.hover.set(if self.hovered { 1.0 } else { 0.0 });
    }

    pub fn is_hovered(&self) -> bool {
        self.hovered
    }
}

/// Force a pressable into a state, for the gallery and parity captures
/// (the web's equivalent is a `:hover` forced in devtools).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Forced {
    #[default]
    None,
    Hover,
    Active,
}

/// A pressable face with its handlers attached. Add layout, children and
/// `on_click` to the result. `disabled` drops hover and press and applies the
/// family's disabled look.
pub fn pressable(
    id: impl Into<ElementId>,
    p: Physics,
    disabled: bool,
    forced: Forced,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let id: ElementId = id.into();
    let state = window.use_keyed_state(id.clone(), cx, |_, _| PressState::new());

    let (lift, hover) = match forced {
        Forced::Hover if !disabled => (p.hover_lift, 1.0),
        Forced::Active if !disabled => (if p.sinks { p.ledge_h } else { p.hover_lift }, 1.0),
        _ => {
            let s = state.read(cx);
            if s.lift.is_animating() || s.hover.is_animating() {
                window.request_animation_frame();
            }
            if disabled {
                (0.0, 0.0)
            } else {
                (s.lift.value(), s.hover.value())
            }
        }
    };

    let mut fill = p.hover_fill.mix(p.fill, hover);
    let mut text = p.hover_text.mix(p.text, hover);
    // An opaque face over a ledge fades as a group by mixing each colour
    // against the surface; anything else keeps plain opacity.
    let premix = disabled && p.shadow && fill.a() == 0xff;
    let mut ledge = p.ledge;
    if premix {
        let o = p.disabled_opacity;
        fill = fill.mix(p.surface, o);
        text = text.mix(p.surface, o);
        ledge = ledge.mix(p.surface, o);
    }
    let shadows = if !p.shadow {
        Vec::new()
    } else if disabled && p.disabled_drops_cast {
        style::shadows(&[sh(0.0, p.ledge_h, 0.0, ledge)])
    } else if premix {
        // Only `.tab-btn` keeps its cast when disabled; fade it with the rest.
        style::shadows(&[
            sh(0.0, p.ledge_h, 0.0, ledge),
            sh(0.0, 7.0, 14.0, ink_alpha(0.16 * p.disabled_opacity)),
        ])
    } else {
        btn_shadow(&p, lift)
    };

    let el = div()
        .id(id)
        .relative()
        .border(crate::style::bw(1.5))
        .border_color(gpui::transparent_black())
        .bg(style::color(fill))
        .text_color(style::color(text))
        .top(css(lift))
        .shadow(shadows);

    if premix {
        return el.cursor_not_allowed();
    }
    if disabled {
        return el.opacity(p.disabled_opacity).cursor_not_allowed();
    }

    let (s1, s2, s3) = (state.clone(), state.clone(), state);
    el.cursor_pointer()
        .on_hover(move |hovered, _, cx| {
            s1.update(cx, |s, cx| {
                s.hovered = *hovered;
                s.retarget(&p);
                cx.notify();
            })
        })
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            s2.update(cx, |s, cx| {
                s.pressed = true;
                s.retarget(&p);
                cx.notify();
            })
        })
        .on_mouse_up(MouseButton::Left, {
            let s3 = s3.clone();
            move |_, _, cx| {
                s3.update(cx, |s, cx| {
                    s.pressed = false;
                    s.retarget(&p);
                    cx.notify();
                })
            }
        })
        .on_mouse_up_out(MouseButton::Left, move |_, _, cx| {
            s3.update(cx, |s, cx| {
                s.pressed = false;
                s.retarget(&p);
                cx.notify();
            })
        })
}
