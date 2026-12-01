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
    time::local_format(time::from_millis(time::millis(iso)), "%b %-d, %Y")
}

fn key(s: String) -> gpui::ElementId {
    gpui::ElementId::Name(s.into())
}

/// Room for a trailing space: a word that fits but whose following space
/// doesn't makes GPUI's wrapper emit an empty line. It comes out of the
/// cell's right padding, so columns keep the widths Chromium gives them.
const SPACE_SLACK: f32 = 5.0;

/// `table.data td` / `th`: 13px by 16px cells, at a width the table's
/// automatic layout chose.
fn cell(width: f32) -> Div {
    // A column, so a text child gets the cell's width and wraps inside it.
    div()
        .py(css(13.0))
        .pl(css(16.0))
        .pr(css(16.0 - SPACE_SLACK))
        .flex()
        .flex_col()
        .justify_center()
        .items_start()
        .min_w_0()
        .w(gpui::px(width))
        .flex_none()
}

/// Text to measure for one cell: (text, font family, CSS size, bold, tracking em, uppercase).
type Measure<'a> = (&'a str, &'static str, f32, bool, f32);

/// The width of `text`, in device pixels.
fn text_width(cx: &gpui::App, (text, family, size, bold, tracking): Measure) -> f32 {
    let mut f = gpui::font(family);
    if bold {
        f.weight = gpui::FontWeight::SEMIBOLD;
    }
    let ts = cx.text_system();
    let id = ts.resolve_font(&f);
    let px = css(size);
    let mut w = 0.0;
    for ch in text.chars() {
        w += ts.advance(id, px, ch).map(|s| f32::from(s.width)).unwrap_or(f32::from(px) * 0.55);
        w += f32::from(px) * tracking;
    }
    w
}

/// CSS's automatic table layout, simplified: each column ranges from its
/// longest word to its full content. If everything fits at full width, the
/// spare room is shared in proportion; if not, columns shrink toward their
/// minimum in proportion; below that the table overflows and is clipped.
fn auto_columns(min: &[f32], max: &[f32], available: f32) -> Vec<f32> {
    let (smin, smax): (f32, f32) = (min.iter().sum(), max.iter().sum());
    if smax <= available {
        let extra = available - smax;
        max.iter().map(|m| m + extra * m / smax.max(1.0)).collect()
    } else if smin <= available {
        let t = (available - smin) / (smax - smin).max(1.0);
        min.iter().zip(max).map(|(a, b)| a + (b - a) * t).collect()
    } else {
        min.to_vec()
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
        let headers = ["Name", "Status", "Done lessons", "Total lessons", "Created", "Actions"];
        let pad = f32::from(css(32.0));
        let mono = |t: &str, size: f32, track: f32| -> (String, &'static str, f32, bool, f32) {
            (t.to_uppercase(), font::MONO, size, false, track)
        };
        // (column, narrowest, widest) for every cell, header included.
        let measure = |m: (String, &'static str, f32, bool, f32), wraps: bool| -> (f32, f32) {
            let full = text_width(cx, (&m.0, m.1, m.2, m.3, m.4)) + pad;
            let word = if wraps {
                m.0.split_whitespace()
                    .map(|w| text_width(cx, (w, m.1, m.2, m.3, m.4)))
                    .fold(0.0, f32::max)
                    + pad
            } else {
                full
            };
            (word, full)
        };
        let mut cells: Vec<(usize, f32, f32)> = Vec::new();
        for (i, h) in headers.iter().enumerate() {
            let (a, b) = measure(mono(h, 11.0, 0.06), false);
            cells.push((i, a, b));
        }
        for c in &self.courses {
            let due = self.progress.cards.values().filter(|x| x.course_id == c.id && x.is_due(now)).count();
            // The title is a `<button>`, which keeps the UA's 6px side padding.
            let (a, b) = measure((c.title.clone(), font::BODY, 13.5, true, 0.0), true);
            let button = f32::from(css(12.0));
            cells.push((0, a + button, b + button));
            // The status pill: 10.5px mono plus 10px padding each side, no
            // border. It wraps between words, like the web pill.
            let pill = mono(status_label(c.status), 10.5, 0.04);
            let chrome = f32::from(css(20.0)) + pad;
            let full = text_width(cx, (&pill.0, pill.1, pill.2, pill.3, pill.4)) + chrome;
            let word = pill
                .0
                .split_whitespace()
                .map(|w| text_width(cx, (w, pill.1, pill.2, pill.3, pill.4)))
                .fold(0.0, f32::max)
                + chrome;
            cells.push((1, word, full));
            let (a, b) = measure((c.authored_count.to_string(), font::BODY, 13.5, false, 0.0), false);
            cells.push((2, a, b));
            let (a, b) = measure((c.lesson_count.to_string(), font::BODY, 13.5, false, 0.0), false);
            cells.push((3, a, b));
            // Chromium's date never breaks inside "Nov 29,", only after the comma.
            let date = short_date(&c.created_at);
            let (_, b) = measure((date.clone(), font::BODY, 13.5, false, 0.0), false);
            let a = date
                .split_inclusive(", ")
                .map(|w| text_width(cx, (w.trim_end(), font::BODY, 13.5, false, 0.0)))
                .fold(0.0, f32::max)
                + pad;
            cells.push((4, a, b));
            // Actions never wrap: Open, Review, the kebab and two 6px gaps.
            let label = |t: &str| text_width(cx, (&t.to_uppercase(), font::MONO, 11.0, true, 0.06)) + f32::from(css(28.0));
            let review = if due > 0 { format!("Review ({due})") } else { "No reviews".into() };
            let w = label("Open") + label(&review) + f32::from(css(38.0 + 12.0)) + pad;
            cells.push((5, w, w));
        }
        let mut min = vec![0f32; 6];
        let mut max = vec![0f32; 6];
        for (col, a, b) in cells {
            min[col] = min[col].max(a);
            max[col] = max[col].max(b);
        }
        // The page column: the window minus the sidebar and the page's
        // gutters, at most 1100px, minus the plank's 2px borders.
        let sidebar = f32::from(style::len(camp_theme::layout::SIDEBAR));
        let gutter = f32::from(style::len(camp_theme::layout::GUTTER));
        let available = (f32::from(self.viewport.width) - sidebar - 2.0 * gutter)
            .min(f32::from(css(1100.0)) - 2.0 * gutter)
            - f32::from(css(4.0));
        let widths = auto_columns(&min, &max, available);
        let header = div()
            .flex()
            .border_b(camp_ui::style::bw(1.5))
            .border_color(style::color(color::BORDER))
            .font_family(font::MONO)
            .text_size(css(11.0))
            .text_color(style::color(color::INK_FAINT))
            .children(
                headers
                    .into_iter()
                    .enumerate()
                    .map(|(i, h)| {
                        cell(widths[i])
                            .whitespace_nowrap()
                            .when(i == 5, |c| c.items_end().pr(css(16.0)))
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
            self.library_row(course, running.contains(&course.id), due, n + 1 == count, &widths, cx)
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
        widths: &[f32],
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
                r.border_b(camp_ui::style::bw(1.0))
                    .border_color(style::color(color::BORDER_SOFT))
            })
            .hover(|s| s.bg(style::color(color::PAPER)))
            .child(
                cell(widths[0]).child(
                    div()
                        .w_full()
                        .id(key(format!("title-{id}")))
                        .py(css(1.0))
                        .px(css(6.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .cursor_pointer()
                        .on_click(open())
                        .child(course.title.clone()),
                ),
            )
            .child(cell(widths[1]).child(status_pill(status, text)))
            .child(cell(widths[2]).child(course.authored_count.to_string()))
            .child(cell(widths[3]).child(course.lesson_count.to_string()))
            .child(cell(widths[4]).child(faint(short_date(&course.created_at)).w_full()))
            .child(
                cell(widths[5]).items_end().pr(css(16.0)).child(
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
