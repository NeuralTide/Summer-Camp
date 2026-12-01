use crate::{
    app::{Action, CampApp, Page},
    style::css,
};
use camp_theme::font;
use camp_ui::{
    card::card,

    markdown::markdown,
    shell::{Route, Shell, Sidebar},
};
use gpui::{AnyElement, Context, Div, FontWeight, Window, div, prelude::*};
fn title(text: impl Into<gpui::SharedString>) -> Div {
    div()
        .font_family(font::DISPLAY)
        .font_weight(FontWeight(600.0))
        .text_size(css(26.0))
        .child(text.into())
}
fn paragraph(text: impl Into<gpui::SharedString>) -> Div {
    div()
        .text_size(css(15.5))
        .line_height(gpui::relative(1.6))
        .child(text.into())
}
fn row() -> Div {
    div().flex().flex_wrap().items_center().gap(css(12.0))
}
fn stack() -> Div {
    div().flex().flex_col().gap(css(18.0))
}
impl CampApp {
    pub fn screen(&self, cx: &Context<Self>) -> AnyElement {
        // Ported screens lay out their own `.page`; the rest share the
        // default 900px column until they are ported.
        match &self.page {
            Page::Nav(Route::Settings) => return self.settings(cx).into_any_element(),
            Page::Nav(Route::Library) => return self.library(cx).into_any_element(),
            Page::Nav(Route::Profile) => return self.profile(cx).into_any_element(),
            Page::Nav(Route::Transfer) => return self.transfer(cx).into_any_element(),
            Page::Nav(Route::Build) => return self.build_screen(cx).into_any_element(),
            Page::Course(id) => return self.course_screen(id, cx).into_any_element(),
            Page::Nav(Route::Home) => return self.home(cx).into_any_element(),
            Page::Sources(id) => return self.sources(id, cx).into_any_element(),
            Page::SourceClaim(id, claim) => return self.source_claim(id, claim, cx).into_any_element(),
            _ => {}
        }
        camp_ui::shell::page(Some(900.0), false)
            .child(div().flex().flex_col().gap(css(18.0)).child(self.legacy_screen(cx)))
            .into_any_element()
    }
    fn legacy_screen(&self, cx: &Context<Self>) -> AnyElement {
        match &self.page{
            Page::Nav(Route::Home)=>unreachable!("handled in screen()"),
            Page::Nav(Route::Library)=>unreachable!("handled in screen()"),
            Page::Nav(Route::Build)=>unreachable!("handled in screen()"),
            Page::Nav(Route::Transfer)=>unreachable!("handled in screen()"),
            Page::Nav(Route::Profile)=>unreachable!("handled in screen()"),
            Page::Nav(Route::Settings)=>unreachable!("handled in screen()"),
            Page::Course(_)=>unreachable!("handled in screen()"),
            Page::Player=>unreachable!("rendered full-screen"),
            Page::Results=>unreachable!("rendered full-screen"),
            Page::Sources(_)=>unreachable!("handled in screen()"),
            Page::Lecture=>{let mut page=stack();if let Some(lecture)=&self.lecture{page=page.child(lecture.clone());}page.into_any_element()},
            Page::Widget=>{let mut page=stack().child(title("Interactive lesson")).child(self.button("reset-widget","Reset",Action::ResetWidget,cx));if let Some(widget)=&self.widget{page=page.child(widget.clone());}page.into_any_element()},
            Page::SourceClaim(..)=>unreachable!("handled in screen()"),
        }
    }
    pub fn chat_panel(&self, cx: &Context<Self>) -> Div {
        let mut panel = card().child(title("Tutor"));
        for (role, text) in &self.messages {
            panel = panel.child(
                div()
                    .mt(css(14.0))
                    .child(paragraph(role.clone()).font_weight(FontWeight(600.0)))
                    .child(markdown(text)),
            );
        }
        panel = panel.child(self.fields["chat"].clone());
        panel = panel.child(
            row()
                .child(self.button(
                    "voice",
                    if self.listening {
                        "Stop microphone"
                    } else {
                        "Microphone"
                    },
                    Action::Voice,
                    cx,
                ))
                .child(self.button("speak", "Read aloud", Action::Speak, cx)),
        );
        panel.child(if self.busy {
            self.button("stop-chat", "Stop", Action::StopChat, cx)
        } else {
            self.button("send-chat", "Send", Action::Chat, cx)
        })
    }
}
impl gpui::Render for CampApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
        match self.page {
            Page::Player => return self.player_screen(cx).into_any_element(),
            Page::Results => return self.results_screen(cx).into_any_element(),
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
        content = content.child(self.screen(cx));
        Shell::new(sidebar).child(content).into_any_element()
    }
}
