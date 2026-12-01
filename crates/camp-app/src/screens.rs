use crate::{
    app::{Action, CampApp, Page},
    style::{self, css},
};
use camp_core::{SessionKind, session::PlayableKind};
use camp_theme::{color, font};
use camp_ui::{
    button::Variant,
    card::card,

    markdown::markdown,
    shell::{Route, Shell, Sidebar},
};
use gpui::{AnyElement, Context, Div, FontWeight, Window, div, prelude::*};
fn title(text: impl Into<gpui::SharedString>) -> Div {
    div()
        .font_family(font::DISPLAY)
        .font_weight(FontWeight(600.0))
        .text_size(css(26.0))
        .child(text.into())
}
fn paragraph(text: impl Into<gpui::SharedString>) -> Div {
    div()
        .text_size(css(15.5))
        .line_height(gpui::relative(1.6))
        .child(text.into())
}
fn row() -> Div {
    div().flex().flex_wrap().items_center().gap(css(12.0))
}
fn stack() -> Div {
    div().flex().flex_col().gap(css(18.0))
}
impl CampApp {
    pub fn screen(&self, cx: &Context<Self>) -> AnyElement {
        // Ported screens lay out their own `.page`; the rest share the
        // default 900px column until they are ported.
        match &self.page {
            Page::Nav(Route::Settings) => return self.settings(cx).into_any_element(),
            Page::Nav(Route::Library) => return self.library(cx).into_any_element(),
            Page::Nav(Route::Profile) => return self.profile(cx).into_any_element(),
            Page::Nav(Route::Transfer) => return self.transfer(cx).into_any_element(),
            Page::Nav(Route::Build) => return self.build_screen(cx).into_any_element(),
            Page::Course(id) => return self.course_screen(id, cx).into_any_element(),
            _ => {}
        }
        camp_ui::shell::page(Some(900.0), false)
            .child(div().flex().flex_col().gap(css(18.0)).child(self.legacy_screen(cx)))
            .into_any_element()
    }
    fn legacy_screen(&self, cx: &Context<Self>) -> AnyElement {
        match &self.page{
            Page::Nav(Route::Home)=>self.home(cx).into_any_element(),
            Page::Nav(Route::Library)=>unreachable!("handled in screen()"),
            Page::Nav(Route::Build)=>unreachable!("handled in screen()"),
            Page::Nav(Route::Transfer)=>unreachable!("handled in screen()"),
            Page::Nav(Route::Profile)=>unreachable!("handled in screen()"),
            Page::Nav(Route::Settings)=>unreachable!("handled in screen()"),
            Page::Course(_)=>unreachable!("handled in screen()"),
            Page::Outline(id)=>stack().child(title("Review the outline")).child(paragraph("Edit the unit and lesson titles, objectives, and blueprints below, then save before authoring begins."))
                .child(self.fields["outline"].clone()).child(row().child(self.button("save-outline","Save outline",Action::SaveOutline(id.clone()),cx)).child(self.button("cancel-outline","Back",Action::Open(id.clone()),cx))).into_any_element(),
            Page::Player=>unreachable!("rendered full-screen"),
            Page::Results=>self.results(cx).into_any_element(),
            Page::Sources(id)=>self.sources(id,cx).into_any_element(),
            Page::Lecture=>{let mut page=stack();if let Some(lecture)=&self.lecture{page=page.child(lecture.clone());}page.into_any_element()},
            Page::Widget=>{let mut page=stack().child(title("Interactive lesson")).child(self.button("reset-widget","Reset",Action::ResetWidget,cx));if let Some(widget)=&self.widget{page=page.child(widget.clone());}page.into_any_element()},
            Page::SourceClaim(id,claim)=>self.source_claim(id,claim,cx).into_any_element(),
        }
    }
    fn home(&self, cx: &Context<Self>) -> Div {
        let mut page = stack()
            .child(title("Welcome back"))
            .child(
                row()
                    .child(
                        card()
                            .child(title(format!("{} XP", self.progress.xp)))
                            .child(paragraph("Earned through practice")),
                    )
                    .child(
                        card()
                            .child(title(format!(
                                "{} day streak",
                                self.progress.streak.current
                            )))
                            .child(paragraph(format!(
                                "Best: {} days",
                                self.progress.streak.longest
                            ))),
                    )
                    .child(
                        card()
                            .child(title(format!("{} hearts", self.progress.hearts)))
                            .child(paragraph("Regenerate as you take a break")),
                    ),
            )
            .child(self.button(
                "new-course",
                "Learn something new",
                Action::Nav(Route::Build),
                cx,
            ));
        for course in self.courses.iter().take(3) {
            page = page.child(self.course_tile(course, cx));
        }
        page.child(self.button(
            "open-widget",
            "Open interactive widget",
            Action::OpenWidget,
            cx,
        ))
        .child(self.chat_panel(cx))
    }
    fn course_tile(&self, c: &camp_core::store::CourseSummary, cx: &Context<Self>) -> Div {
        card()
            .child(title(c.title.clone()))
            .child(paragraph(c.description.clone()))
            .child(paragraph(format!(
                "{} of {} lessons written · {:?}",
                c.authored_count, c.lesson_count, c.status
            )))
            .child(
                row()
                    .mt(css(12.0))
                    .child(self.button(
                        format!("open-{}", c.id),
                        "Open course",
                        Action::Open(c.id.clone()),
                        cx,
                    ))
                    .child(self.button(
                        format!("export-{}", c.id),
                        "Export",
                        Action::Export(c.id.clone()),
                        cx,
                    )),
            )
    }
    pub fn chat_panel(&self, cx: &Context<Self>) -> Div {
        let mut panel = card().child(title("Tutor"));
        for (role, text) in &self.messages {
            panel = panel.child(
                div()
                    .mt(css(14.0))
                    .child(paragraph(role.clone()).font_weight(FontWeight(600.0)))
                    .child(markdown(text)),
            );
        }
        panel = panel.child(self.fields["chat"].clone());
        panel = panel.child(
            row()
                .child(self.button(
                    "voice",
                    if self.listening {
                        "Stop microphone"
                    } else {
                        "Microphone"
                    },
                    Action::Voice,
                    cx,
                ))
                .child(self.button("speak", "Read aloud", Action::Speak, cx)),
        );
        panel.child(if self.busy {
            self.button("stop-chat", "Stop", Action::StopChat, cx)
        } else {
            self.button("send-chat", "Send", Action::Chat, cx)
        })
    }
    pub fn exercise_controls(
        &self,
        p: &crate::app::Playing,
        ex: &camp_core::session::PlayableExercise,
        cx: &Context<Self>,
    ) -> Div {
        let mut page = div().flex().flex_col().gap(css(12.0));
        let answered = p.feedback.is_some();
        match &ex.kind {
            PlayableKind::MultipleChoice { choices } | PlayableKind::MultiSelect { choices } => {
                for (i, choice) in choices.iter().enumerate() {
                    page = page.child(
                        self.button(
                            format!("choice-{i}"),
                            format!(
                                "{} {}",
                                if p.selected.contains(&i) {
                                    "●"
                                } else {
                                    "○"
                                },
                                choice
                            ),
                            Action::Select(i),
                            cx,
                        )
                        .disabled(answered),
                    );
                }
            }
            PlayableKind::TrueFalse => {
                page = page.child(
                    row()
                        .child(
                            self.button(
                                "true",
                                if p.selected.contains(&0) {
                                    "● True"
                                } else {
                                    "True"
                                },
                                Action::Select(0),
                                cx,
                            )
                            .disabled(answered),
                        )
                        .child(
                            self.button(
                                "false",
                                if p.selected.contains(&1) {
                                    "● False"
                                } else {
                                    "False"
                                },
                                Action::Select(1),
                                cx,
                            )
                            .disabled(answered),
                        ),
                );
            }
            PlayableKind::FillBlank { word_bank, .. } => {
                if let Some(bank) = word_bank {
                    page = page.child(paragraph(format!("Word bank: {}", bank.join(" · "))));
                }
                for input in &self.answer_inputs {
                    page = page.child(input.clone());
                }
            }
            PlayableKind::ShortAnswer { min_words } => {
                page = page.child(paragraph(format!("Use at least {min_words} words.")));
                for input in &self.answer_inputs {
                    page = page.child(input.clone());
                }
            }
            PlayableKind::MatchPairs { lefts, rights } => {
                for (i, left) in lefts.iter().enumerate() {
                    let mut options = row().child(paragraph(left.clone()));
                    for (j, right) in rights.iter().enumerate() {
                        options = options.child(
                            self.button(
                                format!("pair-{i}-{j}"),
                                format!(
                                    "{} {}",
                                    if p.pairings[i] == Some(j) {
                                        "●"
                                    } else {
                                        "○"
                                    },
                                    right
                                ),
                                Action::Pair(i, j),
                                cx,
                            )
                            .disabled(answered),
                        );
                    }
                    page = page.child(options);
                }
            }
            PlayableKind::OrderSequence { .. } => {
                for (i, item) in p.ordering.iter().enumerate() {
                    page = page.child(
                        row()
                            .child(paragraph(format!("{}. {item}", i + 1)))
                            .child(
                                self.button(format!("up-{i}"), "↑", Action::Move(i, true), cx)
                                    .disabled(answered || i == 0),
                            )
                            .child(
                                self.button(format!("down-{i}"), "↓", Action::Move(i, false), cx)
                                    .disabled(answered || i + 1 == p.ordering.len()),
                            ),
                    );
                }
            }
            PlayableKind::Categorize { categories, items } => {
                for (i, item) in items.iter().enumerate() {
                    let mut options = row().child(paragraph(item.clone()));
                    for (j, category) in categories.iter().enumerate() {
                        options = options.child(
                            self.button(
                                format!("category-{i}-{j}"),
                                format!(
                                    "{} {}",
                                    if p.categories[i] == Some(j) {
                                        "●"
                                    } else {
                                        "○"
                                    },
                                    category
                                ),
                                Action::Category(i, j),
                                cx,
                            )
                            .disabled(answered),
                        );
                    }
                    page = page.child(options);
                }
            }
            PlayableKind::Flashcard { back } => {
                if p.revealed {
                    page = page.child(card().child(markdown(back))).child(
                        row()
                            .child(
                                self.button(
                                    "again",
                                    "Again",
                                    Action::Rate(camp_core::grading::SelfRating::Again),
                                    cx,
                                )
                                .disabled(answered),
                            )
                            .child(
                                self.button(
                                    "hard",
                                    "Hard",
                                    Action::Rate(camp_core::grading::SelfRating::Hard),
                                    cx,
                                )
                                .disabled(answered),
                            )
                            .child(
                                self.button(
                                    "good",
                                    "Good",
                                    Action::Rate(camp_core::grading::SelfRating::Good),
                                    cx,
                                )
                                .disabled(answered),
                            )
                            .child(
                                self.button(
                                    "easy",
                                    "Easy",
                                    Action::Rate(camp_core::grading::SelfRating::Easy),
                                    cx,
                                )
                                .disabled(answered),
                            ),
                    );
                } else {
                    page = page.child(self.button("reveal", "Reveal answer", Action::Reveal, cx));
                }
            }
        }
        page
    }
    fn results(&self, cx: &Context<Self>) -> Div {
        let Some(result) = &self.completion else {
            return paragraph("No completed session");
        };
        let mut page = stack()
            .child(title(if result.perfect {
                "Perfect session!"
            } else if result.passed {
                "Session complete"
            } else {
                "Keep practising"
            }))
            .child(
                card()
                    .child(title(format!(
                        "{:.0}% · {} XP",
                        result.score * 100.0,
                        result.xp_awarded
                    )))
                    .child(paragraph(format!(
                        "{} of {} correct · {} knowledge gaps",
                        result.correct_count, result.total, result.dont_know_count
                    ))),
            )
            .child(paragraph(format!(
                "Focus next: {}",
                if result.weak_tags.is_empty() {
                    "No weak tags in this session".into()
                } else {
                    result.weak_tags.join(", ")
                }
            )));
        for note in &result.reflection_notes {
            page = page.child(card().child(paragraph(note.clone())));
        }
        if let Some(id) = &self.last_course {
            page = page.child(
                row()
                    .child(self.button(
                        "back-course",
                        "Back to course",
                        Action::Open(id.clone()),
                        cx,
                    ))
                    .child(self.button(
                        "practise-again",
                        "Practise",
                        Action::Start(id.clone(), None, SessionKind::Practice),
                        cx,
                    )),
            );
        }
        page
    }
    pub fn sourced_notes(
        &self,
        id: &str,
        lesson_id: Option<&str>,
        notes: &str,
        cx: &Context<Self>,
    ) -> Div {
        let course = self.engine.as_ref().and_then(|e| e.course(id).ok());
        let lesson = course
            .as_ref()
            .and_then(|c| lesson_id.and_then(|id| c.find_lesson(id).map(|(_, l)| l)));
        let mut panel = card();
        for (i, block) in notes.split("\n\n").enumerate() {
            let prose = camp_core::prose_blocks(block);
            let keys: Vec<_> = prose.iter().map(|p| camp_core::provenance_key(p)).collect();
            let citations: Vec<_> = lesson
                .into_iter()
                .flat_map(|l| &l.citations)
                .filter(|citation| keys.contains(&citation.block))
                .collect();
            let mut content = div().mt(css(10.0)).child(markdown(block));
            for (j, citation) in citations.iter().enumerate() {
                content = content.child(
                    self.button(
                        format!("cite-{i}-{j}"),
                        format!("Source · {:?}", citation.support),
                        Action::SourceClaim(id.into(), citation.claim_id.clone()),
                        cx,
                    )
                    .variant(Variant::Ghost),
                );
            }
            panel = panel.child(content);
        }
        panel
    }
    fn source_claim(&self, id: &str, claim_id: &str, cx: &Context<Self>) -> Div {
        let Some(engine) = &self.engine else {
            return paragraph("Store unavailable");
        };
        let Ok(course) = engine.course(id) else {
            return paragraph("Course missing");
        };
        let Some(claim) = course.claims.iter().find(|c| c.id == claim_id) else {
            return paragraph("Claim no longer exists");
        };
        let mut page = stack()
            .child(title("Check this claim"))
            .child(self.button(
                "back-source-claim",
                "Back to lesson",
                Action::BackToPlayer,
                cx,
            ))
            .child(
                card()
                    .child(paragraph(claim.text.clone()))
                    .child(paragraph(format!("Source: {}", claim.source_url))),
            );
        if let Some(archive) = engine
            .store
            .get_archives(id)
            .into_iter()
            .find(|a| a.ok && a.url == claim.source_url)
            && let Some(hit) = camp_core::locate_quote(&archive.text, &claim.quote, None) {
                let mut start = hit.start.saturating_sub(600);
                while !archive.text.is_char_boundary(start) {
                    start += 1;
                }
                let mut end = (hit.end + 600).min(archive.text.len());
                while !archive.text.is_char_boundary(end) {
                    end -= 1;
                }
                page = page.child(
                    card()
                        .child(title(archive.title))
                        .child(paragraph(archive.text[start..hit.start].to_owned()))
                        .child(
                            paragraph(archive.text[hit.start..hit.end].to_owned())
                                .bg(style::color(color::SUN))
                                .p(css(8.0)),
                        )
                        .child(paragraph(archive.text[hit.end..end].to_owned())),
                );
            }
        page
    }
    fn sources(&self, id: &str, cx: &Context<Self>) -> Div {
        let Some(engine) = &self.engine else {
            return paragraph("Store unavailable");
        };
        let course = match engine.course(id) {
            Ok(c) => c,
            Err(e) => return paragraph(e.to_string()),
        };
        let mut page = stack()
            .child(title("Sources & provenance"))
            .child(self.button(
                "back-sources",
                "Back to course",
                Action::Open(id.into()),
                cx,
            ))
            .child(markdown(&course.research_notes));
        if course.claims.is_empty() {
            page=page.child(paragraph("This course has no verified source claims. Treat its content as unverified AI-generated material."));
        }
        for claim in &course.claims {
            page = page.child(
                card()
                    .child(paragraph(format!("{} · {}", claim.id, claim.text)))
                    .child(paragraph(format!("“{}”", claim.quote)))
                    .child(paragraph(claim.source_url.clone())),
            );
        }
        for archive in engine.store.get_archives(id) {
            let mut panel = card().child(title(archive.title.clone()));
            let url = archive.url.clone();
            panel = panel.child(
                div()
                    .id(gpui::SharedString::from(format!("url-{}", archive.id)))
                    .cursor_pointer()
                    .text_color(style::color(color::OLIVE))
                    .on_click(move |_, _, cx| cx.open_url(&url))
                    .child(archive.url),
            );
            if archive.ok {
                panel = panel.child(paragraph(
                    archive.text.chars().take(16000).collect::<String>(),
                ));
            } else {
                panel = panel.child(paragraph(
                    archive
                        .failure
                        .unwrap_or_else(|| "Archive unavailable".into()),
                ));
            }
            page = page.child(panel);
        }
        page
    }
}
impl gpui::Render for CampApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let route = match &self.page {
            Page::Nav(route) => *route,
            Page::Course(_)
            | Page::Player
            | Page::Results
            | Page::Outline(_)
            | Page::Sources(_)
            | Page::SourceClaim(_, _)
            | Page::Widget
            | Page::Lecture => Route::Library,
        };
        // The player covers the whole window, sidebar included, as in the web app.
        if self.page == Page::Player {
            return self.player_screen(cx).into_any_element();
        }
        let handler = cx.listener(|this, route: &Route, window, cx| {
            this.dispatch(Action::Nav(*route), window, cx)
        });
        let sidebar = Sidebar::new()
            .current(route)
            .on_select(move |route, window, cx| handler(&route, window, cx));
        let mut content = div().flex().flex_col().min_w_0();
        let banners: Vec<_> = self
            .error
            .iter()
            .map(|e| camp_ui::card::notice(false).child(e.clone()))
            .chain(
                self.notice
                    .iter()
                    .map(|n| camp_ui::card::notice(true).child(n.clone())),
            )
            .collect();
        if !banners.is_empty() {
            content = content.child(
                camp_ui::shell::page(Some(900.0), false)
                    .pb(css(0.0))
                    .gap(css(10.0))
                    .children(banners),
            );
        }
        content = content.child(self.screen(cx));
        Shell::new(sidebar).child(content).into_any_element()
    }
}
