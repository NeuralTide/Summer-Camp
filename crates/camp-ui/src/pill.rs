//! Pills, chips and badges: small labelled objects.

use camp_theme::{Rgba, color, font, radius};
use gpui::{Div, IntoElement, SharedString, div, prelude::*};

use crate::icon::{Icon, icon};
use crate::style::{self, W500, W600, W700, css, len};
use crate::text::{TextExt, Tracked, label};

/// `.status-pill[data-status]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Neutral,
    Planning,
    Authoring,
    Reviewing,
    Ready,
    Failed,
}

/// `.status-pill`: mono 10.5px 600, 0.04em, uppercase, padding 4 10.
pub fn status_pill(status: Status, text: impl Into<SharedString>) -> Div {
    let (bg, fg) = match status {
        Status::Neutral => (color::LOCKED, color::INK_SOFT),
        Status::Planning | Status::Authoring => (color::ACCENT_SOFT, color::ACCENT_TEXT),
        Status::Reviewing => (
            color::GOLD.mix(color::PAPER_RAISED, 0.22),
            Rgba::rgb(0x6e5812),
        ),
        Status::Ready => (color::CORRECT_SOFT, Rgba::rgb(0x51651b)),
        Status::Failed => (color::WRONG_SOFT, Rgba::rgb(0xa1352b)),
    };
    let text: SharedString = text.into();
    div()
        .flex()
        .flex_shrink()
        .min_w_0()
        .items_center()
        .py(css(4.0))
        .px(css(10.0))
        .rounded(len(radius::PILL))
        .bg(style::color(bg))
        .text_color(style::color(fg))
        // Word by word, so a narrow table cell wraps the pill as CSS does.
        .flex_wrap()
        .gap_x(css(10.5 * 0.3))
        .children(
            text
                .split_whitespace()
                .map(|w| label(w.to_owned(), 10.5, W600, 0.04))
                .collect::<Vec<_>>(),
        )
}

/// `.chip[data-selected]` / `[data-verdict]`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChipState {
    #[default]
    Rest,
    Selected,
    Correct,
    Wrong,
}

/// `.chip`: the categorize exercise's item. 13px, padding 7 12, pill.
pub fn chip(state: ChipState, text: impl Into<SharedString>) -> Div {
    let (bg, fg, border) = match state {
        ChipState::Rest => (color::LOCKED, color::INK, color::BORDER_SOFT),
        ChipState::Selected => (color::INK, color::PAPER, color::BORDER),
        ChipState::Correct => (color::CORRECT_SOFT, Rgba::rgb(0x51651b), color::CORRECT),
        ChipState::Wrong => (color::WRONG_SOFT, Rgba::rgb(0xa1352b), color::WRONG),
    };
    div()
        .flex()
        .flex_none()
        .py(css(7.0))
        .px(css(12.0))
        .rounded(len(radius::PILL))
        .bg(style::color(bg))
        .text_color(style::color(fg))
        .border(crate::style::bw(1.5))
        .border_color(style::color(border))
        .text_size(css(13.0))
        .child(text.into())
}

/// `.course-mark`: a course's monogram on a tile tinted toward its accent.
/// `size` and `radius` vary per site (the profile's chips are 26px, radius 5).
pub fn course_mark(title: &str, accent: Rgba, size: f32, radius_px: f32, font_px: f32) -> Div {
    div()
        .size(css(size))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(css(radius_px))
        .display()
        .line_height(style::line(1.0))
        .text_size(css(font_px))
        .text_color(style::color(accent.mix(color::INK, 0.65)))
        .bg(style::color(accent.mix(color::PAPER_RAISED, 0.14)))
        .border(crate::style::bw(1.5))
        .border_color(style::color(accent.mix(color::BORDER_SOFT, 0.35)))
        .child(monogram(title))
}

/// The first letter or digit of a title, uppercased; `?` when there is none.
pub fn monogram(title: &str) -> String {
    title
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect())
        .unwrap_or_else(|| "?".into())
}

/// `.suggestion-pill__badge`: tiny tinted tag (9.5px mono 700).
pub fn accent_badge(accent: Rgba, text: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .flex_none()
        .py(css(3.0))
        .px(css(8.0))
        .rounded(len(radius::PILL))
        .text_color(style::color(accent.mix(color::INK, 0.65)))
        .bg(style::color(accent.mix(color::PAPER_RAISED, 0.14)))
        .border(crate::style::bw(1.5))
        .border_color(style::color(accent.mix(color::BORDER_SOFT, 0.45)))
        .child(label(text, 9.5, W700, 0.05))
}

/// `.suggestion-pill`: badge + title on a cream capsule with a sticker shadow.
pub fn suggestion_pill(
    accent: Rgba,
    badge: impl Into<SharedString>,
    title: impl Into<SharedString>,
) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(css(9.0))
        .pt(css(7.0))
        .pb(css(7.0))
        .pl(css(8.0))
        .pr(css(16.0))
        .rounded(len(radius::PILL))
        .border(crate::style::bw(1.5))
        .border_color(style::color(accent.mix(color::BORDER_SOFT, 0.4)))
        .bg(style::color(color::PAPER_RAISED))
        .shadow(style::shadows(&camp_theme::shadow::STICKER_SM))
        .text_size(css(13.0))
        .font_weight(W600)
        .whitespace_nowrap()
        .child(accent_badge(accent, badge))
        .child(title.into())
}

/// `.rail-stat`: one of the course rail's Today tiles (streak, XP).
/// `tint` is the inline colour the screen sets (flame, gold, or faint at zero).
pub fn rail_stat(
    which: Icon,
    value: impl Into<SharedString>,
    caption: impl Into<SharedString>,
    tint: Rgba,
) -> Div {
    div()
        .flex_1()
        .flex()
        .flex_col()
        .items_start()
        .gap(css(2.0))
        .py(css(10.0))
        .px(css(12.0))
        .rounded(len(radius::SM))
        .bg(style::color(color::PAPER))
        .border(crate::style::bw(1.5))
        .border_color(style::color(color::BORDER_SOFT))
        .text_color(style::color(tint))
        .child(icon(which, 17.0))
        .child(
            div()
                .font_family(font::DISPLAY)
                .font_weight(gpui::FontWeight::BOLD)
                .text_size(css(19.0))
                .text_color(style::color(color::INK))
                .tabular()
                .child(value.into()),
        )
        .child(
            div()
                .text_size(css(11.0))
                .text_color(style::color(color::INK_FAINT))
                .child(Tracked::upper(caption, 0.04)),
        )
}

/// The streak tile: flame when the streak is live, faint at zero.
pub fn streak_stat(days: u32) -> Div {
    rail_stat(
        Icon::Flame,
        days.to_string(),
        "streak",
        if days > 0 {
            color::FLAME
        } else {
            color::INK_FAINT
        },
    )
}

/// The XP tile, in gold.
pub fn xp_stat(xp: u32) -> Div {
    rail_stat(Icon::Bolt, xp.to_string(), "total XP", color::GOLD)
}

/// `.tile-stat`: the results screen's three tiles.
pub fn tile_stat(
    which: Option<Icon>,
    caption: impl Into<SharedString>,
    value: impl Into<SharedString>,
    accent: Option<Rgba>,
) -> Div {
    div()
        .flex()
        .flex_col()
        .rounded(len(radius::MD))
        .border(crate::style::bw(1.5))
        .border_color(style::color(color::BORDER))
        .bg(style::color(color::PAPER_RAISED))
        .py(css(13.0))
        .px(css(8.0))
        .shadow(style::shadows(&camp_theme::shadow::STICKER_SM))
        .child(
            div()
                .flex()
                .items_center()
                .justify_center()
                .gap(css(4.0))
                .font_family(font::MONO)
                .text_size(css(10.0))
                .text_color(style::color(accent.unwrap_or(color::INK_FAINT)))
                .children(which.map(|w| icon(w, 13.0)))
                .child(Tracked::upper(caption, 0.08)),
        )
        .child(
            div()
                .flex()
                .justify_center()
                .mt(css(4.0))
                .display()
                .text_size(css(24.0))
                .line_height(style::line(1.2))
                .child(value.into()),
        )
}

/// `.progress-pill`: the lesson player's step dots.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Todo,
    Done,
    Current,
}

pub fn progress_pills(steps: &[Step], accent: Rgba) -> Div {
    div()
        .flex()
        .items_center()
        .gap(css(5.0))
        .children(steps.iter().map(|s| {
            let (bg, w) = match s {
                Step::Todo => (color::BORDER_SOFT, 6.0),
                Step::Done => (color::INK, 6.0),
                Step::Current => (accent, 22.0),
            };
            div()
                .h(css(6.0))
                .w(css(w))
                .rounded(css(3.0))
                .bg(style::color(bg))
        }))
}

/// `.dot[data-on]`: driver status.
pub fn dot(on: bool) -> Div {
    div()
        .size(css(8.0))
        .flex_none()
        .rounded_full()
        .bg(style::color(if on {
            color::CORRECT
        } else {
            color::INK_FAINT
        }))
}

/// `.viewer__badge--quoted|restated|asserted`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sourcing {
    Quoted,
    Restated,
    Asserted,
}

pub fn sourcing_badge(kind: Sourcing) -> Div {
    let (bg, fg, text) = match kind {
        Sourcing::Quoted => (color::OLIVE.mix(color::PAPER, 0.82), color::PAPER, "Quoted"),
        Sourcing::Restated => (
            color::SUN.mix(color::PAPER, 0.45),
            color::INK.mix(color::EMBER, 0.75),
            "Restated",
        ),
        Sourcing::Asserted => (color::CREAM_DEEP, color::INK_FAINT, "Asserted"),
    };
    let el = div()
        .flex()
        .flex_none()
        .py(css(2.0))
        .px(css(9.0))
        .rounded(len(radius::PILL))
        .bg(style::color(bg))
        .text_color(style::color(fg))
        .text_size(css(11.0))
        .font_weight(W700)
        .child(Tracked::upper(text, 0.02));
    if kind == Sourcing::Asserted {
        el.border(crate::style::bw(1.0))
            .border_color(style::color(color::CREAM_DEEPER))
    } else {
        el
    }
}

/// `.composer__chip` / `.tray__opt`: small outlined mono toggles.
pub fn option_chip(text: impl Into<SharedString>, pressed: bool, hovered: bool) -> Div {
    let (bg, fg, border) = if pressed {
        (color::INK, color::PAPER, color::INK)
    } else if hovered {
        (color::PAPER, color::INK, color::INK_FAINT)
    } else {
        (color::PAPER, color::INK_SOFT, color::BORDER_SOFT)
    };
    div()
        .flex()
        .flex_none()
        .py(css(6.0))
        .px(css(10.0))
        .rounded(len(radius::PILL))
        .bg(style::color(bg))
        .text_color(style::color(fg))
        .border(crate::style::bw(1.5))
        .border_color(style::color(border))
        .child(label(text, 10.0, W600, 0.05))
}

/// `.chip-select`: a pill-shaped inline select trigger.
pub fn chip_select(text: impl Into<SharedString>) -> impl IntoElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .py(css(5.0))
        .px(css(11.0))
        .rounded(len(radius::PILL))
        .border(crate::style::bw(1.5))
        .border_color(style::color(color::BORDER))
        .bg(style::color(color::PAPER_RAISED))
        .text_size(css(12.5))
        .font_weight(W500)
        .child(text.into())
}
