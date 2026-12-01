//! The nine exercise types inside the lesson player, ported from
//! `packages/ui/src/components/exercises/*.tsx` and their `app.css` rules.
//!
//! The player owns the Check button; each exercise only edits the in-progress
//! answer held on [`Playing`], which `collect_answer` turns into an [`Answer`]
//! when Check is pressed.

use crate::app::{CampApp, Playing};
use crate::style::{self, css};
use camp_sfx::Cue;
use camp_core::{grading::SelfRating, session::PlayableExercise, session::PlayableKind};
use camp_theme::{Rgba, color, font, radius};
use camp_ui::{
    button::{Button, Size, Variant},
    card::Plank,
    icon::{Icon, icon},
};
use gpui::{Context, Div, ElementId, Stateful, div, prelude::*};

const KEYS: &[u8] = b"ABCDEFGH";
const CORRECT_INK: Rgba = Rgba::rgb(0x51651b);
const WRONG_INK: Rgba = Rgba::rgb(0xa1352b);

#[derive(Clone, Copy, PartialEq)]
enum Mark {
    Correct,
    Wrong,
}

fn key(s: String) -> ElementId {
    ElementId::Name(s.into())
}

/// `seededShuffle` in exercises/shared.ts: the same xmur3 hash and mulberry32
/// stream, so a word bank comes out in the same order as in the web app.
pub fn seeded_shuffle<T: Clone>(items: &[T], seed: &str) -> Vec<T> {
    let units: Vec<u16> = seed.encode_utf16().collect();
    let mut h: u32 = 1779033703 ^ units.len() as u32;
    for c in &units {
        h = (h ^ *c as u32).wrapping_mul(3432918353);
        h = h.rotate_left(13);
    }
    let mut a = h;
    let mut rng = move || {
        a = a.wrapping_add(0x6d2b79f5);
        let mut t = (a ^ (a >> 15)).wrapping_mul(1 | a);
        t = (t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t))) ^ t;
        ((t ^ (t >> 14)) as f64) / 4294967296.0
    };
    let mut out = items.to_vec();
    for i in (1..out.len()).rev() {
        let j = (rng() * (i + 1) as f64).floor() as usize;
        out.swap(i, j);
    }
    out
}

/// `.choice`: a full-width answer card. `selected` tints it; a mark
/// recolours it after Check.
fn choice(id: ElementId, selected: bool, mark: Option<Mark>, locked: bool) -> Stateful<Div> {
    let (bg, border) = match (mark, selected) {
        (Some(Mark::Correct), _) => (color::CORRECT_SOFT, color::CORRECT),
        (Some(Mark::Wrong), _) => (color::WRONG_SOFT, color::WRONG),
        (None, true) => (color::ACCENT_SOFT, color::BORDER),
        (None, false) => (color::PAPER_RAISED, color::BORDER),
    };
    div()
        .id(id)
        .flex()
        .items_center()
        .w_full()
        .py(css(14.0))
        .px(css(16.0))
        .text_size(css(15.0))
        .line_height(gpui::relative(1.4))
        .rounded(style::len(radius::MD))
        .bg(style::color(bg))
        .border(camp_ui::style::bw(1.5))
        .border_color(style::color(border))
        .shadow(style::shadows(&camp_theme::shadow::STICKER_SM))
        .when(!locked, |d| {
            d.cursor_pointer()
                .when(mark.is_none() && !selected, |d| d.hover(|s| s.bg(style::color(color::PAPER))))
        })
}

fn mark_icon(mark: Option<Mark>) -> Option<Div> {
    mark.map(|m| {
        div().ml_auto().child(icon(if m == Mark::Correct { Icon::Check } else { Icon::Cross }, 18.0))
    })
}

/// `.tile` / `.pair-tile` / `.chip`-like sticker tiles.
fn tile(id: ElementId, bg: Rgba, border: Rgba, radius_px: f32) -> Stateful<Div> {
    div()
        .id(id)
        .rounded(css(radius_px))
        .bg(style::color(bg))
        .border(camp_ui::style::bw(1.5))
        .border_color(style::color(border))
        .shadow(style::shadows(&camp_theme::shadow::STICKER_SM))
}

impl CampApp {
    /// A listener that edits the in-progress answer and redraws.
    fn edit(
        &self,
        cx: &Context<Self>,
        f: impl Fn(&mut Playing) + 'static,
    ) -> impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static {
        self.edit_with(cx, Cue::Tap, f)
    }

    /// [`Self::edit`] with a particular sound for the change.
    fn edit_with(
        &self,
        cx: &Context<Self>,
        cue: Cue,
        f: impl Fn(&mut Playing) + 'static,
    ) -> impl Fn(&gpui::ClickEvent, &mut gpui::Window, &mut gpui::App) + 'static {
        cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
            if let Some(p) = this.playing.as_mut()
                && p.feedback.is_none()
            {
                f(p);
                this.error = None;
                this.sfx.play(cue);
            }
            cx.notify();
        })
    }

    pub fn exercise_controls(&self, p: &Playing, ex: &PlayableExercise, cx: &Context<Self>) -> Div {
        let verdict = p.feedback.as_ref().map(|f| f.result.correct);
        let locked = verdict.is_some() || self.busy;
        let detail = p.feedback.as_ref().and_then(|f| f.result.detail.clone()).unwrap_or_default();
        let detail_mark = |label: &str| {
            detail
                .iter()
                .find(|d| d.label == label)
                .map(|d| if d.correct { Mark::Correct } else { Mark::Wrong })
        };

        let mut root = div().child(
            div()
                .font_family(font::DISPLAY)
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_size(css(23.0))
                .line_height(gpui::relative(1.3))
                .mb(css(22.0))
                .child(ex.prompt.clone()),
        );
        if let Some(hint) = ex.hint.as_ref().filter(|_| verdict.is_none()) {
            root = root.child(
                div()
                    .flex()
                    .items_center()
                    .gap(css(6.0))
                    .mb(css(18.0))
                    .text_size(css(13.5))
                    .text_color(style::color(color::INK_FAINT))
                    .child(icon(Icon::Bulb, 14.0))
                    .child(hint.clone()),
            );
        }
        if let Some(code) = &ex.code {
            root = root.child(
                div()
                    .id("exercise-code")
                    .overflow_x_scroll()
                    .mb(css(20.0))
                    .py(css(15.0))
                    .px(css(17.0))
                    .rounded(style::len(radius::MD))
                    .bg(style::color(Rgba::rgb(0x1d1b16)))
                    .text_color(style::color(Rgba::rgb(0xf5f4ef)))
                    .font_family(font::MONO)
                    .text_size(css(13.5))
                    .line_height(gpui::relative(1.6))
                    .whitespace_nowrap()
                    .children(code.source.lines().map(|l| div().child(l.to_owned()))),
            );
        }

        let body: Div = match &ex.kind {
            PlayableKind::MultipleChoice { choices } => {
                let answer = p.feedback.as_ref().and_then(|f| f.result.correct_answer.clone());
                let mut list = div().flex().flex_col().gap(css(10.0));
                for (i, text) in choices.iter().enumerate() {
                    let selected = p.selected.first() == Some(&i);
                    let mark = match verdict {
                        Some(ok) if selected => Some(if ok { Mark::Correct } else { Mark::Wrong }),
                        Some(false) if answer.as_deref() == Some(text.as_str()) => Some(Mark::Correct),
                        _ => None,
                    };
                    let key_color = if selected { color::ACCENT_TEXT } else { color::INK_FAINT };
                    let key_border = if selected { color::ACCENT_TEXT } else { color::BORDER_SOFT };
                    let mut c = choice(("choice", i).into(), selected, mark, locked)
                        .child(
                            div()
                                .size(css(24.0))
                                .flex_none()
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(style::len(radius::SM))
                                .font_family(font::MONO)
                                .text_size(css(11.0))
                                .text_color(style::color(key_color))
                                .border(camp_ui::style::bw(1.5))
                                .border_color(style::color(key_border))
                                .child((KEYS[i % KEYS.len()] as char).to_string()),
                        )
                        .child(div().ml(css(13.0)).child(text.clone()))
                        .children(mark_icon(mark));
                    if !locked {
                        c = c.on_click(self.edit(cx, move |p| p.selected = vec![i]));
                    }
                    list = list.child(c);
                }
                list
            }
            PlayableKind::MultiSelect { choices } => {
                let mut list = div().flex().flex_col().gap(css(10.0));
                for (i, text) in choices.iter().enumerate() {
                    let selected = p.selected.contains(&i);
                    let right = detail_mark(text);
                    let mark = match (verdict, right) {
                        (Some(_), Some(Mark::Correct)) => Some(Mark::Correct),
                        (Some(_), _) if selected => Some(Mark::Wrong),
                        _ => None,
                    };
                    let mut c = choice(("choice", i).into(), selected, mark, locked)
                        .child(
                            div()
                                .size(css(21.0))
                                .flex_none()
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(css(6.0))
                                .border(camp_ui::style::bw(1.5))
                                .when(selected, |b| {
                                    b.bg(style::color(color::INK))
                                        .border_color(style::color(color::INK))
                                        .text_color(style::color(color::PAPER))
                                })
                                .when(!selected, |b| {
                                    b.border_color(style::color(color::BORDER_SOFT))
                                        .text_color(gpui::transparent_black())
                                })
                                .child(icon(Icon::Check, 14.0)),
                        )
                        .child(div().ml(css(13.0)).child(text.clone()))
                        .child(
                            div()
                                .ml_auto()
                                .font_family(font::MONO)
                                .text_size(css(11.0))
                                .text_color(style::color(color::INK_FAINT))
                                .child((KEYS[i % KEYS.len()] as char).to_string()),
                        );
                    if !locked {
                        c = c.on_click(self.edit(cx, move |p| {
                            if let Some(at) = p.selected.iter().position(|s| *s == i) {
                                p.selected.remove(at);
                            } else {
                                p.selected.push(i);
                            }
                        }));
                    }
                    list = list.child(c);
                }
                list
            }
            PlayableKind::TrueFalse => {
                let mut row = div().flex().gap(css(12.0));
                for (i, label) in ["True", "False"].into_iter().enumerate() {
                    let selected = p.selected.first() == Some(&i);
                    let mark = match verdict {
                        Some(ok) if selected => Some(if ok { Mark::Correct } else { Mark::Wrong }),
                        // A wrong pick means the other option was right.
                        Some(false) if !p.selected.is_empty() => Some(Mark::Correct),
                        _ => None,
                    };
                    let mut c = choice(("tf", i).into(), selected, mark, locked)
                        .flex_1()
                        .justify_center()
                        .py(css(24.0))
                        .font_family(font::DISPLAY)
                        .text_size(css(16.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(label)
                        .children(mark.map(|m| icon(if m == Mark::Correct { Icon::Check } else { Icon::Cross }, 18.0)));
                    if !locked {
                        c = c.on_click(self.edit(cx, move |p| p.selected = vec![i]));
                    }
                    row = row.child(c);
                }
                row
            }
            PlayableKind::FillBlank { blank_count, word_bank } => {
                let segments: Vec<&str> = ex.prompt.split("___").collect();
                let blank_mark = |i: usize| {
                    verdict.map(|_| {
                        if detail.get(i).is_some_and(|d| d.correct) {
                            Mark::Correct
                        } else {
                            Mark::Wrong
                        }
                    })
                };
                let mut text = div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .text_size(css(17.0))
                    .line_height(gpui::relative(2.5))
                    .mb(css(22.0));
                for (i, seg) in segments.iter().enumerate() {
                    for word in seg.split_inclusive(' ').filter(|w| !w.is_empty()) {
                        text = text.child(word.to_owned());
                    }
                    if i + 1 >= segments.len() || i >= *blank_count {
                        continue;
                    }
                    let mark = blank_mark(i);
                    if word_bank.is_some() {
                        let value = p.blanks.get(i).cloned().unwrap_or_default();
                        let filled = !value.is_empty();
                        let (bg, line, fg) = match mark {
                            Some(Mark::Correct) => (color::ACCENT_SOFT, color::CORRECT, CORRECT_INK),
                            Some(Mark::Wrong) => (color::ACCENT_SOFT, color::WRONG, WRONG_INK),
                            None if filled => (color::ACCENT_SOFT, color::INK, color::INK),
                            None => (color::LOCKED, color::BORDER_SOFT, color::INK_FAINT),
                        };
                        let mut slot = div()
                            .id(("slot", i))
                            .min_w(css(108.0))
                            .flex()
                            .justify_center()
                            .py(css(4.0))
                            .px(css(10.0))
                            .mx(css(3.0))
                            .line_height(gpui::relative(2.5))
                            .border_b(camp_ui::style::bw(2.5))
                            .border_color(style::color(line))
                            .rounded_t(css(8.0))
                            .bg(style::color(bg))
                            .text_size(css(16.0))
                            .text_color(style::color(fg))
                            .child(if filled { value } else { "···".into() });
                        if !locked {
                            slot = slot.cursor_pointer().on_click(self.edit(cx, move |p| {
                                if p.blanks.get(i).is_some_and(|v| !v.is_empty()) {
                                    p.blanks[i].clear();
                                }
                                p.active_blank = i;
                            }));
                        }
                        text = text.child(slot);
                    } else if let Some(input) = self.answer_inputs.get(i) {
                        // The Blank chrome is `.blank-input` itself (fill,
                        // underline, verdict colour); it inherits the 2.5 line
                        // height here.
                        text = text.child(
                            div()
                                .min_w(css(110.0))
                                .mx(css(3.0))
                                .line_height(gpui::relative(2.5))
                                .child(input.clone()),
                        );
                    }
                }
                let mut body = div().child(text);
                if let Some(bank) = word_bank {
                    let mut tiles = div().flex().flex_wrap().gap(css(9.0));
                    for (n, word) in seeded_shuffle(bank, &ex.id).into_iter().enumerate() {
                        let used = p.blanks.contains(&word);
                        let w = word.clone();
                        let mut t = tile(("tile", n).into(), color::PAPER_RAISED, color::BORDER, 5.0)
                            .py(css(10.0))
                            .px(css(16.0))
                            .text_size(css(14.5))
                            .when(used, |t| t.opacity(0.28))
                            .child(word);
                        if !locked && !used {
                            t = t.cursor_pointer().on_click(self.edit(cx, move |p| {
                                let target = if p.blanks.get(p.active_blank).is_some_and(|v| v.is_empty()) {
                                    Some(p.active_blank)
                                } else {
                                    p.blanks.iter().position(|v| v.is_empty())
                                };
                                if let Some(t) = target {
                                    p.blanks[t] = w.clone();
                                    p.active_blank = p
                                        .blanks
                                        .iter()
                                        .enumerate()
                                        .position(|(k, v)| k > t && v.is_empty())
                                        .unwrap_or(t);
                                }
                            }));
                        }
                        tiles = tiles.child(t);
                    }
                    body = body.child(tiles);
                } else if verdict.is_some() && detail.iter().any(|d| !d.correct) {
                    body = body.child(
                        div()
                            .mt(css(8.0))
                            .text_size(css(13.0))
                            .text_color(style::color(color::INK_FAINT))
                            .child(format!(
                                "Correct answer{}: {}",
                                if detail.len() > 1 { "s" } else { "" },
                                detail.iter().map(|d| d.label.as_str()).collect::<Vec<_>>().join(", ")
                            )),
                    );
                }
                body
            }
            PlayableKind::MatchPairs { lefts, rights } => {
                let paired = p.pairings.iter().filter(|x| x.is_some()).count();
                let pair_mark = |l: usize| {
                    let r = p.pairings.get(l).copied().flatten()?;
                    verdict.map(|ok| {
                        detail_mark(&format!("{} → {}", lefts[l], rights[r]))
                            .unwrap_or(if ok { Mark::Correct } else { Mark::Wrong })
                    })
                };
                let pair_tile = |id: ElementId, text: &str, selected: bool, matched: bool, mark: Option<Mark>| {
                    let (bg, border) = match mark {
                        Some(Mark::Correct) => (color::CORRECT_SOFT, color::CORRECT),
                        Some(Mark::Wrong) => (color::WRONG_SOFT, color::WRONG),
                        None if selected || matched => (color::ACCENT_SOFT, color::BORDER),
                        None => (color::PAPER_RAISED, color::BORDER),
                    };
                    tile(id, bg, border, 7.0)
                        .py(css(13.0))
                        .px(css(14.0))
                        .text_size(css(14.0))
                        .line_height(gpui::relative(1.35))
                        .when(locked && matched && mark.is_none(), |t| t.opacity(0.55))
                        .when(!locked, |t| t.cursor_pointer())
                        .child(text.to_owned())
                };
                let mut left_col = div().flex_1().flex().flex_col().gap(css(10.0));
                for (l, text) in lefts.iter().enumerate() {
                    let matched = p.pairings.get(l).is_some_and(|x| x.is_some());
                    let mut t = pair_tile(("left", l).into(), text, p.pick_left == Some(l), matched, pair_mark(l));
                    if !locked {
                        t = t.on_click(self.edit_with(cx, Cue::MatchPair, move |p| {
                            if p.pairings[l].is_some() {
                                p.pairings[l] = None;
                            } else if let Some(r) = p.pick_right.take() {
                                p.pairings[l] = Some(r);
                                p.pick_left = None;
                            } else {
                                p.pick_left = if p.pick_left == Some(l) { None } else { Some(l) };
                            }
                        }));
                    }
                    left_col = left_col.child(t);
                }
                let mut right_col = div().flex_1().flex().flex_col().gap(css(10.0));
                for (r, text) in rights.iter().enumerate() {
                    let owner = p.pairings.iter().position(|x| *x == Some(r));
                    let mut t = pair_tile(
                        ("right", r).into(),
                        text,
                        p.pick_right == Some(r),
                        owner.is_some(),
                        owner.and_then(pair_mark),
                    );
                    if !locked {
                        t = t.on_click(self.edit_with(cx, Cue::MatchPair, move |p| {
                            if let Some(l) = p.pairings.iter().position(|x| *x == Some(r)) {
                                p.pairings[l] = None;
                            } else if let Some(l) = p.pick_left.take() {
                                p.pairings[l] = Some(r);
                                p.pick_right = None;
                            } else {
                                p.pick_right = if p.pick_right == Some(r) { None } else { Some(r) };
                            }
                        }));
                    }
                    right_col = right_col.child(t);
                }
                div()
                    .child(
                        div()
                            .mb(css(10.0))
                            .text_size(css(12.5))
                            .text_color(style::color(color::INK_FAINT))
                            .child(format!("Choose one tile from each side · {paired}/{} paired", lefts.len())),
                    )
                    .child(div().flex().gap(css(18.0)).child(left_col).child(right_col))
            }
            PlayableKind::OrderSequence { .. } => {
                let mut list = div().flex().flex_col().gap(css(9.0));
                let count = p.ordering.len();
                for (i, item) in p.ordering.iter().enumerate() {
                    let mark = verdict.map(|_| {
                        if detail.get(i).is_some_and(|d| d.correct) { Mark::Correct } else { Mark::Wrong }
                    });
                    let (bg, border) = match mark {
                        Some(Mark::Correct) => (color::CORRECT_SOFT, color::CORRECT),
                        Some(Mark::Wrong) => (color::WRONG_SOFT, color::WRONG),
                        None => (color::PAPER_RAISED, color::BORDER),
                    };
                    let mover = |dir: &'static str, up: bool, disabled: bool| {
                        // `.icon-btn`: the 30px outlined square.
                        let mut b = camp_ui::button::IconButton::new(
                            key(format!("{dir}-{i}")),
                            if up { Icon::ChevronUp } else { Icon::ChevronDown },
                        )
                        .disabled(disabled);
                        if !disabled {
                            b = b.on_click(self.edit(cx, move |p| {
                                let j = if up { i - 1 } else { i + 1 };
                                p.ordering.swap(i, j);
                            }));
                        }
                        b
                    };
                    list = list.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(css(13.0))
                            .py(css(12.0))
                            .px(css(14.0))
                            .rounded(style::len(radius::MD))
                            .bg(style::color(bg))
                            .border(camp_ui::style::bw(if mark.is_some() { 2.0 } else { 1.5 }))
                            .border_color(style::color(border))
                            .text_size(css(14.5))
                            .child(
                                div()
                                    .size(css(25.0))
                                    .flex_none()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(style::len(radius::SM))
                                    .bg(style::color(color::LOCKED))
                                    .font_family(font::MONO)
                                    .text_size(css(12.0))
                                    .text_color(style::color(color::INK_SOFT))
                                    .child((i + 1).to_string()),
                            )
                            .child(div().flex_1().min_w_0().child(item.clone()))
                            .child(
                                div()
                                    .flex()
                                    .gap(css(4.0))
                                    .flex_none()
                                    .child(mover("up", true, locked || i == 0))
                                    .child(mover("down", false, locked || i + 1 == count)),
                            ),
                    );
                }
                list
            }
            PlayableKind::Categorize { categories, items } => {
                let chip = |id: ElementId, text: &str, selected: bool, mark: Option<Mark>| {
                    let state = match mark {
                        Some(Mark::Correct) => camp_ui::pill::ChipState::Correct,
                        Some(Mark::Wrong) => camp_ui::pill::ChipState::Wrong,
                        None if selected => camp_ui::pill::ChipState::Selected,
                        None => camp_ui::pill::ChipState::Rest,
                    };
                    div().id(id).child(camp_ui::pill::chip(state, text.to_owned()))
                };
                let mut unsorted = div().flex().flex_wrap().gap(css(7.0));
                for (i, item) in items.iter().enumerate().filter(|(i, _)| p.categories[*i].is_none()) {
                    let mut c = chip(("item", i).into(), item, p.pick_item == Some(i), None);
                    if !locked {
                        c = c.cursor_pointer().on_click(self.edit(cx, move |p| {
                            p.pick_item = if p.pick_item == Some(i) { None } else { Some(i) };
                        }));
                    }
                    unsorted = unsorted.child(c);
                }
                let columns = categories.len().clamp(1, 2);
                let mut grid = div().flex().flex_col().gap(css(12.0)).mt(css(16.0));
                for row in (0..categories.len()).collect::<Vec<_>>().chunks(columns) {
                    let mut r = div().flex().gap(css(12.0));
                    for &c in row {
                        let active = p.pick_item.is_some();
                        let mut placed = div().flex().flex_wrap().gap(css(7.0));
                        for (i, item) in items.iter().enumerate().filter(|(i, _)| p.categories[*i] == Some(c)) {
                            let mark = verdict.map(|_| detail_mark(item).unwrap_or(Mark::Wrong));
                            let mut chip = chip(("placed", i).into(), item, true, mark);
                            if !locked {
                                chip = chip.cursor_pointer().on_click(cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                                    cx.stop_propagation();
                                    if let Some(p) = this.playing.as_mut() {
                                        p.categories[i] = None;
                                    }
                                    cx.notify();
                                }));
                            }
                            placed = placed.child(chip);
                        }
                        let mut bucket = div()
                            .id(("bucket", c))
                            .flex_1()
                            .min_h(css(78.0))
                            .p(css(13.0))
                            .rounded(style::len(radius::MD))
                            .border(camp_ui::style::bw(1.5))
                            .when(active, |b| {
                                b.border_color(style::color(color::INK)).bg(style::color(color::ACCENT_SOFT))
                            })
                            .when(!active, |b| b.border_dashed().border_color(style::color(color::BORDER_SOFT)))
                            .child(
                                div()
                                    .font_family(font::DISPLAY)
                                    .text_size(css(13.5))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .mb(css(9.0))
                                    .child(categories[c].clone()),
                            )
                            .child(placed);
                        if !locked && active {
                            bucket = bucket.cursor_pointer().on_click(self.edit_with(cx, Cue::DropSnap, move |p| {
                                if let Some(i) = p.pick_item.take() {
                                    p.categories[i] = Some(c);
                                }
                            }));
                        }
                        r = r.child(bucket);
                    }
                    if row.len() < columns {
                        r = r.child(div().flex_1());
                    }
                    grid = grid.child(r);
                }
                div().child(unsorted).child(grid)
            }
            PlayableKind::ShortAnswer { min_words } => {
                let words = self
                    .answer_inputs
                    .first()
                    .map(|i| i.read(cx).text().split_whitespace().count() as u32)
                    .unwrap_or(0);
                let note = if words < *min_words {
                    let left = min_words - words;
                    format!("{left} more word{} recommended", if left == 1 { "" } else { "s" })
                } else {
                    "Ready to check".into()
                };
                div()
                    .children(self.answer_inputs.first().cloned())
                    .child(
                        div()
                            .mt(css(8.0))
                            .flex()
                            .justify_end()
                            .text_size(css(12.5))
                            .text_color(style::color(color::INK_FAINT))
                            .child(note),
                    )
            }
            PlayableKind::Flashcard { back } => {
                let mut card = Plank::default()
                    .el()
                    .id("flashcard")
                    .min_h(css(200.0))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .p(css(30.0))
                    .text_center()
                    .text_size(css(18.0))
                    .line_height(gpui::relative(1.5))
                    .child(ex.prompt.clone());
                if p.revealed {
                    card = card.child(
                        div()
                            .w_full()
                            .border_t(camp_ui::style::bw(1.5))
                            .border_color(style::color(color::BORDER_SOFT))
                            .mt(css(18.0))
                            .pt(css(18.0))
                            .text_size(css(15.5))
                            .text_color(style::color(color::INK_SOFT))
                            .child(back.clone()),
                    );
                } else {
                    card = card
                        .cursor_pointer()
                        .on_click(self.edit_with(cx, Cue::CardFlip, |p| p.revealed = true))
                        .child(
                            div()
                                .mt(css(16.0))
                                .text_size(css(13.0))
                                .text_color(style::color(color::INK_FAINT))
                                .child("Tap to reveal"),
                        );
                }
                let mut body = div().child(card);
                if p.revealed {
                    let mut rates = div().flex().gap(css(8.0)).mt(css(16.0));
                    for (rating, label) in [
                        (SelfRating::Again, "Again"),
                        (SelfRating::Hard, "Hard"),
                        (SelfRating::Good, "Good"),
                        (SelfRating::Easy, "Easy"),
                    ] {
                        let chosen = p.rating == Some(rating);
                        rates = rates.child(
                            div().flex_1().child(
                                Button::new(key(format!("rate-{label}")), label)
                                    .size(Size::Sm)
                                    .full_width(true)
                                    .variant(if chosen { Variant::Default } else { Variant::Ghost })
                                    .surface(color::PAPER)
                                    .disabled(locked)
                                    .on_click(self.edit(cx, move |p| p.rating = Some(rating))),
                            ),
                        );
                    }
                    body = body.child(rates);
                }
                body
            }
        };
        root.child(body)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn shuffle_is_deterministic_and_a_permutation() {
        let words = ["alpha", "beta", "gamma", "delta"];
        let a = super::seeded_shuffle(&words, "exr_abc");
        let b = super::seeded_shuffle(&words, "exr_abc");
        assert_eq!(a, b);
        let mut sorted = a.clone();
        sorted.sort();
        assert_eq!(sorted, ["alpha", "beta", "delta", "gamma"]);
    }

    /// Expected orders computed by running shared.ts's seededShuffle in Node.
    #[test]
    fn shuffle_matches_the_web_app() {
        let words = ["alpha", "beta", "gamma", "delta", "epsilon", "zeta"];
        assert_eq!(
            super::seeded_shuffle(&words, "exr_k3j9x2"),
            ["beta", "epsilon", "alpha", "delta", "zeta", "gamma"]
        );
        assert_eq!(super::seeded_shuffle(&["one", "two", "three"], "ünïcode-seed"), ["one", "three", "two"]);
    }
}
