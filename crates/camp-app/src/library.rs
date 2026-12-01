//! The course library, ported from `packages/ui/src/screens/LibraryScreen.tsx`.

use crate::app::{Action, CampApp};
use crate::style::{self, css};
use camp_core::{CourseStatus, store::CourseSummary, time};
use camp_theme::{color, font};
use camp_ui::{
    button::{Button, Size, TabButton, Variant},
    card::{Plank, empty, table_wrap},
    icon::Icon,
    pill::{Status, status_pill},
    pressable::Physics,
    shell::page,
    text::{Tracked, eyebrow, heading, H},
};
use gpui::{Context, Corner, Div, anchored, deferred, div, prelude::*};

/// Column widths for the course table. The web table sizes columns to their
/// content; these are its widths at the library's 1100px page.
const COLUMNS: [Option<f32>; 6] = [None, Some(150.0), Some(130.0), Some(130.0), Some(130.0), Some(290.0)];

fn status_label(status: CourseStatus) -> &'static str {
    match status {
        CourseStatus::Planning => "Planning",
        CourseStatus::Reviewing => "Awaiting review",
        CourseStatus::Authoring => "Authoring",
        CourseStatus::Ready => "Ready",
        CourseStatus::Failed => "Failed",
    }
}

fn status_kind(status: CourseStatus) -> Status {
    match status {
        CourseStatus::Planning => Status::Planning,
        CourseStatus::Reviewing => Status::Reviewing,
        CourseStatus::Authoring => Status::Authoring,
        CourseStatus::Ready => Status::Ready,
        CourseStatus::Failed => Status::Failed,
    }
}

/// `toLocaleDateString(undefined, { month: "short", day: "numeric", year: "numeric" })`.
fn short_date(iso: &str) -> String {
    time::from_millis(time::millis(iso))
        .format("%b %-d, %Y")
        .to_string()
}

fn key(s: String) -> gpui::ElementId {
    gpui::ElementId::Name(s.into())
}

/// `table.data td` / `th`: 13px by 16px cells.
fn cell(i: usize) -> Div {
    let c = div().py(css(13.0)).px(css(16.0)).flex().items_center().min_w_0();
    match COLUMNS[i] {
        Some(w) => c.w(css(w)).flex_none(),
        None => c.flex_1(),
    }
}

impl CampApp {
    pub fn library(&self, cx: &Context<Self>) -> Div {
        let new_course = Button::new("new-course", "New course")
            .variant(Variant::Primary)
            .icon(Icon::Sparkle, 14.0)
            .on_click(cx.listener(|this, _, w, cx| this.dispatch(Action::Nav(camp_ui::shell::Route::Build), w, cx)));
        let head = div()
            .flex()
            .items_end()
            .justify_between()
            .gap(css(16.0))
            .mb(css(20.0))
            .child(
                div()
                    .child(eyebrow("Summer Camp"))
                    .child(heading(H::H1, "Your courses").text_size(css(27.0)).mt(css(4.0)))
                    .child(
                        div()
                            .mt(css(6.0))
                            .text_size(css(14.0))
                            .text_color(style::color(color::INK_SOFT))
                            .child("View and manage everything you're learning."),
                    ),
            )
            .child(new_course);
        let page = page(Some(1100.0), false).child(head);
        if self.courses.is_empty() {
            return page.child(self.library_empty(cx));
        }

        let running: Vec<String> = self
            .engine
            .as_ref()
            .map(|e| e.jobs().into_iter().filter(|j| j.running).map(|j| j.course_id).collect())
            .unwrap_or_default();
        let now = time::now();
        let header = div()
            .flex()
            .border_b(css(1.5))
            .border_color(style::color(color::BORDER))
            .font_family(font::MONO)
            .text_size(css(11.0))
            .text_color(style::color(color::INK_FAINT))
            .children(
                ["Name", "Status", "Done lessons", "Total lessons", "Created", "Actions"]
                    .into_iter()
                    .enumerate()
                    .map(|(i, h)| {
                        cell(i)
                            .whitespace_nowrap()
                            .when(i == 5, |c| c.justify_end())
                            .child(Tracked::upper(h, 0.06))
                    }),
            );
        let count = self.courses.len();
        let rows = self.courses.iter().enumerate().map(|(n, course)| {
            let due = self
                .progress
                .cards
                .values()
                .filter(|c| c.course_id == course.id && c.is_due(now))
                .count();
            self.library_row(course, running.contains(&course.id), due, n + 1 == count, cx)
        });
        page.child(
            table_wrap()
                .text_size(css(13.5))
                .child(header)
                .children(rows),
        )
    }

    fn library_row(
        &self,
        course: &CourseSummary,
        building: bool,
        due: usize,
        last: bool,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        let id = course.id.clone();
        let open = || {
            let id = id.clone();
            cx.listener(move |this, _, w, cx| this.dispatch(Action::Open(id.clone()), w, cx))
        };
        let (status, text) = if building {
            (Status::Authoring, "Building…")
        } else {
            (status_kind(course.status), status_label(course.status))
        };
        let mut review = Button::new(key(format!("review-{id}")), if due > 0 { format!("Review ({due})") } else { "No reviews".into() })
            .size(Size::Sm)
            .disabled(due == 0)
            .on_click(open());
        if due > 0 {
            // Inline `background: var(--accent); color: var(--accent-text)`.
            review = review.physics(Physics {
                fill: color::ACCENT,
                hover_fill: color::ACCENT,
                text: color::ACCENT_TEXT,
                hover_text: color::ACCENT_TEXT,
                ..Variant::Default.physics(color::ACCENT)
            });
        }
        let menu_open = self.library_menu.as_deref() == Some(course.id.as_str());
        let kebab = {
            let id = id.clone();
            Button::new(key(format!("more-{id}")), "")
                .variant(Variant::Ghost)
                .size(Size::Icon)
                .icon(Icon::Kebab, 16.0)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.library_menu = if this.library_menu.as_deref() == Some(id.as_str()) {
                        None
                    } else {
                        Some(id.clone())
                    };
                    cx.notify();
                }))
        };
        let menu = menu_open.then(|| {
            let delete_id = id.clone();
            deferred(
                anchored().anchor(Corner::TopRight).child(
                    Plank::default()
                        .el()
                        .id(key(format!("menu-{id}")))
                        .occlude()
                        .mt(css(6.0))
                        .p(css(8.0))
                        .min_w(css(150.0))
                        .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                            this.library_menu = None;
                            cx.notify();
                        }))
                        .child(
                            TabButton::new(key(format!("delete-{id}")), "Delete course")
                                .icon(Icon::Trash, 14.0)
                                .text_color(color::WRONG)
                                .full_width(true)
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.library_menu = None;
                                    this.dispatch(Action::ConfirmDelete(delete_id.clone()), w, cx)
                                })),
                        ),
                ),
            )
            .with_priority(60)
        });
        let faint = |t: String| div().text_color(style::color(color::INK_FAINT)).child(t);
        div()
            .id(key(format!("row-{id}")))
            .flex()
            .when(!last, |r| {
                r.border_b(css(1.0))
                    .border_color(style::color(color::BORDER_SOFT))
            })
            .hover(|s| s.bg(style::color(color::PAPER)))
            .child(
                cell(0).child(
                    div()
                        .id(key(format!("title-{id}")))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .cursor_pointer()
                        .on_click(open())
                        .child(course.title.clone()),
                ),
            )
            .child(cell(1).child(status_pill(status, text)))
            .child(cell(2).child(course.authored_count.to_string()))
            .child(cell(3).child(course.lesson_count.to_string()))
            .child(cell(4).child(faint(short_date(&course.created_at))))
            .child(
                cell(5).justify_end().child(
                    div()
                        .flex()
                        .gap(css(6.0))
                        .items_center()
                        .justify_end()
                        .child(Button::new(key(format!("open-{id}")), "Open").size(Size::Sm).on_click(open()))
                        .child(review)
                        .child(div().relative().child(kebab).children(menu)),
                ),
            )
    }

    fn library_empty(&self, cx: &Context<Self>) -> Div {
        empty()
            .child(div().text_size(css(40.0)).mb(css(12.0)).child("🧭"))
            .child(heading(H::H2, "Nothing here yet").text_size(css(20.0)).mb(css(8.0)))
            .child(
                div()
                    .max_w(css(380.0))
                    .mb(css(22.0))
                    .text_color(style::color(color::INK_SOFT))
                    .text_center()
                    .child(
                        "Tell it any topic and an agent will research it and build you a full interactive course.",
                    ),
            )
            .child(
                Button::new("start-course", "Start a course")
                    .variant(Variant::Primary)
                    .on_click(cx.listener(|this, _, w, cx| {
                        this.dispatch(Action::Nav(camp_ui::shell::Route::Build), w, cx)
                    })),
            )
    }
}
