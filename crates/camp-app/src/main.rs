//! Summer Camp desktop app.
//!
//! Status: shell only. The sidebar is ported from app.css; the main pane is a
//! placeholder list of courses read through `camp_core::Store` until the
//! library and course screens are ported.

mod pressable;
mod sidebar;
mod style;

use std::borrow::Cow;

use camp_core::store::{CourseSummary, Store, default_data_dir};
use camp_theme::{Rgba, color, font, layout, radius, shadow};
use gpui::{
    App, Application, Bounds, Context, FontWeight, Window, WindowBounds, WindowOptions, div, prelude::*, px, size,
};

use sidebar::{Route, sidebar};
use style::{css, len};

/// Static instances of the web app's variable Instrument Sans at the weights
/// app.css uses. GPUI's Linux text stack does not read a variable font's
/// weight axis, so each weight ships as its own face.
const FONTS: [&[u8]; 4] = [
    include_bytes!("../assets/fonts/instrument-sans-400.ttf"),
    include_bytes!("../assets/fonts/instrument-sans-500.ttf"),
    include_bytes!("../assets/fonts/instrument-sans-600.ttf"),
    include_bytes!("../assets/fonts/instrument-sans-700.ttf"),
];

struct CampApp {
    route: Route,
    courses: Vec<CourseSummary>,
    load_error: Option<String>,
}

impl CampApp {
    fn new() -> Self {
        match Store::open(default_data_dir()) {
            Ok(store) => Self { route: Route::Library, courses: store.list_courses(), load_error: None },
            Err(e) => Self { route: Route::Library, courses: Vec::new(), load_error: Some(e.to_string()) },
        }
    }

    fn course_card(c: &CourseSummary) -> impl IntoElement {
        let accent = Rgba::from_hex(&c.color).unwrap_or(color::OLIVE);
        div()
            .flex()
            .items_center()
            .gap(css(14.0))
            .p(css(16.0))
            .mb(css(14.0))
            .rounded(len(radius::LG))
            .bg(style::color(color::PAPER_RAISED))
            .shadow(style::shadows(&shadow::PLANK).into_iter().rev().collect())
            .child(div().size(css(28.0)).flex_none().rounded(len(radius::SM)).bg(style::color(accent)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .font_family(font::DISPLAY)
                            .font_weight(FontWeight(600.0))
                            .text_size(css(17.0))
                            .child(c.title.clone()),
                    )
                    .child(
                        div()
                            .text_size(css(13.0))
                            .text_color(style::color(color::INK_SOFT))
                            .child(format!("{} of {} lessons written", c.authored_count, c.lesson_count)),
                    ),
            )
    }
}

impl Render for CampApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let handle = cx.entity().downgrade();
        let select = move |route: Route, cx: &mut App| {
            let _ = handle.update(cx, |this, cx| {
                this.route = route;
                cx.notify();
            });
        };

        div()
            .flex()
            .size_full()
            .bg(style::color(color::PAPER))
            .font_family(font::BODY)
            .text_size(css(15.5))
            .text_color(style::color(color::INK))
            .child(sidebar(select))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .p(len(layout::GUTTER))
                    .child(
                        div()
                            .font_family(font::DISPLAY)
                            .font_weight(FontWeight(600.0))
                            .text_size(css(28.0))
                            .mb(css(18.0))
                            .child(self.route.label()),
                    )
                    .children(self.load_error.clone().map(|e| div().text_color(style::color(color::WRONG)).child(e)))
                    .children(self.courses.iter().map(Self::course_card)),
            )
    }
}

fn main() {
    Application::new().run(|cx: &mut App| {
        cx.text_system()
            .add_fonts(FONTS.iter().map(|f| Cow::Borrowed(*f)).collect())
            .expect("bundled font failed to load");
        let bounds = Bounds::centered(None, size(px(1440.0), px(960.0)), cx);
        cx.open_window(
            WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() },
            |_, cx| cx.new(|_| CampApp::new()),
        )
        .expect("failed to open window");
        cx.activate(true);
    });
}
