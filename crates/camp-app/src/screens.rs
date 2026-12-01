//! Routing: which screen the current page shows, inside or over the shell.
use crate::{
    app::{Action, CampApp, Page},
    style::css,
};
use camp_ui::{
    button::{Button, Size, Variant},
    icon::Icon,
    shell::{Route, Shell, Sidebar, page, pagehead},
};
use gpui::{AnyElement, Context, Div, Window, div, prelude::*};

impl CampApp {
    pub fn screen(&self, cx: &Context<Self>) -> AnyElement {
        match &self.page {
            Page::Nav(Route::Home) => self.home(cx).into_any_element(),
            Page::Nav(Route::Build) => self.build_screen(cx).into_any_element(),
            Page::Nav(Route::Library) => self.library(cx).into_any_element(),
            Page::Nav(Route::Transfer) => self.transfer(cx).into_any_element(),
            Page::Nav(Route::Profile) => self.profile(cx).into_any_element(),
            Page::Nav(Route::Settings) => self.settings(cx).into_any_element(),
            Page::Course(id) => self.course_screen(id, cx).into_any_element(),
            Page::Sources(id) => self.sources(id, cx).into_any_element(),
            Page::SourceClaim(id, claim) => self.source_claim(id, claim, cx).into_any_element(),
            Page::Lecture => self.lecture_page().into_any_element(),
            Page::Widget => self.widget_page(cx).into_any_element(),
            // Drawn over the whole window by `render`.
            Page::Player | Page::Results => div().into_any_element(),
        }
    }

    /// A narrated lecture (native addition).
    fn lecture_page(&self) -> Div {
        page(Some(900.0), false)
            .child(pagehead("Summer Camp", "Lecture", None))
            .children(self.lecture.clone())
    }

    /// An agent-made interactive widget (native addition).
    fn widget_page(&self, cx: &Context<Self>) -> Div {
        page(Some(900.0), false)
            .child(
                div()
                    .flex()
                    .items_end()
                    .justify_between()
                    .gap(css(16.0))
                    .child(pagehead("Summer Camp", "Interactive lesson", None))
                    .child(
                        div().mb(css(20.0)).child(
                            Button::new("reset-widget", "Reset")
                                .size(Size::Sm)
                                .variant(Variant::Flat)
                                .icon(Icon::Clock, 14.0)
                                .on_click(cx.listener(|this, _, w, cx| this.dispatch(Action::ResetWidget, w, cx))),
                        ),
                    ),
            )
            .children(self.widget.clone())
    }
}
impl gpui::Render for CampApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.viewport = window.viewport_size();
        // The web sidebar lights Home inside a course because its Home led to
        // the last course. Here Home is the tutor chat, so Courses is the
        // parent of a course page.
        let route = match &self.page {
            Page::Nav(route) => *route,
            Page::Course(_)
            | Page::Player
            | Page::Results
            | Page::Sources(_)
            | Page::SourceClaim(_, _)
            | Page::Widget
            | Page::Lecture => Route::Library,
        };
        // The player covers the whole window, sidebar included, as in the web app.
        // Drawn outside the shell, so they set body type themselves.
        match self.page {
            Page::Player => {
                return camp_ui::text::body().size_full().child(self.player_screen(cx)).into_any_element();
            }
            Page::Results => {
                return camp_ui::text::body().size_full().child(self.results_screen(cx)).into_any_element();
            }
            _ => {}
        }
        let handler = cx.listener(|this, route: &Route, window, cx| {
            this.dispatch(Action::Nav(*route), window, cx)
        });
        let sidebar = Sidebar::new()
            .current(route)
            .on_select(move |route, window, cx| handler(&route, window, cx));
        let mut content = div().flex().flex_col().min_w_0();
        let banners: Vec<_> = self
            .error
            .iter()
            .map(|e| camp_ui::card::notice(false).child(e.clone()))
            .chain(
                self.notice
                    .iter()
                    .map(|n| camp_ui::card::notice(true).child(n.clone())),
            )
            .collect();
        if !banners.is_empty() {
            content = content.child(
                camp_ui::shell::page(Some(900.0), false)
                    .pb(css(0.0))
                    .gap(css(10.0))
                    .children(banners),
            );
        }
        // Scroll-linked effects place themselves at render time.
        content = content
            .child(self.screen(cx))
            .on_scroll_wheel(cx.listener(|_, _, _, cx| cx.notify()));
        Shell::new(sidebar).scroll(self.main_scroll.clone()).child(content).into_any_element()
    }
}
