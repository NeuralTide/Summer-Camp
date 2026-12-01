//! The learner profile, ported from `packages/ui/src/screens/ProfileScreen.tsx`,
//! plus a native card for the knowledge graph's weakest concepts.

use crate::app::{Action, CampApp};
use crate::style::{self, css};
use camp_core::time;
use camp_theme::{Rgba, color, font, radius};
use camp_ui::{
    card::{Plank, card, empty},
    controls::Meter,
    icon::{Icon, icon},
    pill::course_mark,
    shell::page,
    text::{Tracked, eyebrow},
};
use gpui::{Context, Div, SharedString, div, prelude::*};

/// `.list-row`: icon tile, label, bold figure.
fn list_row(which: Icon, label: &str, value: impl Into<SharedString>, last: bool) -> Div {
    div()
        .flex()
        .items_center()
        .gap(css(12.0))
        .py(css(13.0))
        .px(css(4.0))
        .text_size(css(14.0))
        .when(!last, |r| {
            r.border_b(camp_ui::style::bw(1.0))
                .border_color(style::color(color::BORDER_SOFT))
        })
        .child(
            div()
                .size(css(30.0))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(style::len(radius::SM))
                .bg(style::color(color::LOCKED))
                .child(icon(which, 15.0)),
        )
        .child(div().flex_1().child(label.to_owned()))
        .child(div().font_weight(gpui::FontWeight::BOLD).child(value.into()))
}

/// `.stat-line__item`.
fn stat(value: u32, label: &str) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .child(
            div()
                .font_family(font::DISPLAY)
                .font_weight(gpui::FontWeight::BOLD)
                .text_size(css(18.0))
                .child(value.to_string()),
        )
        .child(
            div()
                .font_family(font::MONO)
                .text_size(css(11.5))
                .text_color(style::color(color::INK_FAINT))
                .child(Tracked::upper(label.to_owned(), 0.04)),
        )
}

impl CampApp {
    pub fn profile(&self, cx: &Context<Self>) -> Div {
        let p = &self.progress;
        let lessons_done = p.lessons.values().filter(|l| l.completions > 0).count() as u32;
        let crowns: u32 = p.lessons.values().map(|l| l.crowns).sum();
        let in_progress: Vec<_> = self
            .courses
            .iter()
            .filter(|c| p.courses.contains_key(&c.id))
            .collect();
        let today_xp = p.daily_xp.get(&time::day_key(time::now())).copied().unwrap_or(0);

        let head = card()
            .px(css(22.0))
            .py(css(30.0))
            .flex()
            .flex_col()
            .items_center()
            .child(
                div()
                    .size(css(56.0))
                    .mb(css(12.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(style::color(color::ACCENT_SOFT))
                    .border(camp_ui::style::bw(1.5))
                    .border_color(style::color(color::BORDER))
                    .font_family(font::DISPLAY)
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_size(css(20.0))
                    .text_color(style::color(color::ACCENT_TEXT))
                    .child("M"),
            )
            .child(
                div()
                    .font_family(font::DISPLAY)
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_size(css(19.0))
                    .line_height(gpui::relative(1.18))
                    .child("Your learning"),
            )
            .child(
                div()
                    .flex()
                    .justify_center()
                    .gap(css(20.0))
                    .mt(css(14.0))
                    .child(stat(p.streak.current, "Day streak"))
                    .child(stat(p.xp, "Total XP"))
                    .child(stat(lessons_done, "Lessons done"))
                    .child(stat(crowns, "Crowns")),
            );

        let goal = card()
            .child(eyebrow("Today's goal").mb(css(12.0)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(css(12.0))
                    .child(Meter::new("goal-meter", today_xp as f32, p.daily_goal_xp as f32))
                    .child(
                        div()
                            .flex_none()
                            .text_size(css(13.0))
                            .text_color(style::color(color::INK_FAINT))
                            .child(format!("{today_xp} / {} XP", p.daily_goal_xp)),
                    ),
            );

        let totals = card()
            .child(eyebrow("Progress").mb(css(6.0)))
            .child(list_row(Icon::Flame, "Longest streak", format!("{} days", p.streak.longest), false))
            .child(list_row(Icon::Bolt, "Total XP earned", p.xp.to_string(), false))
            .child(list_row(Icon::Trophy, "Courses in progress", in_progress.len().to_string(), true));

        let mut stack = div()
            .flex()
            .flex_col()
            .gap(css(16.0))
            .mt(css(16.0))
            .child(goal)
            .child(totals);

        if !in_progress.is_empty() {
            // `.learning-grid` is `repeat(auto-fill, minmax(200px, 1fr))`; in
            // the 576px a narrow page's card leaves, that is two columns.
            let mut grid = div().flex().flex_col().gap(css(10.0));
            for pair in in_progress.chunks(2) {
                let mut row = div().flex().gap(css(10.0));
                for c in pair {
                    let accent = Rgba::from_hex(&c.color).unwrap_or(color::ACCENT);
                    let id = c.id.clone();
                    row = row.child(
                        Plank::default()
                            .ledge_from(accent, 0.55)
                            .radius(radius::MD)
                            .el()
                            .id(gpui::ElementId::Name(format!("learning-{}", c.id).into()))
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap(css(10.0))
                            .py(css(12.0))
                            .px(css(14.0))
                            .text_size(css(13.5))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.dispatch(Action::Open(id.clone()), w, cx)
                            }))
                            .child(course_mark(&c.title, accent, 26.0, 5.0, 14.0))
                            .child(c.title.clone()),
                    );
                }
                if pair.len() == 1 {
                    row = row.child(div().flex_1());
                }
                grid = grid.child(row);
            }
            stack = stack.child(card().child(eyebrow("Learning").mb(css(12.0))).child(grid));
        }

        if let Some(engine) = &self.engine
            && let Ok(summary) = engine.graph_summary()
            && let Some(weak) = summary["weak"].as_array().filter(|w| !w.is_empty())
        {
            let count = weak.len();
            let mut concepts = card().child(eyebrow("Concepts to practise").mb(css(6.0)));
            for (i, concept) in weak.iter().enumerate() {
                concepts = concepts.child(list_row(
                    Icon::Book,
                    concept["name"].as_str().unwrap_or("Concept"),
                    format!("{:.0}%", concept["mastery"].as_f64().unwrap_or(0.0) * 100.0),
                    i + 1 == count,
                ));
            }
            stack = stack.child(concepts);
        }

        if self.courses.is_empty() {
            stack = stack.child(
                empty().child(icon(Icon::Book, 28.0)).child(
                    div()
                        .mt(css(10.0))
                        .text_color(style::color(color::INK_SOFT))
                        .child("Nothing started yet — build your first course to see progress here."),
                ),
            );
        }

        page(Some(620.0), false).child(head).child(stack)
    }
}
