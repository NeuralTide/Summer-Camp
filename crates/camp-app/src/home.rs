//! Home: the tutor chat, with the course you were last in one tap away.
//!
//! The web app's Home jumped straight to the last course. The native app
//! makes the main chat the home screen (docs/rust-rewrite.md, step 4), built
//! from the same pieces as the Build interview so it reads as one product.

use crate::app::{Action, CampApp};
use crate::build::chat_bubble;
use crate::style::{self, css};
use camp_core::time;
use camp_theme::{Rgba, color, font};
use camp_ui::{
    button::{Button, Size, Variant},
    card::{Plank, card},
    controls::spinner,
    icon::{Icon, icon},
    pill::{course_mark, option_chip, rail_stat},
    shell::{Route, page},
    text::eyebrow,
};
use gpui::{Context, Div, div, prelude::*};

impl CampApp {
    /// The course "Continue" opens: the last one you were in, else the most
    /// recently updated.
    fn continue_course(&self) -> Option<&camp_core::store::CourseSummary> {
        self.last_course
            .as_ref()
            .and_then(|id| self.courses.iter().find(|c| &c.id == id))
            .or_else(|| self.courses.iter().max_by(|a, b| a.updated_at.cmp(&b.updated_at)))
    }

    fn continue_card(&self, cx: &Context<Self>) -> Option<Div> {
        let summary = self.continue_course()?;
        let engine = self.engine.as_ref()?;
        let course = engine.course(&summary.id).ok()?;
        let view = camp_core::course_progress(&course, &self.progress, time::now());
        let accent = Rgba::from_hex(&summary.color).unwrap_or(color::ACCENT);
        let next = view
            .next_lesson_id
            .as_ref()
            .and_then(|id| view.nodes.iter().find(|n| &n.lesson_id == id))
            .map(|n| n.title.clone());
        let id = summary.id.clone();
        Some(
            card()
                .flex()
                .items_center()
                .gap(css(14.0))
                .child(course_mark(&summary.title, accent, 44.0, 9.0, 20.0))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_left()
                        .child(eyebrow("Continue"))
                        .child(
                            div()
                                .font_family(font::DISPLAY)
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_size(css(17.0))
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .text_ellipsis()
                                .child(summary.title.clone()),
                        )
                        .child(
                            div()
                                .text_size(css(13.0))
                                .text_color(style::color(color::INK_FAINT))
                                .child(match next {
                                    Some(t) => format!("Next: {t} · {}%", view.percent),
                                    None => format!("{} of {} lessons written", summary.authored_count, summary.lesson_count),
                                }),
                        ),
                )
                .child(
                    Button::new("home-continue", "Continue")
                        .variant(Variant::Primary)
                        .accent(accent)
                        .on_click(cx.listener(move |this, _, w, cx| this.dispatch(Action::Open(id.clone()), w, cx))),
                ),
        )
    }

    fn home_composer(&self, cx: &Context<Self>) -> Div {
        let toggle = |id: &'static str, label: &'static str, on: bool, action: Action| {
            option_chip(label, on, false)
                .id(id)
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, w, cx| this.dispatch(action.clone(), w, cx)))
        };
        let send = if self.busy {
            Button::new("home-stop", "■")
                .variant(Variant::Primary)
                .size(Size::RoundSm)
                .on_click(cx.listener(|this, _, w, cx| this.dispatch(Action::StopChat, w, cx)))
        } else {
            Button::new("home-send", "↑")
                .variant(Variant::Primary)
                .size(Size::RoundSm)
                .disabled(self.field("chat", cx).trim().is_empty())
                .on_click(cx.listener(|this, _, w, cx| this.dispatch(Action::Chat, w, cx)))
        };
        Plank::default()
            .el()
            .w_full()
            .max_w(css(640.0))
            .pt(css(14.0))
            .px(css(16.0))
            .pb(css(18.0))
            .child(div().text_size(css(15.0)).child(self.fields["chat"].clone()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(css(8.0))
                    .mt(css(10.0))
                    .child(toggle(
                        "home-mic",
                        if self.listening { "Listening" } else { "Microphone" },
                        self.listening,
                        Action::Voice,
                    ))
                    .child(toggle("home-speak", "Read aloud", false, Action::Speak))
                    .child(div().flex_1())
                    .child(send),
            )
    }

    pub fn home(&self, cx: &Context<Self>) -> Div {
        let started = !self.messages.is_empty();
        let mut column = div().flex().flex_col().items_center().w_full();
        if !started {
            let p = &self.progress;
            column = column
                .justify_center()
                .min_h(css(520.0))
                .text_center()
                .child(eyebrow("Summer Camp"))
                .child(
                    div()
                        .font_family(font::DISPLAY)
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_size(css(26.0))
                        .mt(css(4.0))
                        .mb(css(8.0))
                        .line_height(gpui::relative(1.18))
                        .child("What are we learning today?"),
                )
                .child(
                    div()
                        .text_color(style::color(color::INK_SOFT))
                        .mb(css(24.0))
                        .child("Ask anything. Your tutor can explain, quiz you, or help you plan a course."),
                )
                .child(
                    div()
                        .w_full()
                        .max_w(css(640.0))
                        .flex()
                        .flex_col()
                        .gap(css(12.0))
                        .mb(css(22.0))
                        .children(self.continue_card(cx))
                        .child(
                            div()
                                .flex()
                                .gap(css(10.0))
                                .child(rail_stat(
                                    Icon::Flame,
                                    p.streak.current.to_string(),
                                    "streak",
                                    if p.streak.current > 0 { color::FLAME } else { color::INK_FAINT },
                                ))
                                .child(rail_stat(Icon::Bolt, p.xp.to_string(), "total XP", color::GOLD))
                                .child(rail_stat(Icon::Heart, p.hearts.to_string(), "hearts", color::FLAME)),
                        ),
                );
        } else {
            let mut feed = div()
                .id("home-feed")
                .w_full()
                .max_w(css(640.0))
                .flex()
                .flex_col()
                .gap(css(14.0))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .justify_end()
                .pt(css(4.0))
                .px(css(16.0))
                .pb(css(12.0))
                .children(self.messages.iter().map(|(role, text)| chat_bubble(role != "You", text)));
            if !self.live_reply.is_empty() && self.busy && !self.reply_to_lesson {
                feed = feed.child(crate::build::chat_bubble(true, &self.live_reply));
            } else if self.busy && !self.reply_to_lesson {
                feed = feed.child(
                    div().flex().justify_start().child(
                        Plank::default()
                            .depth(camp_ui::card::Depth::Sm)
                            .el()
                            .flex()
                            .items_center()
                            .gap(css(10.0))
                            .py(css(11.0))
                            .px(css(15.0))
                            .text_size(css(14.5))
                            .text_color(style::color(color::INK_FAINT))
                            .child(spinner("home-thinking", 16.0))
                            .child("Thinking…"),
                    ),
                );
            }
            column = column.flex_1().min_h_0().justify_end().child(feed);
        }
        column = column.child(self.home_composer(cx)).child(
            div()
                .flex()
                .justify_center()
                .gap(css(18.0))
                .mt(css(14.0))
                .text_size(css(12.5))
                .text_color(style::color(color::INK_FAINT))
                .child(
                    div()
                        .id("home-create")
                        .flex()
                        .items_center()
                        .gap(css(6.0))
                        .cursor_pointer()
                        .hover(|s| s.text_color(style::color(color::INK)))
                        .on_click(cx.listener(|this, _, w, cx| this.dispatch(Action::Nav(Route::Build), w, cx)))
                        .child(icon(Icon::Sparkle, 13.0))
                        .child("Build a course"),
                )
                .child(
                    div()
                        .id("home-widget")
                        .flex()
                        .items_center()
                        .gap(css(6.0))
                        .cursor_pointer()
                        .hover(|s| s.text_color(style::color(color::INK)))
                        .on_click(cx.listener(|this, _, w, cx| this.dispatch(Action::OpenWidget, w, cx)))
                        .child(icon(Icon::Path, 13.0))
                        .child("Open a widget file"),
                ),
        );
        let page = page(Some(900.0), false);
        if started {
            page.h_full().pb(css(20.0)).overflow_hidden().child(column)
        } else {
            page.child(column)
        }
    }
}
