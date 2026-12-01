//! Form controls and indicators: meter, checkbox, segmented control, select,
//! spinner, field labels.

use std::time::Duration;

use camp_theme::{Rgba, color, radius};
use gpui::{
    Animation, AnimationExt, AnyElement, App, ClickEvent, Div, ElementId, IntoElement, RenderOnce,
    SharedString, Transformation, Window, div, percentage, prelude::*, relative, svg,
};

use crate::icon::{Icon, icon};
use crate::motion::{Curve, Tween};
use crate::style::{self, W500, css, len};
use crate::text::Tracked;

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// `.meter`: a 7px progress track whose fill eases to its width over 0.5s.
#[derive(IntoElement)]
pub struct Meter {
    id: ElementId,
    value: f32,
    max: f32,
    color: Rgba,
}

impl Meter {
    pub fn new(id: impl Into<ElementId>, value: f32, max: f32) -> Self {
        Self {
            id: id.into(),
            value,
            max,
            color: color::ACCENT,
        }
    }
    /// `--meter-color`.
    pub fn color(mut self, c: Rgba) -> Self {
        self.color = c;
        self
    }
    /// The rounded percentage `Meter` in Chrome.tsx shows.
    pub fn percent(value: f32, max: f32) -> f32 {
        if max <= 0.0 {
            0.0
        } else {
            (value / max * 100.0).round().min(100.0)
        }
    }
}

impl RenderOnce for Meter {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let pct = Self::percent(self.value, self.max);
        let state =
            window.use_keyed_state(self.id.clone(), cx, |_, _| Tween::new(pct, 500, Curve::App));
        let w = state.update(cx, |t, _| {
            t.set(pct);
            t.value()
        });
        if state.read(cx).is_animating() {
            window.request_animation_frame();
        }
        div()
            .id(self.id)
            .flex_1()
            .h(css(7.0))
            .rounded(css(99.0))
            .bg(style::color(color::LOCKED))
            .overflow_hidden()
            .child(
                div()
                    .h_full()
                    .w(relative(w / 100.0))
                    .rounded(css(99.0))
                    .bg(style::color(self.color)),
            )
    }
}

/// The settings checkbox: a native 17px box with `accent-color: var(--ink)`,
/// drawn as Chromium draws it.
#[derive(IntoElement)]
pub struct Checkbox {
    id: ElementId,
    checked: bool,
    disabled: bool,
    on_toggle: Option<ToggleHandler>,
}

impl Checkbox {
    pub fn new(id: impl Into<ElementId>, checked: bool) -> Self {
        Self {
            id: id.into(),
            checked,
            disabled: false,
            on_toggle: None,
        }
    }
    pub fn disabled(mut self, d: bool) -> Self {
        self.disabled = d;
        self
    }
    pub fn on_toggle(mut self, f: impl Fn(bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Box::new(f));
        self
    }
}

impl RenderOnce for Checkbox {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let checked = self.checked;
        let mut el = div()
            .id(self.id)
            .size(css(17.0))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(css(2.0))
            .when(checked, |d| {
                d.bg(style::color(color::INK))
                    .text_color(style::color(color::PAPER))
            })
            .when(!checked, |d| {
                d.bg(style::color(color::PAPER))
                    .border(crate::style::bw(1.0))
                    .border_color(style::color(Rgba::rgb(0x767676)))
            })
            .when(checked, |d| d.child(icon(Icon::Check, 13.0)));
        if self.disabled {
            el = el.opacity(0.45);
        } else {
            el = el.cursor_pointer();
            if let Some(f) = self.on_toggle {
                el = el.on_click(move |_, w, cx| f(!checked, w, cx));
            }
        }
        el
    }
}

/// `.seg`: a row of `.seg__btn`s, one pressed.
#[derive(IntoElement)]
pub struct Segmented {
    id: ElementId,
    options: Vec<SharedString>,
    selected: usize,
    on_select: Option<SelectHandler>,
}

impl Segmented {
    pub fn new(
        id: impl Into<ElementId>,
        options: impl IntoIterator<Item = impl Into<SharedString>>,
        selected: usize,
    ) -> Self {
        Self {
            id: id.into(),
            options: options.into_iter().map(Into::into).collect(),
            selected,
            on_select: None,
        }
    }
    pub fn on_select(mut self, f: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Box::new(f));
        self
    }
}

impl RenderOnce for Segmented {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let on_select = self.on_select.map(std::rc::Rc::new);
        div()
            .id(self.id)
            .flex()
            .gap(css(7.0))
            .children(self.options.into_iter().enumerate().map(|(i, opt)| {
                let pressed = i == self.selected;
                let mut b = div()
                    .id(i)
                    .flex_1()
                    .flex()
                    .justify_center()
                    .py(css(10.0))
                    .px(css(12.0))
                    .rounded(len(radius::SM))
                    .text_size(css(13.5))
                    .font_weight(W500)
                    .border(crate::style::bw(1.5))
                    .cursor_pointer()
                    .bg(style::color(if pressed {
                        color::INK
                    } else {
                        color::PAPER_RAISED
                    }))
                    .text_color(style::color(if pressed {
                        color::PAPER
                    } else {
                        color::INK_SOFT
                    }))
                    .border_color(style::color(if pressed {
                        color::BORDER
                    } else {
                        color::BORDER_SOFT
                    }))
                    .child(opt);
                if let Some(f) = on_select.clone() {
                    b = b.on_click(move |_, w, cx| f(i, w, cx));
                }
                b
            }))
    }
}

/// `.field`: a mono caption over its control, 7px apart.
pub fn field(caption: impl Into<SharedString>, control: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(css(7.0))
        .child(field_label(caption))
        .child(control)
}

/// `.field label`: mono 11px, 0.08em, uppercase, faint.
pub fn field_label(caption: impl Into<SharedString>) -> Div {
    div()
        .font_family(camp_theme::font::MONO)
        .text_size(css(11.0))
        .text_color(style::color(color::INK_FAINT))
        .child(Tracked::upper(caption, 0.08))
}

/// `.select`: a closed select box showing `value`, with the two-triangle
/// chevron app.css draws from gradients. Clicking calls `on_click`; the
/// caller opens a [`crate::overlay::Menu`] to choose.
#[derive(IntoElement)]
pub struct Select {
    id: ElementId,
    value: SharedString,
    focused: bool,
    on_click: Option<ClickHandler>,
}

impl Select {
    pub fn new(id: impl Into<ElementId>, value: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            value: value.into(),
            focused: false,
            on_click: None,
        }
    }
    pub fn focused(mut self, f: bool) -> Self {
        self.focused = f;
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(f));
        self
    }
}

impl RenderOnce for Select {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let mut el = crate::input::field_chrome(self.focused)
            .id(self.id)
            .relative()
            .pr(css(40.0))
            .cursor_pointer()
            .child(
                div()
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .child(self.value),
            )
            .child(
                // Two 5×5 gradient half-squares placed at `calc(100% - 19px)`
                // and `calc(100% - 14px)`, 21px down: together one downward
                // triangle 10 wide and 5 tall, its right edge 14px in.
                div()
                    .absolute()
                    .right(css(14.0))
                    .top(css(21.0))
                    .w(css(10.0))
                    .h(css(5.0))
                    .child(chevron_glyph()),
            );
        if let Some(f) = self.on_click {
            el = el.on_click(f);
        }
        el
    }
}

/// The select's chevron: the two gradient triangles, as one path.
fn chevron_glyph() -> AnyElement {
    gpui::canvas(
        |_, _, _| {},
        |bounds, _, window, _| {
            let (x, y, w, h) = (
                bounds.origin.x,
                bounds.origin.y,
                bounds.size.width,
                bounds.size.height,
            );
            let mut b = gpui::PathBuilder::fill();
            b.move_to(gpui::point(x, y));
            b.line_to(gpui::point(x + w, y));
            b.line_to(gpui::point(x + w / 2.0, y + h));
            b.close();
            if let Ok(path) = b.build() {
                window.paint_path(path, style::color(color::INK_FAINT));
            }
        },
    )
    .size_full()
    .into_any_element()
}

/// `.spinner`: a 16px ring in the soft border colour with an ink top arc,
/// turning linearly every 0.8s.
pub fn spinner(id: impl Into<ElementId>, size: f32) -> impl IntoElement {
    let id: ElementId = id.into();
    div()
        .relative()
        .size(css(size))
        .flex_none()
        .child(
            svg()
                .path("icons/spinner-track.svg")
                .absolute()
                .size(css(size))
                .text_color(style::color(color::BORDER_SOFT)),
        )
        .child(
            svg()
                .path("icons/spinner-arc.svg")
                .absolute()
                .size(css(size))
                .text_color(style::color(color::INK))
                .with_animation(
                    id,
                    Animation::new(Duration::from_millis(800)).repeat(),
                    |s, t| s.with_transformation(Transformation::rotate(percentage(t))),
                ),
        )
}

type ToggleHandler = Box<dyn Fn(bool, &mut Window, &mut App) + 'static>;

type SelectHandler = Box<dyn Fn(usize, &mut Window, &mut App) + 'static>;
