//! Reusable exercises for widgets and lecture checks (local, deterministic grading).
use crate::style::css;
use camp_core::{
    Answer, Exercise, GradeResult,
    grading::SelfRating,
    session::{PlayableExercise, PlayableKind, SeededRandom, to_playable},
};
use camp_ui::{
    button::Button,
    card::card,
    input::{Chrome, TextInput},
    markdown::markdown,
};
use gpui::{Context, Entity, EventEmitter, Window, div, prelude::*};
#[derive(Clone)]
enum Action {
    Select(usize),
    Pair(usize, usize),
    Category(usize, usize),
    Move(usize, bool),
    Reveal,
    Submit,
    DontKnow,
    Rate(SelfRating),
}
pub struct ExerciseView {
    truth: Exercise,
    playable: PlayableExercise,
    fields: Vec<Entity<TextInput>>,
    selected: Vec<usize>,
    pairs: Vec<Option<usize>>,
    categories: Vec<Option<usize>>,
    order: Vec<String>,
    revealed: bool,
    feedback: Option<GradeResult>,
    error: Option<String>,
}
impl EventEmitter<GradeResult> for ExerciseView {}
impl ExerciseView {
    pub fn new(truth: Exercise, cx: &mut Context<Self>) -> Self {
        let playable = to_playable(&truth, &mut SeededRandom::new(&truth.base.id));
        let fields = match &playable.kind {
            PlayableKind::FillBlank { blank_count, .. } => *blank_count,
            PlayableKind::ShortAnswer { .. } => 1,
            _ => 0,
        };
        let fields = (0..fields)
            .map(|_| {
                cx.new(|cx| {
                    TextInput::new(cx).chrome(
                        if matches!(playable.kind, PlayableKind::ShortAnswer { .. }) {
                            Chrome::Answer
                        } else {
                            Chrome::Field
                        },
                    )
                })
            })
            .collect();
        let pairs = match &playable.kind {
            PlayableKind::MatchPairs { lefts, .. } => vec![None; lefts.len()],
            _ => vec![],
        };
        let categories = match &playable.kind {
            PlayableKind::Categorize { items, .. } => vec![None; items.len()],
            _ => vec![],
        };
        let order = match &playable.kind {
            PlayableKind::OrderSequence { items } => items.clone(),
            _ => vec![],
        };
        Self {
            truth,
            playable,
            fields,
            selected: vec![],
            pairs,
            categories,
            order,
            revealed: false,
            feedback: None,
            error: None,
        }
    }
    fn button(&self, id: String, label: String, action: Action, cx: &Context<Self>) -> Button {
        Button::new(gpui::SharedString::from(id), label)
            .disabled(self.feedback.is_some())
            .on_click(cx.listener(move |this, _, _, cx| this.act(action.clone(), cx)))
    }
    fn answer(&self, cx: &Context<Self>) -> Result<Answer, String> {
        let selected = || {
            self.selected
                .first()
                .copied()
                .ok_or_else(|| "Choose an answer.".to_owned())
        };
        let values = || {
            self.fields
                .iter()
                .map(|f| f.read(cx).text().to_owned())
                .collect::<Vec<_>>()
        };
        Ok(match &self.playable.kind {
            PlayableKind::MultipleChoice { choices } => Answer::Choice {
                value: choices[selected()?].clone(),
            },
            PlayableKind::MultiSelect { choices } => {
                if self.selected.is_empty() {
                    return Err("Choose at least one answer.".into());
                }
                Answer::Choices {
                    values: self.selected.iter().map(|i| choices[*i].clone()).collect(),
                }
            }
            PlayableKind::TrueFalse => Answer::Boolean {
                value: selected()? == 0,
            },
            PlayableKind::FillBlank { .. } => Answer::Blanks { values: values() },
            PlayableKind::ShortAnswer { min_words } => {
                let value = values().remove(0);
                if value.split_whitespace().count() < *min_words as usize {
                    return Err(format!("Use at least {min_words} words."));
                }
                Answer::Text { value }
            }
            PlayableKind::MatchPairs { lefts, rights } => {
                let values = self
                    .pairs
                    .iter()
                    .enumerate()
                    .map(|(i, j)| {
                        j.map(|j| camp_core::Pair {
                            left: lefts[i].clone(),
                            right: rights[j].clone(),
                        })
                        .ok_or_else(|| "Match every pair.".to_owned())
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                if values
                    .iter()
                    .map(|p| &p.right)
                    .collect::<std::collections::HashSet<_>>()
                    .len()
                    != rights.len()
                {
                    return Err("Use every tile exactly once.".into());
                }
                Answer::Pairs { values }
            }
            PlayableKind::OrderSequence { .. } => Answer::Order {
                values: self.order.clone(),
            },
            PlayableKind::Categorize { categories, items } => Answer::Categorize {
                values: self
                    .categories
                    .iter()
                    .enumerate()
                    .map(|(i, j)| {
                        j.map(|j| camp_core::CategorizedItem {
                            text: items[i].clone(),
                            category: categories[j].clone(),
                        })
                        .ok_or_else(|| "Categorize every item.".to_owned())
                    })
                    .collect::<Result<Vec<_>, _>>()?,
            },
            PlayableKind::Flashcard { .. } => {
                return Err("Rate your recall after revealing the answer.".into());
            }
        })
    }
    fn act(&mut self, action: Action, cx: &mut Context<Self>) {
        if self.feedback.is_some() {
            return;
        }
        self.error = None;
        let answer = match action {
            Action::Select(i) => {
                if matches!(self.playable.kind, PlayableKind::MultiSelect { .. }) {
                    if self.selected.contains(&i) {
                        self.selected.retain(|v| *v != i);
                    } else {
                        self.selected.push(i);
                    }
                } else {
                    self.selected = vec![i];
                }
                None
            }
            Action::Pair(i, j) => {
                self.pairs[i] = Some(j);
                None
            }
            Action::Category(i, j) => {
                self.categories[i] = Some(j);
                None
            }
            Action::Move(i, up) => {
                let j = if up {
                    i.saturating_sub(1)
                } else {
                    (i + 1).min(self.order.len() - 1)
                };
                self.order.swap(i, j);
                None
            }
            Action::Reveal => {
                self.revealed = true;
                None
            }
            Action::Submit => match self.answer(cx) {
                Ok(a) => Some(a),
                Err(e) => {
                    self.error = Some(e);
                    None
                }
            },
            Action::DontKnow => Some(Answer::DontKnow),
            Action::Rate(value) => Some(Answer::SelfRated { value }),
        };
        if let Some(answer) = answer {
            let grade = camp_core::grade_exercise(&self.truth, &answer);
            cx.emit(grade.clone());
            self.feedback = Some(grade);
        }
        cx.notify();
    }
}
impl gpui::Render for ExerciseView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut root = card()
            .flex()
            .flex_col()
            .gap(css(12.0))
            .child(markdown(&self.playable.prompt));
        match &self.playable.kind {
            PlayableKind::MultipleChoice { choices } | PlayableKind::MultiSelect { choices } => {
                for (i, choice) in choices.iter().enumerate() {
                    root = root.child(self.button(
                        format!("choice-{i}"),
                        format!(
                            "{} {choice}",
                            if self.selected.contains(&i) {
                                "●"
                            } else {
                                "○"
                            }
                        ),
                        Action::Select(i),
                        cx,
                    ));
                }
            }
            PlayableKind::TrueFalse => {
                for (i, text) in ["True", "False"].iter().enumerate() {
                    root = root.child(self.button(
                        format!("bool-{i}"),
                        format!(
                            "{} {text}",
                            if self.selected.contains(&i) {
                                "●"
                            } else {
                                "○"
                            }
                        ),
                        Action::Select(i),
                        cx,
                    ));
                }
            }
            PlayableKind::FillBlank { word_bank, .. } => {
                if let Some(bank) = word_bank {
                    root = root.child(bank.join(" · "));
                }
                for field in &self.fields {
                    root = root.child(field.clone());
                }
            }
            PlayableKind::ShortAnswer { min_words } => {
                root = root.child(format!("At least {min_words} words"));
                for field in &self.fields {
                    root = root.child(field.clone());
                }
            }
            PlayableKind::MatchPairs { lefts, rights } => {
                for (i, left) in lefts.iter().enumerate() {
                    let mut row = div().flex().flex_wrap().gap(css(8.0)).child(left.clone());
                    for (j, right) in rights.iter().enumerate() {
                        row = row.child(self.button(
                            format!("pair-{i}-{j}"),
                            format!(
                                "{} {right}",
                                if self.pairs[i] == Some(j) {
                                    "●"
                                } else {
                                    "○"
                                }
                            ),
                            Action::Pair(i, j),
                            cx,
                        ));
                    }
                    root = root.child(row);
                }
            }
            PlayableKind::OrderSequence { .. } => {
                for (i, item) in self.order.iter().enumerate() {
                    root = root.child(
                        div()
                            .flex()
                            .gap(css(8.0))
                            .child(format!("{}. {item}", i + 1))
                            .child(self.button(
                                format!("up-{i}"),
                                "↑".into(),
                                Action::Move(i, true),
                                cx,
                            ))
                            .child(self.button(
                                format!("down-{i}"),
                                "↓".into(),
                                Action::Move(i, false),
                                cx,
                            )),
                    );
                }
            }
            PlayableKind::Categorize { categories, items } => {
                for (i, item) in items.iter().enumerate() {
                    let mut row = div().flex().flex_wrap().gap(css(8.0)).child(item.clone());
                    for (j, category) in categories.iter().enumerate() {
                        row = row.child(self.button(
                            format!("cat-{i}-{j}"),
                            format!(
                                "{} {category}",
                                if self.categories[i] == Some(j) {
                                    "●"
                                } else {
                                    "○"
                                }
                            ),
                            Action::Category(i, j),
                            cx,
                        ));
                    }
                    root = root.child(row);
                }
            }
            PlayableKind::Flashcard { back } => {
                if self.revealed {
                    root = root.child(markdown(back));
                    for (label, rating) in [
                        ("Again", SelfRating::Again),
                        ("Hard", SelfRating::Hard),
                        ("Good", SelfRating::Good),
                        ("Easy", SelfRating::Easy),
                    ] {
                        root = root.child(self.button(
                            label.into(),
                            label.into(),
                            Action::Rate(rating),
                            cx,
                        ));
                    }
                } else {
                    root = root.child(self.button(
                        "reveal".into(),
                        "Reveal answer".into(),
                        Action::Reveal,
                        cx,
                    ));
                }
            }
        }
        if let Some(feedback) = &self.feedback {
            root = root
                .child(markdown(&feedback.feedback))
                .children(feedback.correct_answer.as_ref().map(|s| markdown(s)))
                .children(self.truth.base.explanation.as_ref().map(|s| markdown(s)));
        } else {
            if !matches!(self.playable.kind, PlayableKind::Flashcard { .. }) {
                root = root.child(self.button(
                    "submit".into(),
                    "Check answer".into(),
                    Action::Submit,
                    cx,
                ));
            }
            root = root.child(self.button(
                "dont-know".into(),
                "I don’t know".into(),
                Action::DontKnow,
                cx,
            ));
        }
        if let Some(error) = &self.error {
            root = root.child(error.clone());
        }
        root
    }
}
