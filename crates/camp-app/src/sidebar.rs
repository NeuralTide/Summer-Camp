//! The left rail (`.sidebar` and `.nav-item` in app.css).

use camp_theme::{Rgba, color, font, layout, radius};
use gpui::{App, FontWeight, IntoElement, SharedString, div, prelude::*};

use crate::pressable::{Physics, pressable};
use crate::style::{self, css, len};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    Home,
    Build,
    Library,
    Transfer,
    Profile,
    Settings,
}

impl Route {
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

    /// `--nav-accent` per item; items without one use the locked fill.
    fn accent(self) -> Option<Rgba> {
        match self {
            Route::Home => Some(color::EMBER),
            Route::Build => Some(color::SUN),
            Route::Library => Some(color::LIME),
            Route::Profile => Some(color::OLIVE),
            Route::Transfer | Route::Settings => None,
        }
    }

    fn physics(self) -> Physics {
        let base = self.accent().unwrap_or(color::LOCKED);
        Physics {
            fill: base.mix(color::CREAM, 0.55),
            hover_fill: base.mix(color::CREAM_DEEP, 0.55),
            ledge: self.accent().unwrap_or(color::BORDER_SOFT),
            ledge_h: 4.0,
        }
    }
}

fn nav_item(route: Route, on_select: impl Fn(Route, &mut App) + 'static) -> impl IntoElement {
    pressable(SharedString::from(format!("nav-{route:?}")), route.physics())
        .flex()
        .items_center()
        .gap(css(13.0))
        .w_full()
        .px(css(16.0))
        .py(css(12.0))
        .mb(css(18.0))
        .rounded(len(radius::PILL))
        .font_family(font::BODY)
        .text_size(css(14.5))
        .font_weight(FontWeight(600.0))
        .text_color(style::color(color::INK))
        // TODO(icons): port Icons.tsx as SVG assets; each item leads with a 19px icon (17px for Create).
        .child(route.label())
        .on_click(move |_, _, cx| on_select(route, cx))
}

pub fn sidebar(on_select: impl Fn(Route, &mut App) + Clone + 'static) -> impl IntoElement {
    let items = [Route::Home, Route::Build, Route::Library, Route::Transfer, Route::Profile];
    div()
        .flex()
        .flex_col()
        .flex_none()
        .w(len(layout::SIDEBAR))
        .h_full()
        .pt(css(26.0))
        .pb(css(26.0))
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
                .font_weight(FontWeight(600.0))
                .text_size(css(17.5))
                .text_color(style::color(color::INK))
                .whitespace_nowrap()
                .child("Summer Camp"),
        )
        .child(div().flex().flex_col().children(items.map(|r| nav_item(r, on_select.clone()))))
        .child(div().flex_1())
        .child(nav_item(Route::Settings, on_select))
}
