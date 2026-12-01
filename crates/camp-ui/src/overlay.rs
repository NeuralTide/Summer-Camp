//! Things that float: modal dialogs, toasts, tooltips, menus, and the scroll
//! container.
//!
//! The web app has a modal (`.report-scrim` + `.report-card`) and nothing
//! else here: it uses the browser's `title` tooltips and has no toast. The
//! tooltip and toast below are built from the same vocabulary (ink label,
//! plank card) so screens have them when they need one.

use camp_theme::{color, radius, shadow};
use gpui::{
    AnyElement, AnyView, App, Context, Div, ElementId, IntoElement, ParentElement, Render,
    RenderOnce, SharedString, Stateful, Window, anchored, deferred, div, point, prelude::*, px,
};

use crate::card::{Plank, card};
use crate::style::{self, css, ink_alpha, len};

/// A full-window layer drawn above everything else in the window.
pub fn layer(window: &Window) -> Div {
    let vp = window.viewport_size();
    div().w(vp.width).h(vp.height)
}

fn on_top(window: &Window, content: impl IntoElement, priority: usize) -> impl IntoElement {
    deferred(
        anchored()
            .position(point(px(0.0), px(0.0)))
            .child(layer(window).child(content)),
    )
    .with_priority(priority)
}

/// `.report-scrim` + `.report-card`: a dimmed page with a card centred on it,
/// at most 460px wide. Clicks on the scrim call `on_dismiss`.
#[derive(IntoElement)]
pub struct Modal {
    id: ElementId,
    width: f32,
    on_dismiss: Option<DismissHandler>,
    children: Vec<AnyElement>,
}

impl Modal {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            width: 460.0,
            on_dismiss: None,
            children: Vec::new(),
        }
    }
    /// `max-width` of the card, CSS px.
    pub fn width(mut self, w: f32) -> Self {
        self.width = w;
        self
    }
    pub fn on_dismiss(mut self, f: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Box::new(f));
        self
    }
}

impl ParentElement for Modal {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements)
    }
}

impl RenderOnce for Modal {
    fn render(self, window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let dismiss = self.on_dismiss.map(std::rc::Rc::new);
        let mut scrim = div()
            .id(self.id)
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p(len(camp_theme::layout::GUTTER))
            .bg(style::color(ink_alpha(0.34)))
            .occlude();
        if let Some(d) = dismiss {
            scrim = scrim.on_click(move |_, w, cx| d(w, cx));
        }
        let card = card()
            .id("modal-card")
            .w_full()
            .max_w(css(self.width))
            // Swallow clicks so they do not reach the scrim.
            .on_click(|_, _, cx| cx.stop_propagation())
            .children(self.children);
        on_top(window, scrim.child(card), 80)
    }
}

/// A toast: a short message on a plank, bottom centre, above the page.
#[derive(IntoElement)]
pub struct Toast {
    message: SharedString,
    tone: Tone,
}

/// Toast colouring, from the verdict palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tone {
    #[default]
    Neutral,
    Good,
    Bad,
}

impl Toast {
    pub fn new(message: impl Into<SharedString>) -> Self {
        Self {
            message: message.into(),
            tone: Tone::Neutral,
        }
    }
    pub fn tone(mut self, t: Tone) -> Self {
        self.tone = t;
        self
    }

    /// The toast body without its positioning, for the gallery.
    pub fn body(&self) -> Div {
        let (fill, ledge, fg) = match self.tone {
            Tone::Neutral => (color::PAPER_RAISED, color::LEDGE, color::INK),
            Tone::Good => (
                color::CORRECT_SOFT,
                color::CORRECT.mix(style::BLACK, 0.55),
                gpui_rgb(0x51651b),
            ),
            Tone::Bad => (
                color::WRONG_SOFT,
                color::WRONG.mix(style::BLACK, 0.55),
                gpui_rgb(0xa1352b),
            ),
        };
        Plank::default()
            .fill(fill)
            .ledge(ledge)
            .radius(radius::MD)
            .el()
            .py(css(12.0))
            .px(css(18.0))
            .text_size(css(14.0))
            .text_color(style::color(fg))
            .child(self.message.clone())
    }
}

fn gpui_rgb(hex: u32) -> camp_theme::Rgba {
    camp_theme::Rgba::rgb(hex)
}

impl RenderOnce for Toast {
    fn render(self, window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let body = self.body();
        on_top(
            window,
            div()
                .size_full()
                .flex()
                .flex_col()
                .justify_end()
                .items_center()
                .pb(css(84.0))
                .child(body),
            70,
        )
    }
}

/// A tooltip view: an ink label, 12px Plex, for `.tooltip(..)` on any element.
///
/// ```ignore
/// div().id("x").tooltip(Tooltip::text("Delete course"))
/// ```
pub struct Tooltip {
    text: SharedString,
}

impl Tooltip {
    pub fn text(
        text: impl Into<SharedString>,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        let text: SharedString = text.into();
        move |_, cx| cx.new(|_| Tooltip { text: text.clone() }).into()
    }

    /// The tooltip body, for the gallery.
    pub fn body(text: impl Into<SharedString>) -> Div {
        crate::text::body()
            .py(css(5.0))
            .px(css(9.0))
            .rounded(len(radius::SM))
            .bg(style::color(color::INK))
            .text_color(style::color(color::PAPER))
            .text_size(css(12.0))
            .line_height(style::line(1.4))
            .shadow(style::shadows(&shadow::STICKER_SM))
            .child(text.into())
    }
}

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .pl(px(4.0))
            .pt(px(8.0))
            .child(Self::body(self.text.clone()))
    }
}

/// A dropdown list for [`crate::controls::Select`]: a plank of options, one
/// highlighted. Render it inside a relatively positioned wrapper under the
/// trigger; it floats above siblings.
#[derive(IntoElement)]
pub struct Menu {
    id: ElementId,
    options: Vec<SharedString>,
    selected: Option<usize>,
    on_pick: Option<PickHandler>,
}

impl Menu {
    pub fn new(
        id: impl Into<ElementId>,
        options: impl IntoIterator<Item = impl Into<SharedString>>,
    ) -> Self {
        Self {
            id: id.into(),
            options: options.into_iter().map(Into::into).collect(),
            selected: None,
            on_pick: None,
        }
    }
    pub fn selected(mut self, i: usize) -> Self {
        self.selected = Some(i);
        self
    }
    pub fn on_pick(mut self, f: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(std::rc::Rc::new(f));
        self
    }
}

impl RenderOnce for Menu {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let list = Plank::default()
            .radius(radius::SM)
            .el()
            .id(self.id)
            .flex()
            .flex_col()
            .py(css(4.0))
            .occlude()
            .children(self.options.into_iter().enumerate().map(|(i, o)| {
                let sel = Some(i) == self.selected;
                let mut row = div()
                    .id(i)
                    .py(css(7.0))
                    .px(css(14.0))
                    .text_size(css(14.0))
                    .cursor_pointer()
                    .when(sel, |d| {
                        d.bg(style::color(color::INK))
                            .text_color(style::color(color::PAPER))
                    })
                    .when(!sel, |d| d.hover(|s| s.bg(style::color(color::CREAM_DEEP))))
                    .child(o);
                if let Some(f) = self.on_pick.clone() {
                    row = row.on_click(move |_, w, cx| f(i, w, cx));
                }
                row
            }));
        deferred(anchored().child(div().mt(css(6.0)).child(list))).with_priority(60)
    }
}

/// A vertical scroll container. GPUI needs an id to keep the offset.
pub fn scroll_view(id: impl Into<ElementId>) -> Stateful<Div> {
    div().id(id).flex().flex_col().min_h_0().overflow_y_scroll()
}

type DismissHandler = Box<dyn Fn(&mut Window, &mut App) + 'static>;

type PickHandler = std::rc::Rc<dyn Fn(usize, &mut Window, &mut App) + 'static>;
