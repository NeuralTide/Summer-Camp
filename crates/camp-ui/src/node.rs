//! The course map, ported from `packages/ui/src/components/FieldPath.tsx`:
//! a zigzagging column of lesson nodes per unit, a dotted trail through them,
//! scenery tucked into the wave's peaks, and a panel under a tapped node.
//!
//! GPUI cannot rotate a box, so the checkpoint diamond, its ring and the
//! callout's pointer are painted as paths. Unit signs stick and fade through
//! [`crate::scroll`], given the page's scroll.

use crate::{
    button::{Button, Size},
    card::{Plank, unit_head},
    icon::{Icon, icon},
    style::{self, W600, css, len},
    text::{Tracked, eyebrow},
};
use camp_theme::{Len, Rgba, Shadow, color, font, layout, radius};
use gpui::{
    App, Bounds, ElementId, Pixels, SharedString, Window, canvas, deferred, div, img, point,
    prelude::*, px,
};
use std::rc::Rc;

/// Seven, not six: a period of six repeats offsets in pairs and flattens the
/// wave's shoulders.
const WAVE_PERIOD: f32 = 7.0;
/// The trail paints camp green whatever the course's own colour is.
pub const PATH_ACCENT: Rgba = color::OLIVE;
/// Luminance where ink and paper read equally well on a fill.
const GLYPH_CROSSOVER: f32 = 0.1854;
/// `.node-row`: 22px padding round a 92px rail.
const ROW_PAD: f32 = 22.0;
const RAIL_H: f32 = 92.0;
/// `.path` top padding.
const PATH_TOP: f32 = 28.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    Concept,
    Practice,
    Checkpoint,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeState {
    Locked,
    Available,
    /// Unstyled in app.css, so it keeps the plain `.node` look.
    InProgress,
    Complete,
    Mastered,
}

#[derive(Debug, Clone)]
pub struct PathNode {
    pub lesson_id: String,
    pub title: String,
    pub kind: NodeKind,
    pub state: NodeState,
    pub authored: bool,
    pub crowns: u32,
    pub exercise_count: usize,
}

#[derive(Debug, Clone)]
pub struct UnitPath {
    pub title: String,
    pub lesson_count: usize,
    pub nodes: Vec<PathNode>,
}

/// Where a node sits on the wave, as a fraction (-1…1) of the wobble.
pub fn wave_offset(index: usize) -> f32 {
    let v = (index as f32 / WAVE_PERIOD * std::f32::consts::TAU).sin();
    (v * 10_000.0).round() / 10_000.0
}

/// Ink or paper, whichever reads on `fill` (WCAG relative luminance).
pub fn glyph_on(fill: Rgba) -> Rgba {
    let channel = |c: u8| {
        let v = c as f32 / 255.0;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let l = 0.2126 * channel(fill.r()) + 0.7152 * channel(fill.g()) + 0.0722 * channel(fill.b());
    if l > GLYPH_CROSSOVER { color::INK } else { color::PAPER }
}

/// Scenery cycles through the set, one piece per wave crest, keyed on the
/// unit so each unit continues the cycle instead of restarting it.
const SCENERY: [(&str, f32, f32); 5] = [
    // (asset, height, width / height from the SVG viewBox)
    ("scenery/pine.svg", 140.0, 1807.5 / 1668.4),
    ("scenery/campfire.svg", 108.0, 1010.5 / 1202.2),
    ("scenery/boulder.svg", 92.0, 1502.7 / 1099.6),
    ("scenery/tent.svg", 88.0, 1732.4 / 890.4),
    ("scenery/canoe.svg", 92.0, 2078.0 / 1257.5),
];
const PEAK_PHASES: [usize; 2] = [2, 5];

fn scenery_for(index: usize, unit_index: usize) -> Option<(&'static str, f32, f32)> {
    let phase = PEAK_PHASES.iter().position(|p| *p == index % 7)?;
    Some(SCENERY[(unit_index * PEAK_PHASES.len() + phase) % SCENERY.len()])
}

type LessonHandler = Rc<dyn Fn(&str, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct FieldPath {
    units: Vec<UnitPath>,
    current: Option<String>,
    open: Option<String>,
    narrow: bool,
    on_toggle: Option<LessonHandler>,
    on_start: Option<LessonHandler>,
    scroll: Option<crate::scroll::Scroll>,
}

/// Where a unit's section and its sign's wrapper sit, measured each frame.
#[derive(Default)]
struct UnitGeom {
    section: crate::scroll::SpanCell,
    sign: crate::scroll::SpanCell,
}

impl FieldPath {
    pub fn new(units: Vec<UnitPath>) -> Self {
        Self {
            units,
            current: None,
            open: None,
            narrow: false,
            on_toggle: None,
            on_start: None,
            scroll: None,
        }
    }
    /// The page's scroll: unit signs stick 12px under the top and fade as
    /// their unit runs out, as `.unit-head` does.
    pub fn scroll(mut self, s: crate::scroll::Scroll) -> Self {
        self.scroll = Some(s);
        self
    }
    /// The lesson "Continue" would open; it gets the ring and callout.
    pub fn current(mut self, id: Option<String>) -> Self {
        self.current = id;
        self
    }
    /// The lesson whose panel is open.
    pub fn open(mut self, id: Option<String>) -> Self {
        self.open = id;
        self
    }
    /// The narrow layout's smaller wobble (48px instead of 90px).
    pub fn narrow(mut self, n: bool) -> Self {
        self.narrow = n;
        self
    }
    pub fn on_toggle(mut self, f: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(f));
        self
    }
    pub fn on_start(mut self, f: impl Fn(&str, &mut Window, &mut App) + 'static) -> Self {
        self.on_start = Some(Rc::new(f));
        self
    }
}

fn node_shadow(ledge: Rgba, ledge_h: f32, cast: Option<(f32, f32)>) -> Vec<gpui::BoxShadow> {
    let mut layers = vec![Shadow {
        x: Len(0.0),
        y: Len(ledge_h),
        blur: Len(0.0),
        color: ledge,
    }];
    if let Some((y, alpha)) = cast {
        layers.push(Shadow {
            x: Len(0.0),
            y: Len(y),
            blur: Len(14.0),
            color: color::SHADOW_INK.with_alpha(alpha),
        });
    }
    style::shadows(&layers)
}

/// Sample the Catmull-Rom spline through `points` (as cubic beziers with the
/// standard /6 control points) and return dot centres every `step` px.
fn trail_dots(points: &[(f32, f32)], step: f32) -> Vec<(f32, f32)> {
    let mut dots = Vec::new();
    if points.len() < 2 {
        return dots;
    }
    let mut carried = 0.0;
    let mut prev = points[0];
    dots.push(prev);
    for i in 0..points.len() - 1 {
        let p1 = points[i];
        let p2 = points[i + 1];
        let p0 = if i == 0 { p1 } else { points[i - 1] };
        let p3 = points.get(i + 2).copied().unwrap_or(p2);
        let c1 = (p1.0 + (p2.0 - p0.0) / 6.0, p1.1 + (p2.1 - p0.1) / 6.0);
        let c2 = (p2.0 - (p3.0 - p1.0) / 6.0, p2.1 - (p3.1 - p1.1) / 6.0);
        for s in 1..=64 {
            let t = s as f32 / 64.0;
            let u = 1.0 - t;
            let x = u * u * u * p1.0 + 3.0 * u * u * t * c1.0 + 3.0 * u * t * t * c2.0 + t * t * t * p2.0;
            let y = u * u * u * p1.1 + 3.0 * u * u * t * c1.1 + 3.0 * u * t * t * c2.1 + t * t * t * p2.1;
            carried += ((x - prev.0).powi(2) + (y - prev.1).powi(2)).sqrt();
            prev = (x, y);
            if carried >= step {
                carried -= step;
                dots.push((x, y));
            }
        }
    }
    dots
}


/// A square of `side` with corner `radius`, turned 45° about `center`, as a
/// fillable path: how `.node[data-kind="checkpoint"]` and its ring look.
fn diamond_path(center: gpui::Point<Pixels>, side: f32, radius: f32) -> Option<gpui::Path<Pixels>> {
    let half_diag = side * std::f32::consts::SQRT_2 / 2.0;
    // Unit vectors to the four tips: up, right, down, left.
    let tips = [(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0)];
    let at = |(dx, dy): (f32, f32), r: f32| point(center.x + px(dx * r), center.y + px(dy * r));
    let tip = |i: usize| tips[i % 4];
    // A point `d` along the edge from tip i toward tip j.
    let along = |i: usize, j: usize, d: f32| {
        let (a, b) = (tip(i), tip(j));
        let len = side;
        let t = d / len;
        let ax = a.0 * half_diag;
        let ay = a.1 * half_diag;
        let bx = b.0 * half_diag;
        let by = b.1 * half_diag;
        point(center.x + px(ax + (bx - ax) * t), center.y + px(ay + (by - ay) * t))
    };
    let mut b = gpui::PathBuilder::fill();
    b.move_to(along(0, 1, radius));
    for i in 0..4 {
        let next = (i + 1) % 4;
        b.line_to(along(next, i, radius));
        b.curve_to(along(next, (next + 1) % 4, radius), at(tip(next), half_diag));
    }
    b.close();
    b.build().ok()
}

/// Paint a diamond face with its ledge `ledge_h` below it.
fn diamond(side: f32, radius: f32, fill: Rgba, ledge: Option<(Rgba, f32)>) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds: Bounds<Pixels>, _, window, _| {
            let unit = len(Len(1.0)).to_f64() as f32;
            let c = bounds.center();
            if let Some((color, h)) = ledge
                && let Some(p) = diamond_path(point(c.x, c.y + px(h * unit)), side * unit, radius * unit)
            {
                window.paint_path(p, style::color(color));
            }
            if let Some(p) = diamond_path(c, side * unit, radius * unit) {
                window.paint_path(p, style::color(fill));
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// `.node-row__callout::after`: a 10px square turned 45° under the callout,
/// its two lower edges bordered, so it reads as a pointer.
fn callout_tail() -> impl IntoElement {
    canvas(
        |_, _, _| {},
        |bounds: Bounds<Pixels>, _, window, _| {
            let unit = len(Len(1.0)).to_f64() as f32;
            let c = point(bounds.center().x, bounds.bottom() + px(0.0));
            let tri = |half: f32, drop: f32, color: Rgba, window: &mut Window| {
                let mut b = gpui::PathBuilder::fill();
                b.move_to(point(c.x - px(half * unit), c.y - px(2.0 * unit)));
                b.line_to(point(c.x + px(half * unit), c.y - px(2.0 * unit)));
                b.line_to(point(c.x, c.y + px(drop * unit)));
                b.close();
                if let Ok(p) = b.build() {
                    window.paint_path(p, style::color(color));
                }
            };
            // Border, then face, 2px inside it.
            tri(7.6, 5.6, color::BORDER, window);
            tri(4.8, 2.8, color::PAPER_RAISED, window);
        },
    )
    .absolute()
    .left_0()
    .bottom_0()
    .size_full()
}

impl FieldPath {
    fn trail(count: usize, wobble_max: f32) -> impl IntoElement {
        canvas(
            |_, _, _| {},
            move |bounds: Bounds<Pixels>, _, window, _| {
                let unit = len(Len(1.0)).to_f64() as f32;
                let cx = bounds.origin.x.to_f64() as f32 + bounds.size.width.to_f64() as f32 / 2.0;
                let top = bounds.origin.y.to_f64() as f32;
                let points: Vec<(f32, f32)> = (0..count)
                    .map(|i| {
                        let y = PATH_TOP + ROW_PAD + RAIL_H / 2.0 + i as f32 * (RAIL_H + 2.0 * ROW_PAD);
                        (cx + wave_offset(i) * wobble_max * unit, top + y * unit)
                    })
                    .collect();
                // `stroke-width: 6; stroke-dasharray: 1 20; linecap: round;
                // opacity: 0.55` paints a 6px dot every 21px.
                let dot = 6.0 * unit;
                let fill = style::color(color::INK_FAINT.with_alpha(0.55));
                for (x, y) in trail_dots(&points, 21.0 * unit) {
                    window.paint_quad(
                        gpui::fill(
                            Bounds::new(point(px(x - dot / 2.0), px(y - dot / 2.0)), gpui::size(px(dot), px(dot))),
                            fill,
                        )
                        .corner_radii(px(dot / 2.0)),
                    );
                }
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    #[allow(clippy::too_many_arguments)]
    fn node_row(
        node: &PathNode,
        index: usize,
        unit_index: usize,
        total: usize,
        current: bool,
        open: bool,
        wobble_max: f32,
        on_toggle: Option<LessonHandler>,
        on_start: Option<LessonHandler>,
    ) -> impl IntoElement {
        let locked = node.state == NodeState::Locked;
        let wobble = wave_offset(index);
        let shift = css(wobble * wobble_max);
        let accent = PATH_ACCENT;
        let glyph = glyph_on(accent);
        let checkpoint = node.kind == NodeKind::Checkpoint;

        let (fill, fg, shadows) = if current && !locked {
            (accent, glyph, node_shadow(style::ledge_of(accent, 0.7), 5.0, Some((8.0, 0.14))))
        } else {
            match node.state {
                NodeState::Locked | NodeState::InProgress => {
                    (color::LOCKED, color::INK_FAINT, node_shadow(color::BORDER_SOFT, 4.0, None))
                }
                NodeState::Available => (
                    color::PAPER_RAISED,
                    accent,
                    node_shadow(style::ledge_of(accent, 0.6), 4.0, Some((7.0, 0.16))),
                ),
                NodeState::Complete => (accent, glyph, node_shadow(style::ledge_of(accent, 0.7), 4.0, Some((7.0, 0.16)))),
                NodeState::Mastered => (
                    color::GOLD,
                    color::INK,
                    node_shadow(style::ledge_of(color::GOLD, 0.65), 4.0, Some((7.0, 0.16))),
                ),
            }
        };
        let glyph_icon = match (node.state, node.kind) {
            (NodeState::Locked, _) => (Icon::Lock, 20.0),
            (NodeState::Mastered, _) => (Icon::Star, 22.0),
            (NodeState::Complete, _) => (Icon::Check, 22.0),
            (_, NodeKind::Checkpoint) => (Icon::Star, 22.0),
            (_, NodeKind::Practice) => (Icon::Dumbbell, 19.0),
            _ => (Icon::Book, 20.0),
        };
        let id = node.lesson_id.clone();
        let ledge_color = |state: NodeState| match state {
            _ if current && !locked => (style::ledge_of(accent, 0.7), 5.0),
            NodeState::Locked | NodeState::InProgress => (color::BORDER_SOFT, 4.0),
            NodeState::Available => (style::ledge_of(accent, 0.6), 4.0),
            NodeState::Complete => (style::ledge_of(accent, 0.7), 4.0),
            NodeState::Mastered => (style::ledge_of(color::GOLD, 0.65), 4.0),
        };
        let mut button = div()
            .id(ElementId::Name(format!("node-{}", node.lesson_id).into()))
            .relative()
            .left(shift)
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .text_color(style::color(fg))
            .cursor_pointer();
        button = if checkpoint {
            // Turned 45°: the ledge falls straight down, as the web node's
            // diagonal shadow does once rotated.
            button
                .size(css(68.0))
                .child(diamond(68.0, 18.0, fill, Some(ledge_color(node.state))))
                .child(div().relative().child(icon(glyph_icon.0, glyph_icon.1)))
        } else {
            button
                .w(css(72.0))
                .h(css(62.0))
                .rounded_full()
                .bg(style::color(fill))
                .shadow(shadows)
                .child(icon(glyph_icon.0, glyph_icon.1))
        };
        if let Some(f) = on_toggle {
            button = button.on_click(move |_, w, cx| f(&id, w, cx));
        }

        let mut rail = div()
            .relative()
            .w_full()
            .min_h(css(RAIL_H))
            .flex()
            .items_center()
            .justify_center();

        if let Some((src, height, aspect)) = scenery_for(index, unit_index) {
            let piece = div()
                .absolute()
                .bottom(css(if src.ends_with("pine.svg") { 0.0 } else { 2.0 }))
                .opacity(0.9)
                .child(img(src).h(css(height)).w(css(height * aspect)));
            rail = rail.child(if wobble >= 0.0 {
                piece.left(css(4.0))
            } else {
                piece.right(css(4.0))
            });
        }
        if current && !locked {
            let ring = div()
                .absolute()
                .flex()
                .items_center()
                .justify_center()
                .left_0()
                .right_0()
                .top(css(2.5))
                .bottom(css(-2.5))
                .child(if checkpoint {
                    div()
                        .relative()
                        .left(shift)
                        .size(css(92.0))
                        .child(diamond(92.0, 30.0, color::BORDER_SOFT, None))
                        .child(diamond(78.0, 23.0, color::PAPER, None))
                } else {
                    div()
                        .relative()
                        .left(shift)
                        .border(crate::style::bw(7.0))
                        .border_color(style::color(color::BORDER_SOFT))
                        .bg(style::color(color::PAPER))
                        .w(css(96.0))
                        .h(css(91.0))
                        .rounded_full()
                });
            rail = rail.child(ring);
        }
        rail = rail.child(button);

        if current && !locked && !open {
            rail = rail.child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(css(RAIL_H / 2.0 + 38.0))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .relative()
                            .left(shift)
                            .bg(style::color(color::PAPER_RAISED))
                            .border(crate::style::bw(2.0))
                            .border_color(style::color(color::BORDER))
                            .rounded(len(radius::SM))
                            .py(css(7.0))
                            .px(css(18.0))
                            .font_family(font::MONO)
                            .text_size(css(12.5))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(style::color(accent.mix(color::INK, 0.4)))
                            .shadow(style::shadows(&camp_theme::shadow::STICKER_SM))
                            .whitespace_nowrap()
                            .child(Tracked::upper(if node.crowns > 0 { "Practice" } else { "Start" }, 0.06))
                            .child(callout_tail()),
                    ),
            );
        }

        if open {
            let exercises = format!(
                "{} exercise{}",
                node.exercise_count,
                if node.exercise_count == 1 { "" } else { "s" }
            );
            let meta = if locked {
                if node.authored {
                    "Complete the lessons above to unlock this".to_owned()
                } else {
                    "Still being written".to_owned()
                }
            } else if checkpoint {
                format!("Checkpoint · {exercises}")
            } else {
                format!("Lesson {} of {total} · {exercises}", index + 1)
            };
            let (panel_fill, panel_text, panel_ledge) = if locked {
                (color::LOCKED, color::INK, color::BORDER_SOFT)
            } else {
                (accent, glyph, style::ledge_of(accent, 0.6))
            };
            let id = node.lesson_id.clone();
            let mut action = Button::new(
                ElementId::Name(format!("start-{}", node.lesson_id).into()),
                if locked {
                    "Locked"
                } else if node.crowns > 0 {
                    "Practice again"
                } else {
                    "Start"
                },
            )
            .size(Size::Lg)
            .full_width(true)
            .disabled(locked)
            .text_color(if locked { color::INK } else { accent.mix(color::INK, 0.4) });
            if let Some(f) = on_start {
                action = action.on_click(move |_, w, cx| f(&id, w, cx));
            }
            let panel = Plank::default()
                .fill(panel_fill)
                .ledge(panel_ledge)
                .radius(radius::MD)
                .el()
                .id(ElementId::Name(format!("panel-{}", node.lesson_id).into()))
                .occlude()
                .absolute()
                .top(css(RAIL_H + 10.0))
                .left_0()
                .w_full()
                .pt(css(16.0))
                .px(css(18.0))
                .pb(css(18.0))
                .text_color(style::color(panel_text))
                .child(
                    div()
                        .font_family(font::DISPLAY)
                        .font_weight(W600)
                        .text_size(css(17.0))
                        .line_height(gpui::relative(1.18))
                        .child(node.title.clone()),
                )
                .child(
                    div()
                        .mt(css(2.0))
                        .mb(css(14.0))
                        .text_size(css(13.0))
                        .opacity(0.8)
                        .child(meta),
                )
                .child(action);
            rail = rail.child(deferred(panel).with_priority(10));
        }

        div()
            .flex()
            .flex_col()
            .items_center()
            .py(css(ROW_PAD))
            .relative()
            .child(rail)
    }
}

impl RenderOnce for FieldPath {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let wobble_max = if self.narrow { 48.0 } else { 90.0 };
        let mut root = div().flex().flex_col().w_full();
        for (u, unit) in self.units.iter().enumerate() {
            let written = unit.nodes.iter().filter(|n| n.authored).count();
            let mut label = format!(
                "Unit {:02} · {} lesson{}",
                u + 1,
                unit.lesson_count,
                if unit.lesson_count == 1 { "" } else { "s" }
            );
            if written < unit.nodes.len() {
                label.push_str(&format!(" · {written} written"));
            }
            let margin_top = f32::from(css(if u == 0 { 0.0 } else { 34.0 }));
            let margin_bottom = f32::from(css(12.0));
            let sign = unit_head()
                    .relative()
                    .mt(gpui::px(margin_top))
                    .mb(gpui::px(margin_bottom))
                    .max_w(len(layout::TRAIL_WIDTH))
                    .flex_col()
                    .items_center()
                    .child(eyebrow(label).text_color(style::color(color::ACCENT_TEXT)))
                    .child(
                        div()
                            .font_family(font::DISPLAY)
                            .font_weight(W600)
                            .text_size(css(16.0))
                            .line_height(gpui::relative(1.18))
                            .mt(css(2.0))
                            .child(SharedString::from(unit.title.clone())),
                    );
            // `position: sticky; top: 12px` inside the unit's section, fading
            // over the sign's own height before the section's end shoves it.
            let geom = window.use_keyed_state(("unit-geom", u), cx, |_, _| UnitGeom::default());
            let geom = geom.read(cx);
            let (section_cell, sign_cell) = (geom.section.clone(), geom.sign.clone());
            let mut head = div().relative().flex().justify_center();
            match &self.scroll {
                Some(scroll) => {
                    let (section, wrap) = (section_cell.get(), sign_cell.get());
                    let item = crate::scroll::Span {
                        top: wrap.top + margin_top,
                        bottom: wrap.bottom,
                    };
                    let height = item.height() - margin_bottom;
                    let top = f32::from(css(12.0));
                    let shift = crate::scroll::sticky_shift(scroll.y(), top, item, section);
                    let room = section.bottom - scroll.y() - top - height;
                    let fade = crate::scroll::fade(height - room, height);
                    let sign = sign
                        .top(gpui::px(shift - f32::from(css(16.0)) * fade))
                        .opacity(1.0 - fade);
                    head = head.child(scroll.measure(sign_cell));
                    // Stuck, it has to paint over the nodes passing under it.
                    head = if shift > 0.0 {
                        head.child(deferred(sign).with_priority(1))
                    } else {
                        head.child(sign)
                    };
                }
                None => head = head.child(sign),
            }
            let total = unit.nodes.len();
            let mut path = div()
                .relative()
                .flex()
                .flex_col()
                .w_full()
                .max_w(len(layout::TRAIL_WIDTH))
                .mx_auto()
                .pt(css(PATH_TOP))
                .pb(css(8.0))
                .child(Self::trail(total, wobble_max));
            for (i, node) in unit.nodes.iter().enumerate() {
                path = path.child(Self::node_row(
                    node,
                    i,
                    u,
                    total,
                    self.current.as_deref() == Some(node.lesson_id.as_str()),
                    self.open.as_deref() == Some(node.lesson_id.as_str()),
                    wobble_max,
                    self.on_toggle.clone(),
                    self.on_start.clone(),
                ));
            }
            let mut section = div().relative().child(head).child(path);
            if let Some(scroll) = &self.scroll {
                section = section.child(scroll.measure(section_cell));
            }
            root = root.child(section);
        }
        root
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wave_matches_the_web_rounding() {
        assert_eq!(wave_offset(0), 0.0);
        assert_eq!(wave_offset(2), 0.9749);
        assert_eq!(wave_offset(5), -0.9749);
    }

    #[test]
    fn glyph_contrast_follows_luminance() {
        assert_eq!(glyph_on(color::OLIVE), color::INK);
        assert_eq!(glyph_on(Rgba::rgb(0x1d3557)), color::PAPER);
    }

    #[test]
    fn scenery_sits_on_crests_and_cycles_by_unit() {
        assert!(scenery_for(0, 0).is_none());
        assert_eq!(scenery_for(2, 0).unwrap().0, "scenery/pine.svg");
        assert_eq!(scenery_for(5, 0).unwrap().0, "scenery/campfire.svg");
        assert_eq!(scenery_for(2, 1).unwrap().0, "scenery/boulder.svg");
    }

    #[test]
    fn diamonds_build() {
        let c = point(px(50.0), px(50.0));
        assert!(diamond_path(c, 68.0, 18.0).is_some());
        assert!(diamond_path(c, 92.0, 30.0).is_some());
    }

    #[test]
    fn trail_dots_are_evenly_spaced() {
        let dots = trail_dots(&[(0.0, 0.0), (0.0, 100.0)], 21.0);
        assert_eq!(dots.len(), 5);
        assert!((dots[1].1 - 21.0).abs() < 1.0);
    }
}
