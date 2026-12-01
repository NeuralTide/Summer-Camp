//! The outline editor shown while a course awaits review, ported from
//! `packages/ui/src/components/OutlineEditor.tsx`.

use crate::app::{CampApp, Page};
use crate::style::{self, css};
use camp_core::{Blueprint, Course, CourseStatus, CurationMode, LessonKind, PlanLesson, PlanUnit, Source};
use camp_theme::{color, font, radius};
use camp_ui::{
    button::{Button, Size, Variant},
    card::{card, notice},
    controls::Select,
    icon::Icon,
    input::{Chrome, TextInput},
    overlay::Menu,
    text::eyebrow,
};
use gpui::{AppContext, Context, Div, ElementId, Entity, div, prelude::*};

pub struct LessonDraft {
    pub title: Entity<TextInput>,
    pub objective: Entity<TextInput>,
    pub kind: LessonKind,
    pub blueprint: Option<Blueprint>,
}

pub struct UnitDraft {
    pub title: Entity<TextInput>,
    pub description: Entity<TextInput>,
    pub lessons: Vec<LessonDraft>,
}

pub struct SourceDraft {
    pub title: Entity<TextInput>,
    pub url: Entity<TextInput>,
    pub note: Option<String>,
}

/// An outline being edited. Lives until it is approved or the course leaves
/// review.
pub struct OutlineDraft {
    pub course_id: String,
    pub units: Vec<UnitDraft>,
    pub sources: Vec<SourceDraft>,
    pub submitting: bool,
    pub error: Option<String>,
    /// The (unit, lesson) whose kind menu is open.
    pub kind_menu: Option<(usize, usize)>,
}

const KINDS: [(LessonKind, &str); 3] = [
    (LessonKind::Concept, "Concept"),
    (LessonKind::Practice, "Practice"),
    (LessonKind::Checkpoint, "Checkpoint"),
];

fn input(cx: &mut Context<CampApp>, placeholder: &str, text: &str) -> Entity<TextInput> {
    let (placeholder, text) = (placeholder.to_owned(), text.to_owned());
    let input = cx.new(|cx| {
        TextInput::new(cx)
            .placeholder(placeholder)
            .chrome(Chrome::Field)
            .with_text(text)
    });
    // Redraw on each keystroke so the approve button tracks validity.
    cx.observe(&input, |_, _, cx| cx.notify()).detach();
    input
}

fn lesson_draft(cx: &mut Context<CampApp>, title: &str, objective: &str, kind: LessonKind, blueprint: Option<Blueprint>) -> LessonDraft {
    LessonDraft {
        title: input(cx, "Lesson title", title),
        objective: input(cx, "Objective — what can the learner do after this?", objective),
        kind,
        blueprint,
    }
}

fn unit_draft(cx: &mut Context<CampApp>, title: &str, description: &str, lessons: Vec<LessonDraft>) -> UnitDraft {
    UnitDraft {
        title: input(cx, "Unit title", title),
        description: input(cx, "One line on what this unit covers (optional)", description),
        lessons,
    }
}

fn icon_button(id: String, which: Icon, size: f32, disabled: bool) -> Button {
    Button::new(ElementId::Name(id.into()), "")
        .variant(Variant::Ghost)
        .size(Size::Icon)
        .icon(which, size)
        .disabled(disabled)
}

impl CampApp {
    /// Keep a draft for the course on screen while it awaits review.
    pub fn ensure_outline(&mut self, cx: &mut Context<Self>) {
        let Page::Course(id) = &self.page else {
            self.outline = None;
            return;
        };
        let Some(course) = self.engine.as_ref().and_then(|e| e.course(id).ok()) else {
            return;
        };
        if course.status != CourseStatus::Reviewing {
            self.outline = None;
            return;
        }
        if self.outline.as_ref().is_some_and(|o| o.course_id == course.id) {
            return;
        }
        let units = course
            .units
            .iter()
            .map(|u| {
                let lessons = u
                    .lessons
                    .iter()
                    .map(|l| lesson_draft(cx, &l.title, &l.objective, l.kind, Some(l.blueprint.clone())))
                    .collect();
                unit_draft(cx, &u.title, &u.description, lessons)
            })
            .collect();
        let sources = course
            .sources
            .iter()
            .map(|s| SourceDraft {
                title: input(cx, "Source title", &s.title),
                url: input(cx, "URL (optional)", s.url.as_deref().unwrap_or("")),
                note: s.note.clone(),
            })
            .collect();
        self.outline = Some(OutlineDraft {
            course_id: course.id.clone(),
            units,
            sources,
            submitting: false,
            error: None,
            kind_menu: None,
        });
    }

    fn outline_edit(&self, cx: &Context<Self>, f: impl Fn(&mut OutlineDraft, &mut Context<Self>) + 'static) -> impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static {
        cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
            if let Some(mut draft) = this.outline.take() {
                f(&mut draft, cx);
                this.outline = Some(draft);
            }
            cx.notify();
        })
    }

    /// Save the outline, then start writing.
    fn approve_outline(&mut self, cx: &mut Context<Self>) -> camp_engine::error::Result<()> {
        let Some(draft) = &self.outline else { return Ok(()) };
        let text = |e: &Entity<TextInput>| e.read(cx).text().trim().to_owned();
        let units: Vec<PlanUnit> = draft
            .units
            .iter()
            .map(|u| PlanUnit {
                title: text(&u.title),
                description: text(&u.description),
                lessons: u
                    .lessons
                    .iter()
                    .map(|l| PlanLesson {
                        title: text(&l.title),
                        objective: text(&l.objective),
                        kind: l.kind,
                        blueprint: l.blueprint.clone(),
                    })
                    .collect(),
            })
            .collect();
        let sources: Vec<Source> = draft
            .sources
            .iter()
            .filter(|s| !text(&s.title).is_empty())
            .map(|s| Source {
                title: text(&s.title),
                url: Some(text(&s.url)).filter(|u| !u.is_empty()),
                note: s.note.clone(),
            })
            .collect();
        let id = draft.course_id.clone();
        let engine = self.engine()?;
        engine.save_outline(&id, units, sources)?;
        let _guard = self.runtime.enter();
        engine.start_build(&id, None, false)?;
        self.outline = None;
        Ok(())
    }

    pub fn outline_editor(&self, course: &Course, cx: &Context<Self>) -> Div {
        let Some(draft) = &self.outline else {
            return div();
        };
        let bc = &course.build_config;
        let (max_units, max_lessons) = (bc.max_units as usize, bc.max_lessons_per_unit as usize);
        let lesson_count: usize = draft.units.iter().map(|u| u.lessons.len()).sum();
        let empty = |e: &Entity<TextInput>| e.read(cx).text().trim().is_empty();
        let invalid = draft
            .units
            .iter()
            .any(|u| empty(&u.title) || u.lessons.iter().any(|l| empty(&l.title) || empty(&l.objective)));
        let plural = |n: usize| if n == 1 { "" } else { "s" };

        let mut stack = div().flex().flex_col().gap(css(16.0)).child(
            card()
                .flex()
                .items_center()
                .justify_between()
                .gap(css(16.0))
                .flex_wrap()
                .child(
                    div()
                        .child(eyebrow(if course.curation == CurationMode::Manual {
                            "Build your own outline"
                        } else {
                            "Review the plan"
                        }))
                        .child(
                            div()
                                .mt(css(4.0))
                                .text_size(css(13.0))
                                .text_color(style::color(color::INK_FAINT))
                                .child(format!(
                                    "{lesson_count} lesson{} across {} unit{} · up to {max_units} units, {max_lessons} lessons each",
                                    plural(lesson_count),
                                    draft.units.len(),
                                    plural(draft.units.len())
                                )),
                        ),
                )
                .child(
                    Button::new("approve-outline", if draft.submitting { "Starting…" } else { "Write these lessons →" })
                        .variant(Variant::Primary)
                        .disabled(invalid || draft.submitting)
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(d) = this.outline.as_mut() {
                                d.submitting = true;
                                d.error = None;
                            }
                            if let Err(e) = this.approve_outline(cx)
                                && let Some(d) = this.outline.as_mut()
                            {
                                d.submitting = false;
                                d.error = Some(e.to_string());
                            }
                            this.refresh();
                            cx.notify();
                        })),
                ),
        );
        if let Some(error) = &draft.error {
            stack = stack.child(notice(false).child(error.clone()));
        }

        let unit_count = draft.units.len();
        for (ui, unit) in draft.units.iter().enumerate() {
            let mut lessons = div().flex().flex_col().gap(css(8.0)).mt(css(12.0));
            let lesson_total = unit.lessons.len();
            for (li, lesson) in unit.lessons.iter().enumerate() {
                let kind_ix = KINDS.iter().position(|(k, _)| *k == lesson.kind).unwrap_or(0);
                let open = draft.kind_menu == Some((ui, li));
                let kind = div()
                    .w(css(120.0))
                    .flex_none()
                    .relative()
                    .child(
                        Select::new(ElementId::Name(format!("kind-{ui}-{li}").into()), KINDS[kind_ix].1)
                            .focused(open)
                            .on_click(self.outline_edit(cx, move |d, _| {
                                d.kind_menu = if d.kind_menu == Some((ui, li)) { None } else { Some((ui, li)) };
                            })),
                    )
                    .when(open, |k| {
                        let pick = cx.listener(move |this, i: &usize, _, cx| {
                            if let Some(d) = this.outline.as_mut() {
                                d.units[ui].lessons[li].kind = KINDS[*i].0;
                                d.kind_menu = None;
                            }
                            cx.notify();
                        });
                        k.child(
                            Menu::new(ElementId::Name(format!("kind-menu-{ui}-{li}").into()), KINDS.iter().map(|(_, l)| *l))
                                .selected(kind_ix)
                                .on_pick(move |i, w, cx| pick(&i, w, cx)),
                        )
                    });
                lessons = lessons.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(css(8.0))
                        .p(css(8.0))
                        .border(camp_ui::style::bw(1.5))
                        .border_color(style::color(color::BORDER_SOFT))
                        .rounded(style::len(radius::SM))
                        .bg(style::color(color::PAPER))
                        .child(
                            div()
                                .flex()
                                .gap(css(8.0))
                                .flex_1()
                                .min_w_0()
                                // `1fr 1.4fr 120px`: the grid never shrinks a field
                                // below its padding and border, so neither may these.
                                .child(div().flex_grow().flex_basis(gpui::relative(0.0)).min_w(css(34.0)).child(lesson.title.clone()))
                                .child(div().map(|mut d| { d.style().flex_grow = Some(1.4); d }).flex_basis(gpui::relative(0.0)).min_w(css(34.0)).child(lesson.objective.clone()))
                                .child(kind),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(css(2.0))
                                .flex_none()
                                .child(icon_button(format!("lesson-up-{ui}-{li}"), Icon::ChevronUp, 14.0, li == 0).on_click(
                                    self.outline_edit(cx, move |d, _| d.units[ui].lessons.swap(li, li - 1)),
                                ))
                                .child(
                                    icon_button(format!("lesson-down-{ui}-{li}"), Icon::ChevronDown, 14.0, li + 1 == lesson_total)
                                        .on_click(self.outline_edit(cx, move |d, _| d.units[ui].lessons.swap(li, li + 1))),
                                )
                                .child(
                                    icon_button(format!("lesson-remove-{ui}-{li}"), Icon::Trash, 14.0, lesson_total <= 1)
                                        .on_click(self.outline_edit(cx, move |d, _| {
                                            d.units[ui].lessons.remove(li);
                                        })),
                                ),
                        ),
                );
            }
            let at_lesson_limit = lesson_total >= max_lessons;
            stack = stack.child(
                card()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(css(8.0))
                            .child(
                                div()
                                    .flex_1()
                                    .font_family(font::DISPLAY)
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_size(css(15.0))
                                    .child(unit.title.clone()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(css(2.0))
                                    .flex_none()
                                    .child(icon_button(format!("unit-up-{ui}"), Icon::ChevronUp, 15.0, ui == 0)
                                        .on_click(self.outline_edit(cx, move |d, _| d.units.swap(ui, ui - 1))))
                                    .child(icon_button(format!("unit-down-{ui}"), Icon::ChevronDown, 15.0, ui + 1 == unit_count)
                                        .on_click(self.outline_edit(cx, move |d, _| d.units.swap(ui, ui + 1))))
                                    .child(icon_button(format!("unit-remove-{ui}"), Icon::Trash, 15.0, unit_count <= 1)
                                        .on_click(self.outline_edit(cx, move |d, _| {
                                            d.units.remove(ui);
                                        }))),
                            ),
                    )
                    .child(div().mt(css(8.0)).child(unit.description.clone()))
                    .child(lessons)
                    .child(
                        div().mt(css(10.0)).child(
                            Button::new(ElementId::Name(format!("add-lesson-{ui}").into()), if at_lesson_limit { "At lesson limit" } else { "Add lesson" })
                                .size(Size::Sm)
                                .variant(Variant::Flat)
                                .icon(Icon::Plus, 14.0)
                                .disabled(at_lesson_limit)
                                .on_click(self.outline_edit(cx, move |d, cx| {
                                    let l = lesson_draft(cx, "New lesson", "", LessonKind::Concept, None);
                                    d.units[ui].lessons.push(l);
                                })),
                        ),
                    ),
            );
        }
        let at_unit_limit = unit_count >= max_units;
        stack = stack.child(
            Button::new("add-unit", if at_unit_limit { "At unit limit" } else { "Add unit" })
                .icon(Icon::Plus, 16.0)
                .disabled(at_unit_limit)
                .on_click(self.outline_edit(cx, |d, cx| {
                    let lesson = lesson_draft(cx, "New lesson", "", LessonKind::Concept, None);
                    let unit = unit_draft(cx, "New unit", "", vec![lesson]);
                    d.units.push(unit);
                })),
        );

        let mut sources = card().child(eyebrow("Sources").mb(css(10.0)));
        if draft.sources.is_empty() {
            sources = sources.child(
                div()
                    .text_size(css(13.0))
                    .text_color(style::color(color::INK_FAINT))
                    .child("No sources yet — optional."),
            );
        }
        let mut rows = div().flex().flex_col().gap(css(8.0));
        for (i, s) in draft.sources.iter().enumerate() {
            rows = rows.child(
                div()
                    .flex()
                    .items_center()
                    .gap(css(8.0))
                    .child(div().flex_1().min_w_0().child(s.title.clone()))
                    .child(div().flex_1().min_w_0().child(s.url.clone()))
                    .child(icon_button(format!("source-remove-{i}"), Icon::Trash, 14.0, false).on_click(
                        self.outline_edit(cx, move |d, _| {
                            d.sources.remove(i);
                        }),
                    )),
            );
        }
        sources = sources.child(rows).child(
            div().mt(css(10.0)).child(
                Button::new("add-source", "Add source")
                    .size(Size::Sm)
                    .variant(Variant::Flat)
                    .icon(Icon::Plus, 14.0)
                    .on_click(self.outline_edit(cx, |d, cx| {
                        d.sources.push(SourceDraft {
                            title: input(cx, "Source title", ""),
                            url: input(cx, "URL (optional)", ""),
                            note: None,
                        });
                    })),
            ),
        );
        stack.child(sources)
    }
}
