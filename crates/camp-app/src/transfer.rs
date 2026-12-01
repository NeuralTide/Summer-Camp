//! Import / Export, ported from `packages/ui/src/screens/TransferScreen.tsx`.

use crate::app::{Action, CampApp};
use crate::style::{self, css};
use camp_theme::color;
use camp_ui::{
    button::{Button, Size, Variant},
    card::card,
    icon::Icon,
    shell::{page, pagehead},
    text::eyebrow,
};
use gpui::{Context, Div, div, prelude::*};

/// `filename()` in TransferScreen.tsx: the course title as a slug.
pub fn export_filename(title: &str, suffix: &str) -> String {
    let mut slug = String::new();
    for c in title.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug = slug.trim_matches('-');
    format!("{}.{suffix}.json", if slug.is_empty() { suffix } else { slug })
}

impl CampApp {
    pub fn transfer(&self, cx: &Context<Self>) -> Div {
        let faint = |t: &str, size: f32| {
            div()
                .text_size(css(size))
                .text_color(style::color(color::INK_FAINT))
                .child(t.to_owned())
        };
        let import = card()
            .child(eyebrow("Import a course").mb(css(10.0)))
            .child(
                faint(
                    "Importing creates a new course. It never adds material to or replaces an existing course.",
                    13.5,
                )
                .mb(css(14.0)),
            )
            .child(
                // A row, so the button keeps its natural width as in the web app.
                div().flex().child(Button::new("import-course", "Choose course file")
                    .variant(Variant::Primary)
                    .icon(Icon::Transfer, 16.0)
                    .on_click(cx.listener(|this, _, w, cx| this.dispatch(Action::Import, w, cx)))),
            );
        let mut export = card().child(eyebrow("Export a course").mb(css(10.0)));
        if self.courses.is_empty() {
            export = export.child(faint("Create or import a course before exporting.", 15.5));
        } else {
            let mut list = div().flex().flex_col().gap(css(8.0));
            for course in &self.courses {
                let id = course.id.clone();
                list = list.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(css(12.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .child(course.title.clone()),
                                )
                                .child(faint(
                                    &format!(
                                        "{}/{} lessons written",
                                        course.authored_count, course.lesson_count
                                    ),
                                    12.5,
                                )),
                        )
                        .child(
                            Button::new(gpui::ElementId::Name(format!("export-{id}").into()), "Export")
                                .size(Size::Sm)
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.dispatch(Action::Export(id.clone()), w, cx)
                                })),
                        ),
                );
            }
            export = export.child(list);
        }
        page(Some(1100.0), false)
            .child(pagehead(
                "Portable course files",
                "Import / Export",
                Some(
                    "Move complete courses between Summer Camp installations. Learner progress and local IDs are not included."
                        .into(),
                ),
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(css(16.0))
                    .max_w(css(760.0))
                    .child(import)
                    .child(export),
            )
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn filenames_follow_the_web_app() {
        assert_eq!(super::export_filename("Chess Openings!", "course"), "chess-openings.course.json");
        assert_eq!(super::export_filename("¿?", "course"), "course.course.json");
    }
}
