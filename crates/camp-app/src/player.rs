use crate::app::CampApp;
use camp_core::{Answer, CategorizedItem, Pair, session::PlayableKind};
use camp_engine::error::{EngineError, Result};
use camp_ui::input::{Chrome, TextInput};
use gpui::AppContext;
use gpui::{App, Context};
impl CampApp {
    pub fn prepare_exercise(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(p) = &mut self.playing else { return };
        p.index = Some(index);
        p.feedback = None;
        p.selected.clear();
        p.revealed = false;
        p.ordering.clear();
        p.pairings.clear();
        p.categories.clear();
        p.pick_left = None;
        p.pick_right = None;
        p.pick_item = None;
        p.rating = None;
        p.active_blank = 0;
        let kind = &p.session.exercises[index].kind;
        p.blanks = match kind {
            PlayableKind::FillBlank { blank_count, .. } => vec![String::new(); *blank_count],
            _ => vec![],
        };
        let fields = match kind {
            // A word bank fills slots by tapping tiles; free text gets inputs.
            PlayableKind::FillBlank { blank_count, word_bank: None } => *blank_count,
            PlayableKind::ShortAnswer { .. } => 1,
            _ => 0,
        };
        p.pairings = match kind {
            PlayableKind::MatchPairs { lefts, .. } => vec![None; lefts.len()],
            _ => vec![],
        };
        p.categories = match kind {
            PlayableKind::Categorize { items, .. } => vec![None; items.len()],
            _ => vec![],
        };
        if let PlayableKind::OrderSequence { items } = kind {
            p.ordering = items.clone();
        }
        self.answer_inputs = (0..fields)
            .map(|_| {
                cx.new(|cx| {
                    TextInput::new(cx)
                        .chrome(if matches!(kind, PlayableKind::ShortAnswer { .. }) {
                            Chrome::Answer
                        } else {
                            Chrome::Blank
                        })
                        .placeholder(if matches!(kind, PlayableKind::ShortAnswer { .. }) {
                            "Type your answer…".to_string()
                        } else {
                            "…".to_string()
                        })
                })
            })
            .collect();
        // Typing can complete an answer, which enables Check.
        for input in &self.answer_inputs {
            cx.observe(input, |_, _, cx| cx.notify()).detach();
        }
        self.fields["reflection"].update(cx, |f, cx| f.set_text("", cx));
    }
    pub fn collect_answer(&self, cx: &App) -> Result<Answer> {
        let p = self
            .playing
            .as_ref()
            .ok_or_else(|| EngineError::invalid("No active lesson"))?;
        let ex = &p.session.exercises[p
            .index
            .ok_or_else(|| EngineError::invalid("Read the notes first"))?];
        let selected = || {
            p.selected
                .first()
                .copied()
                .ok_or_else(|| EngineError::invalid("Choose an answer first."))
        };
        let values = || {
            self.answer_inputs
                .iter()
                .map(|f| f.read(cx).text().to_owned())
                .collect::<Vec<_>>()
        };
        Ok(match &ex.kind {
            PlayableKind::MultipleChoice { choices } => Answer::Choice {
                value: choices[selected()?].clone(),
            },
            PlayableKind::MultiSelect { choices } => {
                if p.selected.is_empty() {
                    return Err(EngineError::invalid("Select at least one answer."));
                }
                Answer::Choices {
                    values: p.selected.iter().map(|i| choices[*i].clone()).collect(),
                }
            }
            PlayableKind::TrueFalse => Answer::Boolean {
                value: selected()? == 0,
            },
            PlayableKind::FillBlank { word_bank, .. } => {
                let values = if word_bank.is_some() { p.blanks.clone() } else { values() };
                if values.iter().any(|s| s.trim().is_empty()) {
                    return Err(EngineError::invalid("Fill every blank."));
                }
                Answer::Blanks { values }
            }
            PlayableKind::ShortAnswer { .. } => Answer::Text {
                value: values().into_iter().next().unwrap_or_default(),
            },
            PlayableKind::MatchPairs { lefts, rights } => {
                let pairs = p
                    .pairings
                    .iter()
                    .enumerate()
                    .map(|(i, j)| {
                        j.map(|j| Pair {
                            left: lefts[i].clone(),
                            right: rights[j].clone(),
                        })
                        .ok_or_else(|| {
                            EngineError::invalid("Match every left tile to a right tile.")
                        })
                    })
                    .collect::<Result<Vec<_>>>()?;
                Answer::Pairs { values: pairs }
            }
            PlayableKind::OrderSequence { .. } => Answer::Order {
                values: p.ordering.clone(),
            },
            PlayableKind::Categorize { categories, items } => Answer::Categorize {
                values: p
                    .categories
                    .iter()
                    .enumerate()
                    .map(|(i, j)| {
                        j.map(|j| CategorizedItem {
                            text: items[i].clone(),
                            category: categories[j].clone(),
                        })
                        .ok_or_else(|| EngineError::invalid("Categorize every item."))
                    })
                    .collect::<Result<Vec<_>>>()?,
            },
            PlayableKind::Flashcard { .. } => Answer::SelfRated {
                value: p
                    .rating
                    .ok_or_else(|| EngineError::invalid("Reveal the card and rate your recall."))?,
            },
        })
    }
    pub fn submit(&mut self, answer: Answer, cx: &mut Context<Self>) -> Result<()> {
        let p = self
            .playing
            .as_ref()
            .ok_or_else(|| EngineError::invalid("No active session"))?;
        if p.feedback.as_ref().is_some_and(|f| !f.retryable) {
            return Ok(());
        }
        let ex = &p.session.exercises[p.index.unwrap()];
        let _guard = self.runtime.enter();
        let result = self.engine()?.answer(
            &p.session.id,
            &ex.id,
            answer,
            Some(self.field("reflection", cx)),
        )?;
        let hearts_before = self.progress.hearts;
        self.sfx.play(if result.result.correct {
            camp_sfx::Cue::Correct
        } else if result.hearts < hearts_before && !self.config.unlimited_hearts {
            camp_sfx::Cue::HeartLost
        } else {
            camp_sfx::Cue::Wrong
        });
        if !result.retryable {
            // Lock the typed answers and mark each blank as the grade says.
            let detail = result.result.detail.clone().unwrap_or_default();
            let blanks = matches!(ex.kind, PlayableKind::FillBlank { .. });
            for (n, input) in self.answer_inputs.iter().enumerate() {
                let verdict = blanks.then(|| detail.get(n).is_some_and(|d| d.correct));
                input.update(cx, |f, cx| {
                    f.set_disabled(true, cx);
                    f.set_verdict(verdict, cx);
                });
            }
        }
        if result.retryable {
            self.error = Some(result.result.feedback);
        } else {
            self.playing.as_mut().unwrap().feedback = Some(result);
        }
        Ok(())
    }
}

/* ------------------------------------------------------------------ */
/* The player screen, ported from packages/ui/src/screens/LessonPlayer.tsx */
/* ------------------------------------------------------------------ */

use crate::app::Action;
use crate::style::{self, css};
use camp_core::SessionKind;
use camp_theme::{Rgba, color, font};
use camp_ui::{
    button::{Button, Size, Variant},
    card::{Plank, notice},
    controls::spinner,
    icon::{Icon, icon},
    overlay::Modal,
    pill::{Step, progress_pills},
    text::{Tracked, eyebrow},
};
use gpui::{AnimationExt, Div, div, prelude::*};

impl CampApp {
    /// What the player's primary button does now, if it is enabled.
    pub fn primary_action(&self, cx: &App) -> Option<Action> {
        let p = self.playing.as_ref()?;
        if self.busy {
            return None;
        }
        match (p.index, &p.feedback) {
            (None, _) => Some(Action::NotesDone),
            (Some(_), Some(_)) => Some(Action::Next),
            (Some(i), None) => self.has_answer(p, i, cx).then_some(Action::Check),
        }
    }

    /// Whether the exercise has a complete answer to check, as each web
    /// exercise decides before it registers one.
    fn has_answer(&self, p: &crate::app::Playing, i: usize, cx: &App) -> bool {
        let text = |n: usize| {
            self.answer_inputs
                .get(n)
                .is_some_and(|f| !f.read(cx).text().trim().is_empty())
        };
        match &p.session.exercises[i].kind {
            PlayableKind::MultipleChoice { .. } | PlayableKind::TrueFalse => !p.selected.is_empty(),
            PlayableKind::MultiSelect { .. } => !p.selected.is_empty(),
            PlayableKind::FillBlank { word_bank: Some(_), .. } => p.blanks.iter().all(|b| !b.is_empty()),
            PlayableKind::FillBlank { blank_count, .. } => (0..*blank_count).all(text),
            PlayableKind::MatchPairs { .. } => p.pairings.iter().all(|x| x.is_some()),
            PlayableKind::OrderSequence { .. } => true,
            PlayableKind::Categorize { .. } => p.categories.iter().all(|x| x.is_some()),
            PlayableKind::ShortAnswer { .. } => text(0),
            PlayableKind::Flashcard { .. } => p.rating.is_some(),
        }
    }

    /// Report-a-problem dialog over the player.
    fn report_dialog(&self, course_id: &str, lesson_id: &str, title: &str, cx: &Context<Self>) -> Modal {
        let busy = self.busy;
        let close = cx.listener(|this, _: &(), _, cx| {
            if !this.busy {
                this.reporting = false;
                this.report_result = None;
            }
            cx.notify();
        });
        let mut body = div().text_left();
        match &self.report_result {
            Some(Ok(message)) => {
                body = body
                    .child(eyebrow("Lesson checked").mb(css(10.0)))
                    .child(div().mb(css(14.0)).line_height(gpui::relative(1.6)).child(message.clone()))
                    .child(
                        Button::new("report-done", "Back to the lesson")
                            .variant(Variant::Primary)
                            .full_width(true)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.reporting = false;
                                this.report_result = None;
                                cx.notify();
                            })),
                    );
            }
            other => {
                let (cid, lid) = (course_id.to_owned(), lesson_id.to_owned());
                body = body
                    .child(eyebrow("Report a problem").mb(css(4.0)))
                    .child(
                        div()
                            .text_size(css(13.0))
                            .text_color(style::color(color::INK_FAINT))
                            .mb(css(12.0))
                            .child(title.to_owned()),
                    )
                    .child(self.fields["report"].clone())
                    .children(other.as_ref().and_then(|r| r.as_ref().err()).map(|e| {
                        notice(false).mt(css(12.0)).child(e.clone())
                    }))
                    .child(
                        div()
                            .text_size(css(12.0))
                            .text_color(style::color(color::INK_FAINT))
                            .mt(css(12.0))
                            .mb(css(14.0))
                            .line_height(gpui::relative(1.5))
                            .child("The agent re-checks the lesson and rewrites it only if you're right. It can decide you aren't."),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(css(8.0))
                            .child(
                                Button::new("report-cancel", "Cancel")
                                    .variant(Variant::Flat)
                                    .disabled(busy)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.reporting = false;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                div().flex_1().child(
                                    Button::new("report-send", if busy { "Checking…" } else { "Check this lesson" })
                                        .variant(Variant::Primary)
                                        .full_width(true)
                                        .disabled(busy)
                                        .on_click(cx.listener(move |this, _, w, cx| {
                                            this.report_result = None;
                                            this.dispatch(Action::Report(cid.clone(), lid.clone()), w, cx)
                                        })),
                                ),
                            ),
                    );
            }
        }
        Modal::new("report-dialog").on_dismiss(move |w, cx| close(&(), w, cx)).child(body)
    }

    fn out_of_hearts(&self, course_id: &str, accent: Rgba, cx: &Context<Self>) -> Div {
        let id = course_id.to_owned();
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .py(css(30.0))
            .px(css(22.0))
            .bg(style::color(color::PAPER))
            .child(
                div()
                    .w_full()
                    .max_w(css(440.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .text_center()
                    .child(div().text_size(css(60.0)).child("💔"))
                    .child(
                        div()
                            .font_family(font::DISPLAY)
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_size(css(30.0))
                            .mt(css(18.0))
                            .mb(css(8.0))
                            .line_height(gpui::relative(1.18))
                            .child("Out of hearts"),
                    )
                    .child(
                        div()
                            .text_color(style::color(color::INK_SOFT))
                            .child("You've used all your hearts. They refill over time, or come back once you review something in Practice."),
                    )
                    .child(
                        div().mt(css(22.0)).child(
                            Button::new("hearts-exit", "Back to course")
                                .variant(Variant::Primary)
                                .size(Size::Lg)
                                .accent(accent)
                                .on_click(cx.listener(move |this, _, w, cx| {
                                    this.dispatch(Action::Open(id.clone()), w, cx)
                                })),
                        ),
                    ),
            )
    }

    pub fn player_screen(&self, cx: &Context<Self>) -> Div {
        let Some(p) = &self.playing else {
            return div().child("No active session");
        };
        let s = &p.session;
        let accent = Rgba::from_hex(&s.course_color).unwrap_or(color::ACCENT);
        if p.feedback.as_ref().is_some_and(|f| f.out_of_hearts) {
            return self.out_of_hearts(&s.course_id, accent, cx);
        }
        let quiz = s.kind == SessionKind::Quiz;
        let has_notes = !s.notes.trim().is_empty();
        let steps = s.exercises.len() + has_notes as usize;
        let step = match p.index {
            None => 0,
            Some(i) => i + has_notes as usize,
        };
        let pills: Vec<Step> = (0..steps)
            .map(|i| match i.cmp(&step) {
                std::cmp::Ordering::Less => Step::Done,
                std::cmp::Ordering::Equal => Step::Current,
                std::cmp::Ordering::Greater => Step::Todo,
            })
            .collect();

        let exit_id = s.course_id.clone();
        let mut top = div()
            .flex()
            .items_center()
            .justify_between()
            .pt(css(18.0))
            .px(css(22.0))
            .pb(css(6.0))
            .flex_none()
            .child(
                Button::new("close-lesson", "")
                    .variant(Variant::Ghost)
                    .size(Size::Icon)
                    .icon(Icon::Cross, 18.0)
                    .on_click(cx.listener(move |this, _, w, cx| this.dispatch(Action::Open(exit_id.clone()), w, cx))),
            );
        if s.lesson_id.is_some() {
            top = top.child(
                Button::new("report-lesson", "")
                    .variant(Variant::Ghost)
                    .size(Size::Icon)
                    .icon(Icon::Info, 17.0)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.reporting = true;
                        this.report_result = None;
                        cx.notify();
                    })),
            );
        }
        top = top.child(progress_pills(&pills, color::ACCENT)).child(if quiz {
            div()
                .min_w(css(62.0))
                .text_right()
                .text_size(css(12.0))
                .text_color(style::color(color::INK_FAINT))
                .child("Quiz")
        } else if self.config.unlimited_hearts {
            div().w(css(38.0))
        } else {
            div()
                .flex()
                .items_center()
                .text_color(style::color(color::FLAME))
                .child(icon(Icon::Heart, 15.0))
                .child(div().ml(css(4.0)).text_size(css(13.0)).child(self.progress.hearts.to_string()))
        });

        let mut inner = div().w_full().max_w(css(620.0)).pt(css(18.0)).min_w_0();
        match p.index {
            None => {
                inner = inner
                    .child(
                        div()
                            .font_family(font::DISPLAY)
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_size(css(28.0))
                            .mb(css(18.0))
                            .line_height(gpui::relative(1.18))
                            .child(s.lesson_title.clone()),
                    )
                    .child(self.lesson_notes(&s.notes, cx));
            }
            Some(index) => {
                let ex = &s.exercises[index];
                inner = inner
                    .child(self.exercise_controls(p, ex, cx));
                if quiz && p.feedback.is_none() {
                    inner = inner.child(
                        div()
                            .mt(css(22.0))
                            .child(camp_ui::controls::field_label("Reasoning note (optional)").mb(css(7.0)))
                            .child(self.fields["reflection"].clone())
                            .child(
                                div().mt(css(8.0)).child(
                                    Button::new("dont-know", "I don't know")
                                        .variant(Variant::Flat)
                                        .size(Size::Sm)
                                        .on_click(cx.listener(|this, _, w, cx| this.dispatch(Action::DontKnow, w, cx))),
                                ),
                            ),
                    );
                }
            }
        }

        let body = div()
            .id("player-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .justify_center()
            .pt(css(8.0))
            .px(css(24.0))
            .pb(css(170.0))
            .child(inner);

        let verdict = p.feedback.as_ref().map(|f| {
            let correct = f.result.correct;
            let (soft, base, title_color) = if correct {
                (color::CORRECT_SOFT, color::CORRECT, Rgba::rgb(0x51651b))
            } else {
                (color::WRONG_SOFT, color::WRONG, Rgba::rgb(0xa1352b))
            };
            let title = if correct {
                "Correct!"
            } else if f.result.feedback.contains("knowledge gap") {
                "Knowledge gap noted"
            } else {
                "Not quite"
            };
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(css(84.0))
                .flex()
                .justify_center()
                .px(css(24.0))
                .child(
                    Plank::default()
                        .fill(soft)
                        .ledge_from(base, 0.55)
                        .radius(camp_theme::radius::MD)
                        .el()
                        .w_full()
                        .max_w(css(620.0))
                        .py(css(14.0))
                        .px(css(18.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(css(8.0))
                                .mb(css(2.0))
                                .font_family(font::DISPLAY)
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_size(css(15.0))
                                .text_color(style::color(title_color))
                                .child(icon(if correct { Icon::Check } else { Icon::Cross }, 17.0))
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(css(13.5))
                                .line_height(gpui::relative(1.5))
                                .text_color(style::color(color::INK_SOFT))
                                // Plain text, as the web prints it, with the
                                // answer run in after a space.
                                .child({
                                    let mut text = f.result.feedback.clone();
                                    let mut marks = Vec::new();
                                    if let Some(a) = f.result.correct_answer.as_ref().filter(|_| !correct) {
                                        text.push(' ');
                                        let start = text.len();
                                        text.push_str(&format!("Answer: {a}"));
                                        marks.push((
                                            start..text.len(),
                                            gpui::HighlightStyle {
                                                color: Some(style::color(color::INK)),
                                                font_weight: Some(gpui::FontWeight::SEMIBOLD),
                                                ..Default::default()
                                            },
                                        ));
                                    }
                                    gpui::StyledText::new(text).with_highlights(marks)
                                }),
                        )
                        .children(f.explanation.as_ref().map(|e| {
                            div()
                                .mt(css(4.0))
                                .text_size(css(13.5))
                                .child(camp_ui::markdown::inline(e, color::INK_SOFT))
                        }))
                        .when(f.result.provisional, |c| {
                            c.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(css(7.0))
                                    .mt(css(5.0))
                                    .font_family(font::MONO)
                                    .text_size(css(10.5))
                                    .text_color(style::color(color::INK_FAINT))
                                    .child(spinner("grading", 12.0))
                                    .child(Tracked::upper("Double-checking your answer…", 0.06)),
                            )
                        }),
                )
        });

        let reading = p.index.is_none();
        let (label, action, variant) = if reading {
            ("Next", Action::NotesDone, Variant::Primary)
        } else if let Some(f) = &p.feedback {
            ("Next", Action::Next, if f.result.correct { Variant::Correct } else { Variant::Wrong })
        } else {
            ("Check", Action::Check, Variant::Primary)
        };
        // Check waits for a complete answer; Next is always available.
        let primary_off = self.primary_action(cx).is_none();
        let nav = div()
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .pt(css(16.0))
            .px(css(24.0))
            .pb(css(16.0))
            .bg(gpui::linear_gradient(
                0.0,
                gpui::linear_color_stop(style::color(color::PAPER), 0.6),
                gpui::linear_color_stop(style::color(color::PAPER.with_alpha(0.0)), 1.0),
            ))
            .child(
                div()
                    .max_w(css(620.0))
                    .mx_auto()
                    .flex()
                    .gap(css(10.0))
                    .child(div().w(css(120.0)).flex_none().child(
                        Button::new("player-back", "Back").variant(Variant::Flat).full_width(true).surface(color::PAPER).disabled(true),
                    ))
                    .child(
                        div().flex_1().child(
                            Button::new("player-primary", label)
                                .variant(variant)
                                .full_width(true)
                                .surface(color::PAPER)
                                .disabled(primary_off)
                                .on_click(cx.listener(move |this, _, w, cx| this.dispatch(action.clone(), w, cx))),
                        ),
                    ),
            );

        let mut screen = div()
            .track_focus(&self.player_focus)
            .on_key_down(cx.listener(|this, e: &gpui::KeyDownEvent, w, cx| {
                match e.keystroke.key.as_str() {
                    // Enter presses the primary button, unless a field has focus.
                    "enter" if this.player_focus.is_focused(w) => {
                        if let Some(action) = this.primary_action(cx) {
                            this.dispatch(action, w, cx);
                        }
                    }
                    "escape" => {
                        if this.reporting && !this.busy {
                            this.reporting = false;
                        } else if this.viewer.is_some() {
                            this.viewer = None;
                        } else if this.chat_open {
                            this.chat_open = false;
                        }
                        cx.notify();
                    }
                    _ => {}
                }
            }))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(style::color(color::PAPER))
            .child(top)
            .child(body)
            // `verdict-in`: up 6px out of transparent over 0.2s, per check.
            .children(verdict.map(|v| {
                v.with_animation(
                    ("verdict-in", p.index.unwrap_or(0)),
                    gpui::Animation::new(std::time::Duration::from_millis(200))
                        .with_easing(|t| camp_ui::motion::Curve::App.at(t)),
                    |el, t| el.opacity(t).bottom(css(84.0 - 6.0 * (1.0 - t))),
                )
            }))
            .child(nav);
        let tutor = !quiz && s.lesson_id.is_some();
        if self.reporting
            && let Some(lesson) = &s.lesson_id
        {
            screen = screen.child(self.report_dialog(&s.course_id, lesson, &s.lesson_title, cx));
        }
        // An open source docks on the left and the tutor on the right: half
        // the window each alone, a third each together, as in the web app.
        let docks = self.viewer.is_some() as u8 + (tutor && self.chat_open) as u8;
        let fraction = if docks == 2 { 1.0 / 3.0 } else { 0.5 };
        let width = gpui::relative(fraction);
        // `viewer-in` / `chat-dock-in`: each dock slides in from its own edge
        // by its own width when it opens.
        let travel = f32::from(self.viewport.width) * fraction;
        let slide = || {
            gpui::Animation::new(std::time::Duration::from_millis(280))
                .with_easing(|t| camp_ui::motion::Curve::App.at(t))
        };
        let mut row = div().relative().flex().size_full().bg(style::color(color::PAPER));
        if let Some(viewer) = self.source_viewer(width, cx) {
            row = row.child(viewer.relative().with_animation("viewer-in", slide(), move |el, t| {
                el.left(gpui::px(-travel * (1.0 - t)))
            }));
        }
        row = row.child(div().flex_1().min_w_0().h_full().child(screen));
        if tutor && self.chat_open {
            row = row.child(
                self.lesson_chat_dock(&s.lesson_title, width, cx)
                    .relative()
                    .with_animation("chat-dock-in", slide(), move |el, t| el.left(gpui::px(travel * (1.0 - t)))),
            );
        }
        if tutor {
            // The handle rides the dock's edge, above its shadow, open or not,
            // and travels with it as it opens.
            if self.chat_open {
                row = row.child(self.lesson_chat_tab(width, cx).with_animation(
                    "chat-tab-in",
                    slide(),
                    move |el, t| el.right(gpui::px(travel * t)),
                ));
            } else {
                row = row.child(self.lesson_chat_tab(gpui::relative(0.0), cx));
            }
        }
        row
    }
}

const STARTERS: [&str; 3] = ["Explain this more simply", "Why does that follow?", "Give me another example"];

impl CampApp {
    /// `.chat-tab`: the tutor's handle, on the right edge or the dock's.
    fn lesson_chat_tab(&self, right: gpui::DefiniteLength, cx: &Context<Self>) -> Div {
        div().absolute().right(right).top_0().bottom_0().flex().items_center().child(
            Plank::default()
                .el()
                .id("chat-tab")
                .flex()
                .flex_col()
                .items_center()
                .gap(css(7.0))
                .py(css(16.0))
                .px(css(9.0))
                .rounded_l(css(14.0))
                .rounded_r(css(0.0))
                .text_size(css(12.0))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(style::color(color::INK_SOFT))
                .cursor_pointer()
                .hover(|s| s.bg(style::color(color::CREAM)).text_color(style::color(color::INK)))
                .on_click(cx.listener(|this, _, _, cx| {
                    this.chat_open = !this.chat_open;
                    cx.notify();
                }))
                .child(icon(Icon::Sparkle, 15.0))
                // Outlined bundled Plex label, rotated as CSS writing-mode: vertical-rl.
                .child(gpui::svg().path("icons/ask-label.svg").text_color(style::color(color::INK_SOFT)).w(css(18.0)).h(css(21.516)).flex_none()),
        )
    }

    /// `.chat-dock`: the lesson tutor, docked on the right.
    fn lesson_chat_dock(&self, title: &str, width: gpui::DefiniteLength, cx: &Context<Self>) -> Div {
        let mut feed = div()
            .id("chat-dock-feed")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p(css(18.0))
            .flex()
            .flex_col()
            .gap(css(14.0));
        let thinking = self.busy && self.reply_to_lesson;
        if self.lesson_messages.is_empty() && !thinking {
            feed = feed.child(
                div()
                    .mb(css(4.0))
                    .text_size(css(13.0))
                    .line_height(gpui::relative(1.6))
                    .text_color(style::color(color::INK_FAINT))
                    .child("Ask anything about this lesson. The tutor can see what you are reading and the sources behind it — it will not hand you an exercise answer, but it will help you get there."),
            );
        }
        feed = feed.children(
            self.lesson_messages
                .iter()
                .map(|(role, text)| crate::build::chat_bubble(role != "You", text)),
        );
        if !self.live_reply.is_empty() && thinking {
            feed = feed.child(crate::build::chat_bubble(true, &self.live_reply));
        } else if thinking {
            feed = feed.child(
                div().flex().child(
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
                        .child(spinner("tutor-thinking", 16.0))
                        .child("Thinking…"),
                ),
            );
        }
        let mut dock = div()
            .w(width)
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(style::color(color::PAPER))
            .rounded_l(css(18.0))
            .shadow(vec![gpui::BoxShadow {
                color: style::color(color::INK.with_alpha(0.26)),
                offset: gpui::point(gpui::px(0.0), gpui::px(0.0)),
                blur_radius: css(30.0),
                spread_radius: gpui::px(0.0),
            }])
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(css(12.0))
                    .flex_none()
                    .py(css(16.0))
                    .px(css(18.0))
                    .bg(style::color(color::CREAM))
                    .border_b(camp_ui::style::bw(1.0))
                    .border_color(style::color(color::CREAM_DEEPER))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(css(3.0))
                            .flex_1()
                            .min_w_0()
                            .child(eyebrow("Tutor"))
                            .child(
                                div()
                                    .font_family(font::DISPLAY)
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_size(css(15.0))
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(title.to_owned()),
                            ),
                    )
                    .child(
                        Button::new("chat-close", "")
                            .variant(Variant::Ghost)
                            .size(Size::Icon)
                            .icon(Icon::Cross, 16.0)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.chat_open = false;
                                cx.notify();
                            })),
                    ),
            )
            .child(feed);
        if self.lesson_messages.is_empty() && !thinking {
            // `.chat__replies.chat-dock__starters`: centred, 12px under.
            let mut starters = div()
                .flex()
                .flex_wrap()
                .justify_center()
                .gap(css(8.0))
                .flex_none()
                .px(css(18.0))
                .pb(css(4.0 + 12.0));
            for (i, s) in STARTERS.iter().enumerate() {
                let text = s.to_string();
                starters = starters.child(
                    div()
                        .id(("starter", i))
                        .py(css(8.0))
                        .px(css(15.0))
                        .rounded(css(999.0))
                        .border(camp_ui::style::bw(1.5))
                        .border_color(style::color(color::ACCENT.mix(color::BORDER_SOFT, 0.45)))
                        .bg(style::color(color::PAPER_RAISED))
                        .shadow(style::shadows(&camp_theme::shadow::STICKER_SM))
                        .text_size(css(13.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, w, cx| this.dispatch(Action::Ask(text.clone()), w, cx)))
                        .child(*s),
                );
            }
            dock = dock.child(starters);
        }
        dock.child(
            div().flex_none().pt(css(12.0)).px(css(18.0)).pb(css(16.0)).child(
                Plank::default()
                    .el()
                    .pt(css(14.0))
                    .px(css(16.0))
                    .pb(css(18.0))
                    .child(div().text_size(css(15.0)).child(self.fields["lesson-chat"].clone()))
                    .child(
                        div().flex().justify_end().mt(css(8.0)).child(
                            Button::new("lesson-ask", if thinking { "…" } else { "Ask" })
                                .size(Size::Sm)
                                .disabled(self.busy || self.field("lesson-chat", cx).trim().is_empty())
                                .on_click(cx.listener(|this, _, w, cx| this.dispatch(Action::Chat, w, cx))),
                        ),
                    ),
            ),
        )
    }
}
