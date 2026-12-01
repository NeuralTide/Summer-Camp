//! Lesson notes with their sources, ported from
//! `packages/ui/src/components/SourcedNotes.tsx`: paragraphs that rest on an
//! archived source are framed on hover and open the source beside the lesson.
//!
//! The web viewer shows the archived page itself in a sandboxed iframe. The
//! native viewer shows the archive's readable text with the quote marked,
//! which is the web app's own fallback when no page markup was kept.

use crate::app::CampApp;
use crate::style::{self, css};
use camp_core::SupportLevel;
use camp_engine::provenance::BlockSource;
use camp_theme::{Rgba, color, font};
use camp_ui::{
    button::{Button, Size, Variant},
    icon::{Icon, icon},
    markdown::markdown_with,
    text::Tracked,
};
use gpui::{Context, Div, HighlightStyle, StyledText, div, prelude::*};

fn badge_text(hit: &BlockSource) -> String {
    let pct = (hit.score * 100.0).round();
    if !hit.verified {
        return format!("Possible match · {pct}%");
    }
    match hit.support {
        SupportLevel::Quoted => "Quotes the source".into(),
        SupportLevel::Restated => format!("Restates the source · {pct}% of its wording"),
        SupportLevel::Asserted => "Cited, not quoted".into(),
    }
}

fn footer_text(hit: &BlockSource) -> &'static str {
    if !hit.verified {
        return "Matched by comparing the lesson against this page. Nobody declared this citation — treat it as a lead, not a source.";
    }
    match hit.support {
        SupportLevel::Quoted => "The highlighted quote was found in this page before the lesson was saved. This paragraph repeats it almost word for word.",
        SupportLevel::Restated => "The highlighted quote was found in this page before the lesson was saved. This paragraph puts it in other words, and most of its wording traces back here.",
        SupportLevel::Asserted => "The highlighted quote was found in this page before the lesson was saved. The author linked this paragraph to it, but the two share little wording — read both and judge for yourself.",
    }
}

/// `.viewer__badge--quoted|restated|asserted` colours.
fn badge(hit: &BlockSource) -> Div {
    let (bg, fg, border) = match hit.support {
        SupportLevel::Quoted => (color::OLIVE.mix(color::PAPER, 0.82), color::PAPER, None),
        SupportLevel::Restated => (color::SUN.mix(color::PAPER, 0.45), color::INK.mix(color::EMBER, 0.75), None),
        SupportLevel::Asserted => (color::CREAM_DEEP, color::INK_FAINT, Some(color::CREAM_DEEPER)),
    };
    div()
        .flex_none()
        .py(css(2.0))
        .px(css(9.0))
        .rounded(css(999.0))
        .bg(style::color(bg))
        .text_color(style::color(fg))
        .text_size(css(11.0))
        .font_weight(gpui::FontWeight::BOLD)
        .when_some(border, |d, b| d.border(camp_ui::style::bw(1.0)).border_color(style::color(b)))
        .child(Tracked::upper(badge_text(hit), 0.02))
}

impl CampApp {
    /// Cache the open lesson's provenance; called after anything that may
    /// have started a session.
    pub fn ensure_provenance(&mut self) {
        let Some(p) = &self.playing else {
            self.provenance = None;
            return;
        };
        let Some(lesson) = p.session.lesson_id.clone() else {
            self.provenance = None;
            return;
        };
        if self.provenance.as_ref().is_some_and(|(id, _)| *id == lesson) {
            return;
        }
        let course = p.session.course_id.clone();
        self.viewer = None;
        // A new lesson starts a new conversation with its tutor.
        self.lesson_messages.clear();
        self.provenance = self
            .engine
            .as_ref()
            .and_then(|e| e.lesson_provenance(&course, &lesson).ok())
            .map(|prov| (lesson, prov));
    }

    /// The reading page's notes, with sourced paragraphs marked.
    pub fn lesson_notes(&self, notes: &str, cx: &Context<Self>) -> Div {
        let Some((_, prov)) = &self.provenance else {
            return camp_ui::markdown::markdown(notes);
        };
        let open_key = self.viewer.as_ref().map(|v| v.key.clone());
        let body = markdown_with(notes, |i, text, el| {
            let key = camp_core::provenance_key(text);
            let Some(hit) = prov.blocks.get(&key) else { return el };
            let (line, fill) = match hit.support {
                SupportLevel::Asserted => (color::INK_FAINT.with_alpha(0.6), None),
                _ => (color::OLIVE.with_alpha(0.55), Some(color::SUN.with_alpha(0.12))),
            };
            let open = open_key.as_ref() == Some(&key);
            let dashed = hit.support == SupportLevel::Restated;
            let hit = hit.clone();
            let frame = |d: gpui::Stateful<Div>, on: bool| {
                let d = d.border_color(style::color(if on { line } else { Rgba(0) }));
                match (on, fill) {
                    (true, Some(f)) => d.bg(style::color(f)),
                    _ => d,
                }
            };
            let el = div()
                .id(("sourced", i))
                .mx(css(-10.0))
                .px(css(8.0))
                .rounded(css(10.0))
                .border(camp_ui::style::bw(2.0))
                .when(dashed, |d| d.border_dashed())
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.open_source(hit.clone());
                    cx.notify();
                }))
                .child(el);
            let el = frame(el, open).hover(move |s| {
                let s = s.border_color(style::color(line));
                match fill {
                    Some(f) => s.bg(style::color(f)),
                    None => s,
                }
            });
            el.into_any_element()
        });
        let cited = prov.blocks.len();
        let summary = if cited == prov.prose_count {
            "Every paragraph is cited — hover one to open its source.".to_owned()
        } else {
            format!(
                "{cited} of {} paragraph{} {} — hover one to check it.",
                prov.prose_count,
                if prov.prose_count == 1 { "" } else { "s" },
                if prov.verified { "cited by the author" } else { "matched to a source after the fact" }
            )
        };
        let mut notes = div().child(body);
        if cited > 0 {
            notes = notes.child(
                div()
                    .flex()
                    .items_center()
                    .gap(css(6.0))
                    .mt(css(26.0))
                    .text_size(css(12.5))
                    .text_color(style::color(color::INK_FAINT))
                    .child(icon(Icon::Info, 13.0))
                    .child(summary),
            );
        }
        notes
    }

    pub fn open_source(&mut self, hit: BlockSource) {
        let course = self.playing.as_ref().map(|p| p.session.course_id.clone());
        self.viewer_text = course.and_then(|c| {
            self.engine.as_ref().and_then(|e| {
                e.store
                    .get_archives(&c)
                    .into_iter()
                    .find(|a| a.id == hit.source_id)
                    .map(|a| a.text)
            })
        });
        self.viewer = Some(hit);
    }

    /// `.viewer`: the archived source, docked to the left of the lesson.
    pub fn source_viewer(&self, width: gpui::DefiniteLength, cx: &Context<Self>) -> Option<Div> {
        let hit = self.viewer.as_ref()?;
        let page: gpui::AnyElement = match &self.viewer_text {
            None => div()
                .text_color(style::color(color::INK_FAINT))
                .child("That source is no longer archived.")
                .into_any_element(),
            Some(text) => {
                let mark = color::SUN.mix(color::PAPER, 0.62);
                let highlights = hit
                    .highlight
                    .filter(|(s, e)| s < e && *e <= text.len() && text.is_char_boundary(*s) && text.is_char_boundary(*e))
                    .map(|(s, e)| {
                        (
                            s..e,
                            HighlightStyle {
                                background_color: Some(style::color(mark)),
                                color: Some(style::color(color::INK)),
                                ..Default::default()
                            },
                        )
                    });
                StyledText::new(text.clone())
                    .with_highlights(highlights)
                    .into_any_element()
            }
        };
        let url = hit.source_url.clone();
        Some(
            div()
                .w(width)
                .h_full()
                .flex_none()
                .flex()
                .flex_col()
                .overflow_hidden()
                .bg(style::color(color::PAPER))
                .rounded_r(css(18.0))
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
                        .py(css(16.0))
                        .px(css(18.0))
                        .bg(style::color(color::CREAM))
                        .border_b(camp_ui::style::bw(1.0))
                        .border_color(style::color(color::CREAM_DEEPER))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(css(4.0))
                                .flex_1()
                                .min_w_0()
                                .child(badge(hit))
                                .child(
                                    div()
                                        .font_family(font::DISPLAY)
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_size(css(15.0))
                                        .child(hit.source_title.clone()),
                                )
                                .child(
                                    div()
                                        .id("viewer-url")
                                        .text_size(css(12.0))
                                        .text_color(style::color(color::INK_FAINT))
                                        .whitespace_nowrap()
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .cursor_pointer()
                                        .on_click(move |_, _, cx| cx.open_url(&url))
                                        .child(hit.source_url.clone()),
                                ),
                        )
                        .child(
                            Button::new("viewer-close", "")
                                .variant(Variant::Ghost)
                                .size(Size::Icon)
                                .icon(Icon::Cross, 16.0)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.viewer = None;
                                    cx.notify();
                                })),
                        ),
                )
                .child(
                    div()
                        .id("viewer-page")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .py(css(22.0))
                        .px(css(26.0))
                        .text_size(css(14.5))
                        .line_height(gpui::relative(1.72))
                        .text_color(style::color(color::INK_SOFT))
                        .child(page),
                )
                .child(
                    div()
                        .py(css(12.0))
                        .px(css(18.0))
                        .text_size(css(12.0))
                        .text_color(style::color(color::INK_FAINT))
                        .border_t(camp_ui::style::bw(1.0))
                        .border_color(style::color(color::CREAM_DEEPER))
                        .child(footer_text(hit)),
                ),
        )
    }
}
