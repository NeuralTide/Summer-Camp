//! The app frame: `.shell`, `.sidebar` and `.nav-item`.
//!
//! Wide windows get the left rail (`--sidebar` 232px, brand, five capsules, a
//! spacer and Settings). At `max-width: 780px` the stylesheet turns the rail
//! into a fixed bottom bar: brand and spacer hidden, items stacked icon over a
//! 10.5px label and spread across the width, with a 1.5px top seam. The media
//! query compares the window's own width (before the page zoom) with 780.

use camp_theme::{Rgba, color, font, layout, radius};
use gpui::{
    AnyElement, App, ClickEvent, Div, ElementId, IntoElement, ParentElement, RenderOnce,
    SharedString, Window, div, prelude::*, px,
};

use crate::icon::{Icon, icon};
use crate::pressable::{Forced, Physics, pressable};
use crate::style::{self, W600, css, len};

/// The breakpoint in app.css's `@media (max-width: 780px)`, in window pixels.
pub const NARROW_MAX: f32 = 780.0;

/// Whether the narrow (bottom bar) layout applies to this window.
pub fn is_narrow(window: &Window) -> bool {
    window.viewport_size().width <= px(NARROW_MAX)
}

/// A sidebar destination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Route {
    Home,
    Build,
    Library,
    Transfer,
    Profile,
    Settings,
}

impl Route {
    pub const NAV: [Route; 5] = [
        Route::Home,
        Route::Build,
        Route::Library,
        Route::Transfer,
        Route::Profile,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Route::Home => "Home",
            Route::Build => "Create",
            Route::Library => "Courses",
            Route::Transfer => "Import / Export",
            Route::Profile => "Profile",
            Route::Settings => "Settings",
        }
    }

    /// The icon and its size, as App.tsx sets them (Create's filled sparkle
    /// is two sizes down to match the stroked outlines optically).
    pub fn icon(self) -> (Icon, f32) {
        match self {
            Route::Home => (Icon::Home, 19.0),
            Route::Build => (Icon::Sparkle, 17.0),
            Route::Library => (Icon::Book, 19.0),
            Route::Transfer => (Icon::Transfer, 19.0),
            Route::Profile => (Icon::User, 19.0),
            Route::Settings => (Icon::Gear, 19.0),
        }
    }

    /// `--nav-accent`; items without one use the locked fill.
    pub fn accent(self) -> Option<Rgba> {
        match self {
            Route::Home => Some(color::EMBER),
            Route::Build => Some(color::SUN),
            Route::Library => Some(color::LIME),
            Route::Profile => Some(color::OLIVE),
            Route::Transfer | Route::Settings => None,
        }
    }

    /// `.nav-item[data-nav]`: face 55% accent into cream (cream-deep on
    /// hover), ledge the accent undiluted.
    pub fn physics(self) -> Physics {
        let base = self.accent().unwrap_or(color::LOCKED);
        Physics {
            fill: base.mix(color::CREAM, 0.55),
            hover_fill: base.mix(color::CREAM_DEEP, 0.55),
            ledge: self.accent().unwrap_or(color::BORDER_SOFT),
            ..Physics::default()
        }
    }
}

type SelectHandler = std::rc::Rc<dyn Fn(Route, &mut Window, &mut App) + 'static>;

/// One `.nav-item` capsule.
#[derive(IntoElement)]
pub struct NavItem {
    route: Route,
    current: bool,
    narrow: bool,
    forced: Forced,
    on_click: Option<ClickHandler>,
}

impl NavItem {
    pub fn new(route: Route) -> Self {
        Self {
            route,
            current: false,
            narrow: false,
            forced: Forced::None,
            on_click: None,
        }
    }
    /// `aria-current="page"`. Looks the same by design; kept for semantics.
    pub fn current(mut self, c: bool) -> Self {
        self.current = c;
        self
    }
    /// The bottom-bar form.
    pub fn narrow(mut self, n: bool) -> Self {
        self.narrow = n;
        self
    }
    pub fn forced(mut self, f: Forced) -> Self {
        self.forced = f;
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(f));
        self
    }
}

impl RenderOnce for NavItem {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (ic, size) = self.route.icon();
        let mut el = pressable(
            SharedString::from(format!("nav-{:?}", self.route)),
            self.route.physics(),
            false,
            self.forced,
            window,
            cx,
        )
        .flex()
        .items_center()
        .py(css(12.0))
        .px(css(16.0))
        .rounded(len(radius::PILL))
        .font_family(font::BODY)
        .font_weight(W600)
        .whitespace_nowrap();
        el = if self.narrow {
            el.flex_col().gap(css(3.0)).text_size(css(10.5))
        } else {
            el.gap(css(13.0))
                .w_full()
                .mb(css(18.0))
                .text_size(css(14.5))
        };
        el = el.child(icon(ic, size)).child(self.route.label());
        if let Some(f) = self.on_click {
            el = el.on_click(f);
        }
        el
    }
}

/// `.sidebar`: the left rail, or the bottom bar when `narrow`.
#[derive(IntoElement)]
pub struct Sidebar {
    current: Option<Route>,
    narrow: bool,
    forced: Option<(Route, Forced)>,
    on_select: Option<SelectHandler>,
}

impl Sidebar {
    pub fn new() -> Self {
        Self {
            current: None,
            narrow: false,
            forced: None,
            on_select: None,
        }
    }
    pub fn current(mut self, r: Route) -> Self {
        self.current = Some(r);
        self
    }
    pub fn narrow(mut self, n: bool) -> Self {
        self.narrow = n;
        self
    }
    /// Pin one item's hover/active look (gallery and parity captures).
    pub fn forced(mut self, r: Route, f: Forced) -> Self {
        self.forced = Some((r, f));
        self
    }
    pub fn on_select(mut self, f: impl Fn(Route, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(std::rc::Rc::new(f));
        self
    }

    fn item(&self, r: Route) -> NavItem {
        let mut item = NavItem::new(r)
            .current(self.current == Some(r))
            .narrow(self.narrow);
        if let Some((fr, f)) = self.forced
            && fr == r
        {
            item = item.forced(f);
        }
        if let Some(cb) = self.on_select.clone() {
            item = item.on_click(move |_, w, cx| cb(r, w, cx));
        }
        item
    }
}

impl Default for Sidebar {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderOnce for Sidebar {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        if self.narrow {
            let mut items: Vec<AnyElement> = Route::NAV
                .iter()
                .map(|r| self.item(*r).into_any_element())
                .collect();
            items.push(self.item(Route::Settings).into_any_element());
            return div()
                .flex()
                .flex_none()
                .items_center()
                .w_full()
                .pt(css(8.0))
                .pb(css(8.0))
                .px(css(12.0))
                .bg(style::color(color::PAPER))
                .border_t(crate::style::bw(1.5))
                .border_color(style::color(color::BORDER_SOFT))
                .child(div().flex().w_full().justify_around().children(items));
        }
        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(len(layout::SIDEBAR))
            .h_full()
            .py(css(26.0))
            .px(len(layout::GUTTER))
            .bg(style::color(color::PAPER))
            .child(
                div()
                    .flex()
                    .items_center()
                    .pt(css(2.0))
                    .pb(css(26.0))
                    .pl(css(16.0))
                    .font_family(font::DISPLAY)
                    .font_weight(W600)
                    .text_size(css(17.5))
                    .line_height(style::line(1.6))
                    .text_color(style::color(color::INK))
                    .whitespace_nowrap()
                    .child("Summer Camp"),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .children(Route::NAV.map(|r| self.item(r))),
            )
            .child(div().flex_1())
            .child(self.item(Route::Settings))
    }
}

/// `.shell`: sidebar beside the main pane, or main over a bottom bar.
/// Carries the `body` text defaults (Plex Sans 15.5/1.6, ink, white page).
#[derive(IntoElement)]
pub struct Shell {
    sidebar: Sidebar,
    narrow: Option<bool>,
    scroll: Option<gpui::ScrollHandle>,
    main: Vec<AnyElement>,
}

impl Shell {
    pub fn new(sidebar: Sidebar) -> Self {
        Self {
            sidebar,
            narrow: None,
            scroll: None,
            main: Vec::new(),
        }
    }
    /// Track the page's scroll, for the scroll-linked effects in [`crate::scroll`].
    pub fn scroll(mut self, handle: gpui::ScrollHandle) -> Self {
        self.scroll = Some(handle);
        self
    }
    /// Force the layout instead of reading the window width.
    pub fn narrow(mut self, n: bool) -> Self {
        self.narrow = Some(n);
        self
    }
}

impl ParentElement for Shell {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.main.extend(elements)
    }
}

impl RenderOnce for Shell {
    fn render(self, window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let narrow = self.narrow.unwrap_or_else(|| is_narrow(window));
        let main = div()
            .id("main")
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .when_some(self.scroll, |d, h| d.track_scroll(&h))
            .children(self.main);
        let root = page_root().size_full().flex();
        if narrow {
            root.flex_col().child(main).child(self.sidebar.narrow(true))
        } else {
            root.child(self.sidebar.narrow(false)).child(main)
        }
    }
}

/// `html, body`: the white page with body type set.
pub fn page_root() -> Div {
    crate::text::body().bg(style::color(color::PAPER))
}

/// `.page`: the centred column, `max-width` 900 (`wide` 1100, `narrow` 620),
/// padding 26px gutter 90px (20 16 100 in the narrow layout).
pub fn page(max_width: Option<f32>, narrow_layout: bool) -> Div {
    let el = div().w_full().mx_auto().flex().flex_col();
    let el = match max_width {
        Some(w) => el.max_w(css(w)),
        None => el,
    };
    if narrow_layout {
        el.pt(css(20.0)).px(css(16.0)).pb(css(100.0))
    } else {
        el.pt(css(26.0)).px(len(layout::GUTTER)).pb(css(90.0))
    }
}

/// `.pagehead`: eyebrow, a 27px `h1` 4px below it, and a 14px muted lede.
pub fn pagehead(
    eyebrow: impl Into<SharedString>,
    title: impl Into<SharedString>,
    lede: Option<SharedString>,
) -> Div {
    div()
        .mb(css(20.0))
        .child(crate::text::eyebrow(eyebrow))
        .child(
            crate::text::heading(crate::text::H::H1, title)
                .text_size(css(27.0))
                .mt(css(4.0)),
        )
        .children(lede.map(|l| {
            div()
                .mt(css(6.0))
                .text_size(css(14.0))
                .text_color(style::color(color::INK_SOFT))
                .child(l)
        }))
}

/// A labelled id for elements made in loops.
pub fn eid(prefix: &str, i: usize) -> ElementId {
    ElementId::Name(format!("{prefix}-{i}").into())
}

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;
