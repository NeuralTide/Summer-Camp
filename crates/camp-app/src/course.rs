//! A course: its path, build status and rail. Ported from
//! `packages/ui/src/screens/CourseScreen.tsx` (and FieldPath via camp-ui).

use crate::app::{Action, Background, CampApp};
use crate::style::{self, css};
use camp_core::{Course, CourseProgressView, CourseStatus, LessonKind, SessionKind, progress::NodeState, time};
use camp_engine::{archiver::ArchiveReport, events::{BuildLogEntry, LogLevel}};
use camp_theme::{Rgba, color, font, radius};
use camp_ui::{
    button::{Button, Size, TabButton, Variant},
    card::{card, notice},
    controls::{Meter, Select, field_label, spinner},
    icon::{Icon, icon},
    markdown::{inline, markdown, markdown_compact},
    node::{FieldPath, NodeKind, PathNode, UnitPath},
    overlay::{Menu, Modal},
    pill::rail_stat,
    shell::page,
    text::eyebrow,
};
use gpui::{Context, Div, ElementId, div, prelude::*};

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum CourseTab {
    #[default]
    Path,
    About,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum QuizScope {
    Course,
    Unit,
    Lesson,
}

/// The quiz setup dialog's choices.
#[derive(Clone)]
pub struct QuizSetup {
    pub scope: QuizScope,
    pub target: Option<String>,
    pub limit: usize,
    pub adaptive: bool,
    /// Which select's menu is open: 0 scope, 1 target, 2 selection.
    pub menu: Option<u8>,
}

impl Default for QuizSetup {
    fn default() -> Self {
        Self {
            scope: QuizScope::Course,
            target: None,
            limit: 10,
            adaptive: false,
            menu: None,
        }
    }
}

/// The About tab's source archiving state for one course.
#[derive(Default)]
pub struct Archiving {
    pub course_id: String,
    pub working: bool,
    pub report: Option<ArchiveReport>,
    pub error: Option<String>,
}

/// Applies a choice from one of the quiz dialog's menus.
type Pick = Box<dyn Fn(&mut QuizSetup, usize)>;

fn key(s: String) -> ElementId {
    ElementId::Name(s.into())
}

fn faint(text: impl Into<gpui::SharedString>, size: f32) -> Div {
    div()
        .text_size(css(size))
        .text_color(style::color(color::INK_FAINT))
        .child(text.into())
}

fn units_for_path(course: &Course, view: &CourseProgressView) -> Vec<UnitPath> {
    course
        .units
        .iter()
        .map(|unit| UnitPath {
            title: unit.title.clone(),
            lesson_count: unit.lessons.len(),
            nodes: view
                .nodes
                .iter()
                .filter(|n| n.unit_id == unit.id)
                .map(|n| PathNode {
                    lesson_id: n.lesson_id.clone(),
                    title: n.title.clone(),
                    kind: match n.kind {
                        LessonKind::Concept => NodeKind::Concept,
                        LessonKind::Practice => NodeKind::Practice,
                        LessonKind::Checkpoint => NodeKind::Checkpoint,
                    },
                    state: match n.state {
                        NodeState::Locked => camp_ui::node::NodeState::Locked,
                        NodeState::Available => camp_ui::node::NodeState::Available,
                        NodeState::InProgress => camp_ui::node::NodeState::InProgress,
                        NodeState::Complete => camp_ui::node::NodeState::Complete,
                        NodeState::Mastered => camp_ui::node::NodeState::Mastered,
                    },
                    authored: n.authored,
                    crowns: n.crowns,
                    exercise_count: n.exercise_count,
                })
                .collect(),
        })
        .collect()
}

impl CampApp {
    pub fn course_screen(&self, id: &str, cx: &Context<Self>) -> Div {
        let Some(engine) = &self.engine else {
            return page(Some(900.0), false).child(notice(false).child("The data store could not be opened."));
        };
        let course = match engine.course(id) {
            Ok(c) => c,
            Err(e) => {
                return page(Some(900.0), false).child(notice(false).child(e.to_string())).child(
                    Button::new("back-to-courses", "Back to courses")
                        .on_click(cx.listener(|this, _, w, cx| {
                            this.dispatch(Action::Nav(camp_ui::shell::Route::Library), w, cx)
                        })),
                );
            }
        };
        let view = camp_core::course_progress(&course, &self.progress, time::now());
        let job = engine.jobs().into_iter().find(|j| j.course_id == id && j.running);
        let building = job.is_some();
        let authored = course.authored_lessons();
        let total = course.total_lessons();
        let unwritten = total - authored;
        // Unwritten lessons the last build did not mean to leave behind.
        let lost = course
            .last_build
            .as_ref()
            .map(|b| unwritten.saturating_sub(b.deferred as usize))
            .unwrap_or(0);
        let can_write_more = unwritten > 0
            && !building
            && !matches!(course.status, CourseStatus::Planning | CourseStatus::Reviewing);

        let level = format!("{:?}", course.level).to_lowercase();
        let tab = self.course_tab;
        let head = card()
            .flex()
            .items_center()
            .gap(css(16.0))
            .flex_wrap()
            .py(css(16.0))
            .px(css(20.0))
            .mb(css(18.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .mr_auto()
                    .min_w_0()
                    .child(
                        div()
                            .font_family(font::DISPLAY)
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_size(css(17.0))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(course.title.clone()),
                    )
                    .child(faint(format!("{level} · {authored}/{total} lessons"), 12.5)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(css(4.0))
                    .child(
                        TabButton::new("tab-path", "Path")
                            .icon(Icon::Book, 16.0)
                            .selected(tab == CourseTab::Path)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.course_tab = CourseTab::Path;
                                cx.notify();
                            })),
                    )
                    .child(
                        TabButton::new("tab-about", "About")
                            .icon(Icon::Info, 16.0)
                            .selected(tab == CourseTab::About)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.course_tab = CourseTab::About;
                                cx.notify();
                            })),
                    ),
            );

        let mut stack = div().flex().flex_col().gap(css(16.0));

        if let Some(job) = &job {
            let phase = if course.units.is_empty() {
                if course.build_config.skip_research || course.build_config.max_sources == 0 {
                    "Planning the course…"
                } else {
                    "Researching the topic…"
                }
            } else {
                "Writing lessons…"
            };
            let job_id = job.id.clone();
            stack = stack.child(
                card()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(css(14.0))
                            .mb(css(4.0))
                            .child(spinner("build-spinner", 16.0))
                            .child(
                                div()
                                    .flex_1()
                                    .child(
                                        div()
                                            .font_family(font::DISPLAY)
                                            .font_weight(gpui::FontWeight::BOLD)
                                            .child(phase),
                                    )
                                    .child(faint(
                                        if view.lessons_total > 0 {
                                            format!("{authored} of {total} lessons written")
                                        } else {
                                            "Planning the structure…".into()
                                        },
                                        13.0,
                                    )),
                            )
                            .child(
                                Button::new("cancel-build", "Cancel")
                                    .size(Size::Sm)
                                    .on_click(cx.listener(move |this, _, w, cx| {
                                        this.dispatch(Action::Cancel(job_id.clone()), w, cx)
                                    })),
                            ),
                    )
                    .child(self.build_log(id)),
            );
        }

        if course.status == CourseStatus::Failed && !building {
            stack = stack.child(notice(false).child(
                course
                    .error
                    .clone()
                    .unwrap_or_else(|| "Something went wrong while building this course.".into()),
            ));
        }

        if can_write_more {
            let text = if lost > 0 {
                let detail = course
                    .last_build
                    .as_ref()
                    .map(|b| b.detail.trim_end_matches('.').to_owned())
                    .filter(|d| !d.is_empty())
                    .map(|d| format!(" — {d}"))
                    .unwrap_or_default();
                format!(
                    "**This course didn’t finish building.** {authored} of {total} lessons were written{detail}."
                )
            } else {
                format!(
                    "{unwritten} lesson{} left to write. They’re written as you reach them — or start now.",
                    if unwritten == 1 { "" } else { "s" }
                )
            };
            let fg = if lost > 0 { Rgba::rgb(0x8a2c23) } else { color::ACCENT_TEXT };
            let id = id.to_owned();
            stack = stack.child(
                notice(lost == 0)
                    .items_center()
                    .flex_wrap()
                    .gap(css(8.0))
                    .child(div().flex_1().min_w(css(220.0)).child(inline(&text, fg)))
                    .child(
                        Button::new("write-next", "Write next lesson")
                            .size(Size::Sm)
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.dispatch(Action::Resume(id.clone(), false), w, cx)
                            })),
                    ),
            );
        }

        match tab {
            CourseTab::Path if course.status == CourseStatus::Reviewing => {
                stack = stack.child(self.outline_review(&course, cx));
            }
            CourseTab::Path if !course.units.is_empty() => {
                let course_id = id.to_owned();
                let toggle = cx.listener(|this, lesson: &String, _, cx| {
                    this.node_open = if this.node_open.as_ref() == Some(lesson) {
                        None
                    } else {
                        Some(lesson.clone())
                    };
                    cx.notify();
                });
                let start = cx.listener(move |this, lesson: &String, w, cx| {
                    this.node_open = None;
                    this.dispatch(
                        Action::Start(course_id.clone(), Some(lesson.clone()), SessionKind::Lesson),
                        w,
                        cx,
                    )
                });
                stack = stack.child(
                    FieldPath::new(units_for_path(&course, &view))
                        .current(view.next_lesson_id.clone())
                        .open(self.node_open.clone())
                        .on_toggle(move |l, w, cx| toggle(&l.to_owned(), w, cx))
                        .on_start(move |l, w, cx| start(&l.to_owned(), w, cx)),
                );
            }
            CourseTab::Path => {}
            CourseTab::About => stack = stack.child(self.about_tab(&course, cx)),
        }

        stack = stack.child(self.delete_control(&course, cx));

        let main = div().flex_1().min_w_0().max_w(css(820.0)).mx_auto().child(head).child(stack);
        let mut layout = div()
            .flex()
            .items_start()
            .gap(css(28.0))
            .child(main)
            .child(self.course_rail(&course, &view, cx));
        if let Some(setup) = &self.quiz_setup {
            layout = layout.child(self.quiz_dialog(&course, setup, cx));
        }
        page(Some(1100.0), false).child(layout)
    }

    fn build_log(&self, course_id: &str) -> impl IntoElement {
        let entries: Vec<&BuildLogEntry> = self
            .logs
            .iter()
            .filter(|(c, _)| c == course_id)
            .map(|(_, e)| e)
            .collect();
        let mut log = div()
            .id("build-log")
            .mt(css(16.0))
            .max_h(css(320.0))
            .overflow_y_scroll()
            .py(css(14.0))
            .px(css(16.0))
            .bg(style::color(Rgba::rgb(0x1d1b16)))
            .text_color(style::color(Rgba::rgb(0xdedacf)))
            .rounded(style::len(radius::MD))
            .border(css(1.5))
            .border_color(style::color(color::BORDER))
            .font_family(font::MONO)
            .text_size(css(12.0))
            .line_height(gpui::relative(1.6));
        if entries.is_empty() {
            return log.child(faint("Waiting for the agent…", 12.0));
        }
        for entry in entries.iter().rev().take(300).rev() {
            let tint = match entry.level {
                LogLevel::Tool => Rgba::rgb(0xbfd879),
                LogLevel::Warn => color::SUN,
                LogLevel::Error => Rgba::rgb(0xe88b82),
                LogLevel::Info => Rgba::rgb(0xf5f4ef),
                LogLevel::Text => Rgba::rgb(0xdedacf),
            };
            log = log.child(
                div()
                    .flex()
                    .gap(css(10.0))
                    .py(css(1.5))
                    .children(entry.worker.map(|w| {
                        div()
                            .flex_none()
                            .w(css(20.0))
                            .text_right()
                            .text_color(style::color(Rgba::rgb(0x9f9884)))
                            .child(format!("#{w}"))
                    }))
                    .child(
                        div()
                            .min_w_0()
                            .text_color(style::color(tint))
                            .child(entry.message.chars().take(1200).collect::<String>()),
                    ),
            );
        }
        log
    }

    /// While a course awaits review, the path is replaced by its outline.
    fn outline_review(&self, course: &Course, cx: &Context<Self>) -> Div {
        let mut outline = card()
            .child(eyebrow("Review the outline").mb(css(6.0)))
            .child(faint(
                "Nothing is written until you approve. Edit titles and objectives first if the plan is off.",
                13.0,
            ));
        for (u, unit) in course.units.iter().enumerate() {
            outline = outline.child(
                div()
                    .mt(css(16.0))
                    .child(
                        div()
                            .font_family(font::DISPLAY)
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(format!("Unit {} · {}", u + 1, unit.title)),
                    )
                    .children(unit.lessons.iter().map(|l| {
                        div()
                            .mt(css(6.0))
                            .pl(css(14.0))
                            .text_size(css(13.5))
                            .child(div().child(l.title.clone()))
                            .child(faint(l.objective.clone(), 12.5))
                    })),
            );
        }
        let edit = course.id.clone();
        let approve = course.id.clone();
        outline.child(
            div()
                .flex()
                .gap(css(8.0))
                .mt(css(18.0))
                .child(Button::new("edit-outline", "Edit outline").on_click(cx.listener(
                    move |this, _, w, cx| this.dispatch(Action::Outline(edit.clone()), w, cx),
                )))
                .child(
                    Button::new("approve-outline", "Approve & write first lesson")
                        .variant(Variant::Primary)
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.dispatch(Action::Resume(approve.clone(), false), w, cx)
                        })),
                ),
        )
    }

    fn about_tab(&self, course: &Course, cx: &Context<Self>) -> Div {
        let mut stack = div().flex().flex_col().gap(css(16.0)).child(
            notice(true)
                .child(icon(Icon::Info, 16.0))
                .child(div().flex_1().child(
                    "Written by an AI agent and not reviewed by a subject expert. It is confident even when it is wrong — check anything you intend to rely on.",
                )),
        );
        stack = stack.child(
            card()
                .child(eyebrow("About this course").mb(css(10.0)))
                .child(if course.description.trim().is_empty() {
                    faint("No description yet.", 15.5)
                } else {
                    markdown(&course.description)
                }),
        );
        if !course.research_notes.trim().is_empty() {
            stack = stack.child(
                card()
                    .child(eyebrow("Research notes").mb(css(10.0)))
                    .child(markdown_compact(&course.research_notes)),
            );
        }
        if !course.sources.is_empty() {
            let mut list = div().flex().flex_col().gap(css(8.0));
            for (i, s) in course.sources.iter().enumerate() {
                let title = match s.url.as_deref().filter(|u| !u.is_empty()) {
                    Some(url) => {
                        let url = url.to_owned();
                        div()
                            .id(("source", i))
                            .text_color(style::color(color::ACCENT_TEXT))
                            .underline()
                            .cursor_pointer()
                            .on_click(move |_, _, cx| cx.open_url(&url))
                            .child(s.title.clone())
                            .into_any_element()
                    }
                    None => div()
                        .font_weight(gpui::FontWeight::BOLD)
                        .child(s.title.clone())
                        .into_any_element(),
                };
                list = list.child(
                    div()
                        .text_size(css(13.5))
                        .child(title)
                        .children(s.note.clone().map(|n| faint(n, 13.5))),
                );
            }
            let sources_id = course.id.clone();
            stack = stack.child(
                card()
                    .child(eyebrow("Sources").mb(css(10.0)))
                    .child(list)
                    .child(self.archive_row(course, cx))
                    .child(
                        div().mt(css(12.0)).child(
                            Button::new("inspect-sources", "Inspect sources and claims")
                                .size(Size::Sm)
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.dispatch(Action::Sources(sources_id.clone()), w, cx)
                                })),
                        ),
                    ),
            );
        }
        stack.child(self.portable_card(course, cx))
    }

    fn archive_row(&self, course: &Course, cx: &Context<Self>) -> Div {
        let state = self.archiving.as_ref().filter(|a| a.course_id == course.id);
        let archived = state
            .and_then(|a| a.report.as_ref().map(|r| r.archived))
            .unwrap_or_else(|| self.engine.as_ref().map(|e| e.archived_count(&course.id)).unwrap_or(0));
        let working = state.is_some_and(|a| a.working);
        let count = course.sources.len();
        let id = course.id.clone();
        let mut row = div()
            .mt(css(14.0))
            .pt(css(14.0))
            .border_t(css(1.0))
            .border_color(style::color(color::CREAM_DEEPER))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(css(10.0))
                    .flex_wrap()
                    .child(
                        faint(
                            if archived > 0 {
                                format!("{archived} of {count} sources archived — lesson paragraphs from these can be checked against them.")
                            } else {
                                "Keep a copy of these pages so lesson text can be traced back to them. Costs no model usage.".into()
                            },
                            12.5,
                        )
                        .flex_1()
                        .min_w(css(200.0)),
                    )
                    .child(
                        Button::new(
                            "archive-sources",
                            if working {
                                "Fetching…"
                            } else if archived > 0 {
                                "Re-check"
                            } else {
                                "Archive sources"
                            },
                        )
                        .size(Size::Sm)
                        .disabled(working)
                        .on_click(cx.listener(move |this, _, _, cx| this.archive_sources(id.clone(), cx))),
                    ),
            );
        if let Some(state) = state {
            if let Some(error) = &state.error {
                row = row.child(
                    div()
                        .mt(css(8.0))
                        .text_size(css(12.5))
                        .text_color(style::color(color::WRONG))
                        .child(error.clone()),
                );
            }
            if let Some(report) = state.report.as_ref().filter(|r| !r.failed.is_empty()) {
                let list = report
                    .failed
                    .iter()
                    .map(|(t, why)| format!("{t} ({why})"))
                    .collect::<Vec<_>>()
                    .join("; ");
                row = row.child(
                    faint(format!("{} couldn’t be fetched: {list}", report.failed.len()), 12.0)
                        .mt(css(8.0))
                        .line_height(gpui::relative(1.6)),
                );
            }
        }
        row
    }

    pub fn archive_sources(&mut self, course_id: String, cx: &mut Context<Self>) {
        let Some(engine) = self.engine.clone() else {
            return;
        };
        self.archiving = Some(crate::course::Archiving {
            course_id: course_id.clone(),
            working: true,
            report: None,
            error: None,
        });
        let tx = self.tx.clone();
        self.runtime.spawn(async move {
            let result = engine.archive_sources(&course_id).await.map_err(|e| e.to_string());
            let _ = tx.send(Background::Archived(course_id, result));
        });
        cx.notify();
    }

    /// Native addition: course and per-lesson portable files.
    fn portable_card(&self, course: &Course, cx: &Context<Self>) -> Div {
        let export = course.id.clone();
        let mut card = card()
            .child(eyebrow("Portable files").mb(css(10.0)))
            .child(
                faint(
                    "Export this course, or a single lesson, as a file another Summer Camp can import. Imports never overwrite anything.",
                    13.0,
                )
                .mb(css(12.0)),
            )
            .child(
                Button::new("export-course", "Export course")
                    .size(Size::Sm)
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.dispatch(Action::Export(export.clone()), w, cx)
                    })),
            );
        for unit in &course.units {
            let (cid, uid) = (course.id.clone(), unit.id.clone());
            let mut rows = div().flex().flex_col().gap(css(6.0)).mt(css(14.0)).child(
                div()
                    .flex()
                    .items_center()
                    .gap(css(10.0))
                    .child(div().flex_1().font_weight(gpui::FontWeight::SEMIBOLD).text_size(css(13.5)).child(unit.title.clone()))
                    .child(
                        Button::new(key(format!("import-lesson-{}", unit.id)), "Import lesson")
                            .size(Size::Sm)
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.dispatch(Action::ImportLesson(cid.clone(), uid.clone()), w, cx)
                            })),
                    ),
            );
            for lesson in unit.lessons.iter().filter(|l| l.authored) {
                let (cid, lid) = (course.id.clone(), lesson.id.clone());
                rows = rows.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(css(10.0))
                        .pl(css(14.0))
                        .child(faint(lesson.title.clone(), 13.0).flex_1())
                        .child(
                            Button::new(key(format!("export-lesson-{}", lesson.id)), "Export")
                                .size(Size::Sm)
                                .variant(Variant::Flat)
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.dispatch(Action::ExportLesson(cid.clone(), lid.clone()), w, cx)
                                })),
                        ),
                );
            }
            card = card.child(rows);
        }
        card
    }

    fn delete_control(&self, course: &Course, cx: &Context<Self>) -> Div {
        let row = div().flex().justify_center().pt(css(10.0)).pb(css(20.0));
        let id = course.id.clone();
        if self.confirm_delete.as_deref() == Some(course.id.as_str()) {
            return row.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(css(10.0))
                    .child(faint(format!("Delete “{}” and all progress on it?", course.title), 13.0))
                    .child(
                        div()
                            .flex()
                            .gap(css(8.0))
                            .child(Button::new("cancel-delete", "Cancel").size(Size::Sm).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.confirm_delete = None;
                                    cx.notify();
                                }),
                            ))
                            .child(
                                Button::new("confirm-delete", "Delete")
                                    .size(Size::Sm)
                                    .variant(Variant::Wrong)
                                    .on_click(cx.listener(move |this, _, w, cx| {
                                        this.dispatch(Action::ConfirmDelete(id.clone()), w, cx)
                                    })),
                            ),
                    ),
            );
        }
        row.child(
            div()
                .id("delete-course")
                .flex()
                .items_center()
                .gap(css(6.0))
                .text_size(css(12.5))
                .text_color(style::color(color::INK_FAINT))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, w, cx| this.dispatch(Action::Delete(id.clone()), w, cx)))
                .child(icon(Icon::Trash, 14.0))
                .child("Delete course"),
        )
    }

    fn course_rail(&self, course: &Course, view: &CourseProgressView, cx: &Context<Self>) -> Div {
        let p = &self.progress;
        let today_xp = p.daily_xp.get(&time::day_key(time::now())).copied().unwrap_or(0);
        let planning = course.status == CourseStatus::Planning;
        let rail_card = || card().p(css(18.0));
        let mut rail = div().flex().flex_col().gap(css(16.0)).w(css(300.0)).flex_none().child(
            rail_card()
                .child(eyebrow("Today").mb(css(12.0)))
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
                        .child(rail_stat(Icon::Bolt, p.xp.to_string(), "total XP", color::GOLD)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(css(10.0))
                        .mt(css(14.0))
                        .child(Meter::new("rail-goal", today_xp as f32, p.daily_goal_xp as f32))
                        .child(faint(format!("{today_xp}/{}", p.daily_goal_xp), 12.0).flex_none()),
                ),
        );
        if view.crowns_possible > 0 {
            rail = rail.child(
                rail_card()
                    .child(eyebrow("Mastery").mb(css(12.0)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(css(10.0))
                            .child(Meter::new("rail-mastery", view.percent as f32, 100.0).color(color::GOLD))
                            .child(faint(format!("{}%", view.percent), 12.0).flex_none()),
                    )
                    .child(
                        faint("", 12.0)
                            .mt(css(8.0))
                            .flex()
                            .items_center()
                            .gap(css(5.0))
                            .child(icon(Icon::Trophy, 13.0))
                            .child(format!("{} / {} crowns", view.crowns_earned, view.crowns_possible)),
                    ),
            );
        }
        if !planning && view.due_count > 0 {
            let id = course.id.clone();
            rail = rail.child(
                rail_card()
                    .child(eyebrow("Practice due").mb(css(10.0)))
                    .child(
                        faint(
                            format!(
                                "{} lesson{} ready for review.",
                                view.due_count,
                                if view.due_count == 1 { "" } else { "s" }
                            ),
                            13.0,
                        )
                        .mb(css(12.0)),
                    )
                    .child(
                        Button::new("practice-now", "Practice now")
                            .variant(Variant::Primary)
                            .size(Size::Sm)
                            .icon(Icon::Dumbbell, 15.0)
                            .full_width(true)
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.dispatch(Action::Start(id.clone(), None, SessionKind::Practice), w, cx)
                            })),
                    ),
            );
        }
        if !planning && course.authored_lessons() > 0 {
            rail = rail.child(
                rail_card()
                    .child(eyebrow("Quiz").mb(css(10.0)))
                    .child(
                        faint("Test a lesson, unit, or the whole course. No hearts or crowns.", 13.0)
                            .mb(css(12.0)),
                    )
                    .child(
                        Button::new("quiz-me", "Quiz me")
                            .variant(Variant::Primary)
                            .size(Size::Sm)
                            .icon(Icon::Trophy, 15.0)
                            .full_width(true)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.quiz_setup = Some(QuizSetup::default());
                                cx.notify();
                            })),
                    ),
            );
        }
        rail
    }

    fn quiz_dialog(&self, course: &Course, setup: &QuizSetup, cx: &Context<Self>) -> Modal {
        let units: Vec<_> = course
            .units
            .iter()
            .filter(|u| u.lessons.iter().any(|l| l.authored))
            .collect();
        let targets: Vec<(String, String)> = match setup.scope {
            QuizScope::Course => vec![],
            QuizScope::Unit => units.iter().map(|u| (u.id.clone(), u.title.clone())).collect(),
            QuizScope::Lesson => units
                .iter()
                .flat_map(|u| {
                    u.lessons
                        .iter()
                        .filter(|l| l.authored)
                        .map(|l| (l.id.clone(), format!("{} › {}", u.title, l.title)))
                })
                .collect(),
        };
        let chosen = match setup.scope {
            QuizScope::Course => None,
            _ => setup
                .target
                .clone()
                .filter(|t| targets.iter().any(|(id, _)| id == t))
                .or_else(|| targets.first().map(|(id, _)| id.clone())),
        };

        let select = |which: u8, value: String, options: Vec<String>, selected: usize, pick: Pick| {
            let open = setup.menu == Some(which);
            let pick = std::rc::Rc::new(pick);
            div()
                .relative()
                .child(Select::new(("quiz-select", which as usize), value).focused(open).on_click(
                    cx.listener(move |this, _, _, cx| {
                        if let Some(s) = &mut this.quiz_setup {
                            s.menu = if s.menu == Some(which) { None } else { Some(which) };
                        }
                        cx.notify();
                    }),
                ))
                .when(open, |d| {
                    let handler = cx.listener(move |this, i: &usize, _, cx| {
                        if let Some(s) = &mut this.quiz_setup {
                            pick(s, *i);
                            s.menu = None;
                        }
                        cx.notify();
                    });
                    d.child(
                        Menu::new(("quiz-menu", which as usize), options)
                            .selected(selected)
                            .on_pick(move |i, w, cx| handler(&i, w, cx)),
                    )
                })
        };

        let scopes = ["Whole course", "One unit", "One lesson"];
        let scope_ix = match setup.scope {
            QuizScope::Course => 0,
            QuizScope::Unit => 1,
            QuizScope::Lesson => 2,
        };
        let mut body = div()
            .text_left()
            .child(eyebrow("Build a quiz").mb(css(4.0)))
            .child(
                div()
                    .font_family(font::DISPLAY)
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_size(css(21.0))
                    .mb(css(16.0))
                    .child("What should it cover?"),
            )
            .child(field_label("Scope").mb(css(7.0)))
            .child(select(
                0,
                scopes[scope_ix].into(),
                scopes.iter().map(|s| s.to_string()).collect(),
                scope_ix,
                Box::new(|s, i| {
                    s.scope = [QuizScope::Course, QuizScope::Unit, QuizScope::Lesson][i];
                    s.target = None;
                }),
            ));
        if setup.scope != QuizScope::Course && !targets.is_empty() {
            let ix = chosen
                .as_ref()
                .and_then(|c| targets.iter().position(|(id, _)| id == c))
                .unwrap_or(0);
            let ids: Vec<String> = targets.iter().map(|(id, _)| id.clone()).collect();
            body = body.child(div().mt(css(8.0)).child(select(
                1,
                targets[ix].1.clone(),
                targets.iter().map(|(_, l)| l.clone()).collect(),
                ix,
                Box::new(move |s, i| s.target = Some(ids[i].clone())),
            )));
        }
        let mut counts = div().flex().gap(css(8.0));
        for n in [5usize, 10, 15] {
            counts = counts.child(
                Button::new(("quiz-count", n), n.to_string())
                    .size(Size::Sm)
                    .variant(if setup.limit == n { Variant::Primary } else { Variant::Default })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(s) = &mut this.quiz_setup {
                            s.limit = n;
                        }
                        cx.notify();
                    })),
            );
        }
        let modes = ["Standard — mixed questions", "Adaptive — weak and unseen areas first"];
        body = body
            .child(field_label("Questions").mt(css(14.0)).mb(css(7.0)))
            .child(counts)
            .child(field_label("Selection").mt(css(14.0)).mb(css(7.0)))
            .child(select(
                2,
                modes[setup.adaptive as usize].into(),
                modes.iter().map(|s| s.to_string()).collect(),
                setup.adaptive as usize,
                Box::new(|s, i| s.adaptive = i == 1),
            ))
            .child(
                faint(
                    "Uses existing course questions, so starting a quiz spends no agent compute. Results update review scheduling but never consume hearts or unlock lessons.",
                    12.5,
                )
                .line_height(gpui::relative(1.5))
                .my(css(12.0)),
            );

        // The lesson ids the chosen scope covers.
        let lesson_ids: Option<Vec<String>> = match (setup.scope, &chosen) {
            (QuizScope::Course, _) => None,
            (QuizScope::Unit, Some(unit)) => course
                .units
                .iter()
                .find(|u| &u.id == unit)
                .map(|u| u.lessons.iter().filter(|l| l.authored).map(|l| l.id.clone()).collect()),
            (QuizScope::Lesson, Some(lesson)) => Some(vec![lesson.clone()]),
            _ => Some(vec![]),
        };
        let ready = setup.scope == QuizScope::Course || chosen.is_some();
        let (id, limit, adaptive) = (course.id.clone(), setup.limit, setup.adaptive);
        body = body.child(
            div()
                .flex()
                .gap(css(8.0))
                .child(Button::new("quiz-cancel", "Cancel").variant(Variant::Flat).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.quiz_setup = None;
                        cx.notify();
                    },
                )))
                .child(
                    div().flex_1().child(
                        Button::new("quiz-start", "Start quiz")
                            .variant(Variant::Primary)
                            .full_width(true)
                            .disabled(!ready)
                            .on_click(cx.listener(move |this, _, w, cx| {
                                this.quiz_setup = None;
                                this.dispatch(
                                    Action::Quiz(id.clone(), lesson_ids.clone(), adaptive, limit),
                                    w,
                                    cx,
                                )
                            })),
                    ),
                ),
        );
        let dismiss = cx.listener(|this, _: &(), _, cx| {
            this.quiz_setup = None;
            cx.notify();
        });
        Modal::new("quiz-setup")
            .on_dismiss(move |w, cx| dismiss(&(), w, cx))
            .child(body)
    }
}
