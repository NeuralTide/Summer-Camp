//! A course's claims and archived sources (native addition: the web app
//! only reaches these through hovers on lesson text).

use crate::app::{Action, CampApp};
use crate::style::{self, css};
use camp_theme::color;
use camp_ui::{
    button::{Button, Size, Variant},
    card::{card, notice},
    icon::Icon,
    shell::{page, pagehead},
    text::eyebrow,
};
use gpui::{Context, Div, HighlightStyle, StyledText, div, prelude::*};

fn faint(text: impl Into<gpui::SharedString>, size: f32) -> Div {
    div()
        .text_size(css(size))
        .text_color(style::color(color::INK_FAINT))
        .child(text.into())
}

fn back(id: &str, label: &str, action: Action, cx: &Context<CampApp>) -> Button {
    Button::new(gpui::ElementId::Name(id.to_owned().into()), label.to_owned())
        .size(Size::Sm)
        .variant(Variant::Flat)
        .icon(Icon::ChevronRight, 14.0)
        .on_click(cx.listener(move |this, _, w, cx| this.dispatch(action.clone(), w, cx)))
}

impl CampApp {
    pub fn sources(&self, id: &str, cx: &Context<Self>) -> Div {
        let Some(course) = self.engine.as_ref().and_then(|e| e.course(id).ok()) else {
            return page(Some(900.0), false).child(notice(false).child("This course no longer exists."));
        };
        let archives = self.engine.as_ref().map(|e| e.store.get_archives(id)).unwrap_or_default();
        let mut stack = div().flex().flex_col().gap(css(16.0));
        if course.claims.is_empty() {
            stack = stack.child(notice(true).child(
                "This course records no claims from its sources. Treat what it says as unverified AI-written material.",
            ));
        } else {
            let mut list = card().child(eyebrow(format!("Claims · {}", course.claims.len())).mb(css(6.0)));
            let count = course.claims.len();
            for (i, claim) in course.claims.iter().enumerate() {
                let title = archives
                    .iter()
                    .find(|a| a.url == claim.source_url)
                    .map(|a| a.title.clone())
                    .unwrap_or_else(|| claim.source_url.clone());
                let (cid, claim_id) = (course.id.clone(), claim.id.clone());
                list = list.child(
                    div()
                        .id(("claim", i))
                        .py(css(12.0))
                        .px(css(4.0))
                        .cursor_pointer()
                        .rounded(style::len(camp_theme::radius::SM))
                        .hover(|s| s.bg(style::color(color::PAPER)))
                        .when(i + 1 < count, |d| {
                            d.border_b(camp_ui::style::bw(1.0)).border_color(style::color(color::BORDER_SOFT))
                        })
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.dispatch(Action::SourceClaim(cid.clone(), claim_id.clone()), w, cx)
                        }))
                        .child(div().text_size(css(14.0)).child(claim.text.clone()))
                        .child(faint(format!("“{}”", claim.quote), 13.0).mt(css(4.0)))
                        .child(faint(title, 12.0).mt(css(4.0))),
                );
            }
            stack = stack.child(list);
        }
        let mut pages = card().child(eyebrow(format!("Archived pages · {}", archives.len())).mb(css(6.0)));
        if archives.is_empty() {
            pages = pages.child(faint("Nothing archived yet. Use Archive sources on the course's About tab.", 13.0));
        }
        for (i, a) in archives.iter().enumerate() {
            let url = a.url.clone();
            pages = pages.child(
                div()
                    .py(css(10.0))
                    .child(div().font_weight(gpui::FontWeight::SEMIBOLD).text_size(css(14.0)).child(a.title.clone()))
                    .child(
                        div()
                            .id(("archive-url", i))
                            .text_size(css(12.0))
                            .text_color(style::color(color::ACCENT_TEXT))
                            .underline()
                            .cursor_pointer()
                            .on_click(move |_, _, cx| cx.open_url(&url))
                            .child(a.url.clone()),
                    )
                    .child(if a.ok {
                        faint(format!("{} characters kept", a.text.chars().count()), 12.0)
                    } else {
                        div()
                            .text_size(css(12.0))
                            .text_color(style::color(color::WRONG))
                            .child(a.failure.clone().unwrap_or_else(|| "Couldn't be archived.".into()))
                    }),
            );
        }
        stack = stack.child(pages);
        page(Some(900.0), false)
            .child(div().mb(css(10.0)).child(back("sources-back", "Back to course", Action::Open(id.to_owned()), cx)))
            .child(pagehead(course.title.clone(), "Sources & claims", Some("What this course rests on, and the pages behind it.".into())))
            .child(stack)
    }

    pub fn source_claim(&self, id: &str, claim_id: &str, cx: &Context<Self>) -> Div {
        let engine = self.engine.as_ref();
        let course = engine.and_then(|e| e.course(id).ok());
        let Some(claim) = course.as_ref().and_then(|c| c.claims.iter().find(|c| c.id == claim_id)) else {
            return page(Some(900.0), false).child(notice(false).child("That claim no longer exists."));
        };
        let archive = engine.and_then(|e| {
            e.store
                .get_archives(id)
                .into_iter()
                .find(|a| a.ok && a.url == claim.source_url)
        });
        let mut stack = div().flex().flex_col().gap(css(16.0)).child(
            card()
                .child(eyebrow("Claim").mb(css(8.0)))
                .child(div().text_size(css(15.5)).child(claim.text.clone()))
                .child(faint(format!("“{}”", claim.quote), 13.5).mt(css(8.0))),
        );
        match archive {
            Some(a) => {
                let hit = camp_core::locate_quote(&a.text, &claim.quote, None);
                // A window of context around the quote, cut on char boundaries.
                let (start, end) = match hit {
                    Some(h) => {
                        let mut s = h.start.saturating_sub(800);
                        while !a.text.is_char_boundary(s) {
                            s += 1;
                        }
                        let mut e = (h.end + 800).min(a.text.len());
                        while !a.text.is_char_boundary(e) {
                            e -= 1;
                        }
                        (s, e)
                    }
                    None => (0, a.text.len().min(2000)),
                };
                let mut end = end;
                while !a.text.is_char_boundary(end) {
                    end -= 1;
                }
                let excerpt = a.text[start..end].to_owned();
                let mark = color::SUN.mix(color::PAPER, 0.62);
                let highlights = hit.map(|h| {
                    (
                        (h.start - start)..(h.end - start),
                        HighlightStyle {
                            background_color: Some(style::color(mark)),
                            color: Some(style::color(color::INK)),
                            ..Default::default()
                        },
                    )
                });
                stack = stack.child(
                    card()
                        .child(eyebrow(a.title.clone()).mb(css(10.0)))
                        .child(
                            div()
                                .text_size(css(14.5))
                                .line_height(gpui::relative(1.72))
                                .text_color(style::color(color::INK_SOFT))
                                .child(StyledText::new(excerpt).with_highlights(highlights)),
                        )
                        .child(faint(
                            if hit.is_some() {
                                "The highlighted words were found in the archived copy of this page."
                            } else {
                                "The quote could not be found in the archived copy — treat this claim with care."
                            },
                            12.0,
                        )
                        .mt(css(12.0))),
                );
            }
            None => {
                stack = stack.child(notice(true).child("The page behind this claim isn't archived."));
            }
        }
        page(Some(900.0), false)
            .child(div().mb(css(10.0)).child(back("claim-back", "All sources", Action::Sources(id.to_owned()), cx)))
            .child(stack)
    }
}
