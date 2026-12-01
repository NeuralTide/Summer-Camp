//! Session results, ported from `packages/ui/src/screens/ResultsScreen.tsx`.

use crate::app::{Action, CampApp};
use crate::style::{self, css};
use camp_core::SessionKind;
use camp_theme::{Rgba, color, font};
use camp_ui::{
    button::{Button, Size, Variant},
    card::{card, notice},
    icon::{Icon, icon},
    pill::tile_stat,
    text::eyebrow,
};
use gpui::{Context, Div, Timer, div, prelude::*};
use std::time::{Duration, Instant};

/// How long the confetti falls after a passed lesson.
const CONFETTI: Duration = Duration::from_millis((camp_ui::confetti::DURATION * 1000.0) as u64);

impl CampApp {
    /// Start the confetti clock and redraw every frame until it runs out.
    pub fn celebrate(&mut self, cx: &mut Context<Self>) {
        self.confetti_at = Some(Instant::now());
        cx.spawn(async move |this, cx| {
            loop {
                Timer::after(Duration::from_millis(16)).await;
                let live = this
                    .update(cx, |this, cx| {
                        cx.notify();
                        this.confetti_at.is_some_and(|t| t.elapsed() < CONFETTI)
                    })
                    .unwrap_or(false);
                if !live {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn results_screen(&self, cx: &Context<Self>) -> Div {
        let Some(r) = &self.completion else {
            return div();
        };
        let quiz = r.kind == SessionKind::Quiz;
        let accent = self
            .playing
            .as_ref()
            .and_then(|p| Rgba::from_hex(&p.session.course_color))
            .unwrap_or(color::ACCENT);
        let heading = if quiz {
            if r.passed { "Quiz complete" } else { "Keep building" }
        } else if !r.passed {
            "Lesson incomplete"
        } else if r.perfect {
            "Perfect lesson!"
        } else if r.crown_earned {
            "Lesson complete!"
        } else {
            "Nice review!"
        };
        let sub = if quiz {
            let gaps = match r.dont_know_count {
                0 => String::new(),
                1 => " · 1 knowledge gap".into(),
                n => format!(" · {n} knowledge gaps"),
            };
            format!("{} of {} correct on the first try{gaps}.", r.correct_count, r.total)
        } else if !r.passed {
            format!("You got {} of {} first try. Give it another go.", r.correct_count, r.total)
        } else if r.perfect {
            "Every answer right on the first try.".into()
        } else {
            format!("{} of {} correct on the first try.", r.correct_count, r.total)
        };
        let emoji = if quiz {
            "🧠"
        } else if !r.passed {
            "💪"
        } else if r.perfect {
            "🏆"
        } else {
            "🎉"
        };

        let mut tiles = div().flex().gap(css(11.0)).my(css(26.0));
        if !quiz {
            tiles = tiles.child(tile_stat(Some(Icon::Bolt), "XP", format!("+{}", r.xp_awarded), Some(color::GOLD)).flex_1());
        }
        tiles = tiles.child(tile_stat(None, "Score", format!("{}%", (r.score * 100.0).round()), Some(accent)).flex_1());
        if !quiz {
            tiles = tiles.child(
                tile_stat(Some(Icon::Flame), "Streak", self.progress.streak.current.to_string(), Some(color::FLAME)).flex_1(),
            );
        }

        let mut inner = div()
            .w_full()
            .max_w(css(440.0))
            .flex()
            .flex_col()
            .items_center()
            .text_center()
            .child(div().text_size(css(60.0)).child(emoji))
            .child(
                div()
                    .font_family(font::DISPLAY)
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_size(css(30.0))
                    .mt(css(18.0))
                    .mb(css(8.0))
                    .line_height(gpui::relative(1.18))
                    .child(heading),
            )
            .child(div().text_color(style::color(color::INK_SOFT)).child(sub))
            .child(tiles.w_full());
        if quiz && !r.weak_tags.is_empty() {
            inner = inner.child(
                notice(true)
                    .w_full()
                    .mb(css(16.0))
                    .child(camp_ui::markdown::inline(
                        &format!("**Review next:** {}", r.weak_tags.join(", ")),
                        color::ACCENT_TEXT,
                    )),
            );
        }
        if quiz && !r.reflection_notes.is_empty() {
            inner = inner.child(
                card()
                    .w_full()
                    .text_left()
                    .mb(css(20.0))
                    .child(eyebrow("Your reasoning notes").mb(css(8.0)))
                    .children(r.reflection_notes.iter().enumerate().map(|(i, n)| {
                        div()
                            .mt(css(if i > 0 { 6.0 } else { 0.0 }))
                            .text_size(css(13.0))
                            .text_color(style::color(color::INK_FAINT))
                            .child(n.clone())
                    })),
            );
        }
        if r.crown_earned {
            inner = inner.child(
                notice(true)
                    .w_full()
                    .justify_center()
                    .mb(css(20.0))
                    .child(icon(Icon::Star, 18.0))
                    .child("Crown earned — the next lesson just unlocked."),
            );
        }
        let back = self.last_course.clone();
        inner = inner.child(
            Button::new("results-continue", "Continue")
                .variant(Variant::Primary)
                .size(Size::Lg)
                .accent(accent)
                .on_click(cx.listener(move |this, _, w, cx| match &back {
                    Some(id) => this.dispatch(Action::Open(id.clone()), w, cx),
                    None => this.dispatch(Action::Nav(camp_ui::shell::Route::Library), w, cx),
                })),
        );

        let mut screen = div()
            .id("results")
            .relative()
            .size_full()
            .overflow_y_scroll()
            .flex()
            .items_center()
            .justify_center()
            .py(css(30.0))
            .px(css(22.0))
            .bg(style::color(color::PAPER))
            .child(inner);
        if let Some(at) = self.confetti_at.filter(|t| t.elapsed() < CONFETTI)
            && r.passed
            && !quiz
        {
            screen = screen.child(camp_ui::confetti::burst(
                at.elapsed().as_secs_f32(),
                &[accent, color::GOLD, color::CORRECT, color::PAPER],
            ));
        }
        div().size_full().child(screen)
    }
}
