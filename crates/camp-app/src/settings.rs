//! Settings, ported from `packages/ui/src/screens/SettingsScreen.tsx`.
//!
//! Every control saves as it changes, as the web app does; only the custom
//! command waits for its Save button. Voice and sound are native additions
//! and get their own card under the TS ones.

use crate::app::{Action, CampApp, ConfigChange};
use crate::style::css;
use camp_theme::color;
use camp_ui::{
    button::Size,
    card::card,
    controls::{Checkbox, Select, field, field_label},
    markdown::inline,
    overlay::Menu,
    pill::{Status, dot, option_chip, status_pill},
    shell::{page, pagehead},
    text::eyebrow,
};
use gpui::{Context, Div, SharedString, div, prelude::*};

fn faint(text: &str, size: f32) -> Div {
    inline(text, color::INK_FAINT).text_size(css(size))
}

impl CampApp {
    /// The driver that will actually run, resolving "auto" the way the
    /// engine does, so model and effort choices are ones its CLI accepts.
    fn active_driver(&self) -> Option<&camp_harness::DriverStatus> {
        self.drivers
            .iter()
            .find(|d| d.id == self.config.driver)
            .or_else(|| self.drivers.iter().find(|d| d.available && d.supports_mcp))
    }

    fn chip(
        &self,
        id: impl Into<SharedString>,
        text: impl Into<SharedString>,
        pressed: bool,
        action: Action,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        option_chip(text, pressed, false)
            .id(gpui::ElementId::Name(id.into()))
            .cursor_pointer()
            .when(!pressed, |d| {
                d.hover(|s| {
                    s.text_color(crate::style::color(color::INK))
                        .border_color(crate::style::color(color::INK_FAINT))
                })
            })
            .on_click(cx.listener(move |this, _, w, cx| this.dispatch(action.clone(), w, cx)))
    }

    /// `Row` in SettingsScreen.tsx: a checkbox beside a label and detail.
    fn toggle_row(
        &self,
        id: &'static str,
        label: &str,
        detail: &str,
        checked: bool,
        change: fn(bool) -> ConfigChange,
        cx: &Context<Self>,
    ) -> Div {
        let toggle = cx.listener(move |this, value: &bool, w, cx| {
            this.dispatch(Action::Config(change(*value)), w, cx)
        });
        div()
            .flex()
            .gap(css(14.0))
            .items_start()
            .py(css(10.0))
            .child(
                div()
                    .mt(css(3.0))
                    .child(Checkbox::new(id, checked).on_toggle(move |v, w, cx| toggle(&v, w, cx))),
            )
            .child(
                div()
                    .flex_1()
                    .child(label.to_owned())
                    .child(faint(detail, 12.5)),
            )
    }

    fn harness_card(&self, cx: &Context<Self>) -> Div {
        let active = self.active_driver();
        let active_name = active.map(|d| d.name.clone());
        let models = active.and_then(|d| d.models.clone()).unwrap_or_default();
        let efforts = active.and_then(|d| d.efforts.clone()).unwrap_or_default();

        let mut rows = div().flex().flex_col();
        let count = self.drivers.len();
        for (i, d) in self.drivers.iter().enumerate() {
            let ready = d.available && d.supports_mcp;
            let mut info = div().flex_1().min_w_0().child(
                div().flex().gap(css(4.0)).child(d.name.clone()).children(
                    d.version
                        .as_ref()
                        .map(|v| div().text_color(crate::style::color(color::INK_FAINT)).child(format!("· {v}"))),
                ),
            );
            if !d.available {
                info = info.child(faint(&format!("Not found. Install: `{}`", d.install), 12.0));
            } else if !d.supports_mcp
                && let Some(detail) = &d.detail
            {
                info = info.child(faint(detail, 12.0));
            }
            rows = rows.child(
                div()
                    .flex()
                    .items_center()
                    .gap(css(11.0))
                    .py(css(12.0))
                    .text_size(css(14.0))
                    .when(i + 1 < count, |r| {
                        r.border_b(camp_ui::style::bw(1.0))
                            .border_color(crate::style::color(color::BORDER_SOFT))
                    })
                    .child(dot(ready))
                    .child(info)
                    .when(ready && self.config.driver == d.id, |r| {
                        r.child(status_pill(Status::Ready, "Active"))
                    }),
            );
        }

        // The preferred-driver select and its menu.
        let mut options: Vec<(String, String)> = vec![("auto".into(), "Auto (first available)".into())];
        options.extend(self.drivers.iter().map(|d| (d.id.clone(), d.name.clone())));
        let current = options
            .iter()
            .position(|(id, _)| *id == self.config.driver)
            .unwrap_or(0);
        let ids: Vec<String> = options.iter().map(|(id, _)| id.clone()).collect();
        let pick = cx.listener(move |this, i: &usize, w, cx| {
            this.driver_menu = false;
            this.dispatch(Action::Config(ConfigChange::Driver(ids[*i].clone())), w, cx)
        });
        let select = div()
            .relative()
            .child(
                Select::new("driver-select", options[current].1.clone())
                    .focused(self.driver_menu)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.driver_menu = !this.driver_menu;
                        cx.notify();
                    })),
            )
            .when(self.driver_menu, |d| {
                d.child(
                    Menu::new("driver-menu", options.iter().map(|(_, n)| n.clone()))
                        .selected(current)
                        .on_pick(move |i, w, cx| pick(&i, w, cx)),
                )
            });

        let name = active_name.clone().unwrap_or_else(|| "this harness".into());
        let model_help = if models.is_empty() {
            format!(
                "Spelled the way the driver's own CLI expects it. Summer Camp passes it straight through as `--model` and never talks to a provider itself, and {name} doesn't advertise its model names, so there's nothing to offer here. Leave it empty to use whatever the CLI defaults to."
            )
        } else {
            format!(
                "Read off {name}'s own `--help`, so the list follows the CLI you have installed rather than one baked in here. A name it hasn't advertised still works — type it in."
            )
        };
        let mut model = div()
            .flex()
            .flex_col()
            .gap(css(7.0))
            .mt(css(16.0))
            .child(field_label("Model"))
            .child(faint(&model_help, 12.5).mt(css(-3.0)).mb(css(3.0)));
        if !models.is_empty() {
            let mut tray = div().flex().flex_wrap().gap(css(6.0)).mb(css(8.0)).child(self.chip(
                "model-default",
                "Default",
                self.config.model.is_empty(),
                Action::Config(ConfigChange::Model(String::new())),
                cx,
            ));
            for (i, m) in models.iter().enumerate() {
                tray = tray.child(self.chip(
                    format!("model-{i}"),
                    m.clone(),
                    self.config.model == *m,
                    Action::Config(ConfigChange::Model(m.clone())),
                    cx,
                ));
            }
            model = model.child(tray);
        }
        model = model.child(self.fields["model"].clone());

        let mut card = card()
            .child(eyebrow("Authoring harness").mb(css(4.0)))
            .child(
                faint(
                    "Summer Camp is harness-agnostic — it shells out to whichever agent CLI you already have installed and signed in.",
                    13.0,
                )
                .mb(css(14.0)),
            )
            .child(rows)
            .child(field("Preferred driver", select).mt(css(16.0)))
            .child(model);
        if !efforts.is_empty() {
            let mut tray = div().flex().flex_wrap().gap(css(6.0)).child(self.chip(
                "effort-default",
                "Default",
                self.config.effort.is_empty(),
                Action::Config(ConfigChange::Effort(String::new())),
                cx,
            ));
            for (i, e) in efforts.iter().enumerate() {
                tray = tray.child(self.chip(
                    format!("effort-{i}"),
                    e.clone(),
                    self.config.effort == *e,
                    Action::Config(ConfigChange::Effort(e.clone())),
                    cx,
                ));
            }
            card = card.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(css(7.0))
                    .mt(css(16.0))
                    .child(field_label("Effort"))
                    .child(
                        faint(
                            &format!(
                                "How hard {name} thinks before it answers. Higher is slower and costs more; it mostly pays off on the planning pass, where one bad outline shapes every lesson after it."
                            ),
                            12.5,
                        )
                        .mt(css(-3.0))
                        .mb(css(3.0)),
                    )
                    .child(tray),
            );
        }
        card
    }

    fn command_card(&self, cx: &Context<Self>) -> Div {
        card()
            .child(eyebrow("Custom command").mb(css(4.0)))
            .child(
                faint(
                    "Point Summer Camp at any other agent CLI. Use `{prompt}` for the prompt text (omit it to send the prompt on stdin) and `{mcp}` for the MCP server config as inline JSON.",
                    13.0,
                )
                .mb(css(14.0)),
            )
            .child(self.fields["command"].clone())
            .child(
                div().mt(css(10.0)).child(
                    self.button(
                        "save-command",
                        if self.command_saved { "Saved" } else { "Save" },
                        Action::SaveCommand,
                        cx,
                    )
                    .size(Size::Sm),
                ),
            )
    }

    fn learning_card(&self, cx: &Context<Self>) -> Div {
        card()
            .child(eyebrow("Learning").mb(css(14.0)))
            .child(self.toggle_row(
                "hearts",
                "Unlimited hearts",
                "Practice without losing hearts on wrong answers.",
                self.config.unlimited_hearts,
                ConfigChange::Hearts,
                cx,
            ))
            .child(self.toggle_row(
                "grading",
                "Double-check short answers with the model",
                "Free-text answers get an offline heuristic grade instantly, then an LLM pass confirms it.",
                self.config.llm_grading,
                ConfigChange::Grading,
                cx,
            ))
            .child(self.toggle_row(
                "sound",
                "Sound effects",
                "Short cues for answers, streaks and finished lessons.",
                !self.sfx.is_muted(),
                ConfigChange::Sound,
                cx,
            ))
            .child(field("Daily XP goal", self.fields["goal"].clone()).mt(css(16.0)))
            .child(
                field("Parallel authoring workers", self.fields["concurrency"].clone())
                    .mt(css(16.0))
                    .child(faint(
                        "How many lessons a course build writes at once. Higher is faster but noisier.",
                        12.0,
                    )),
            )
    }

    fn voice_card(&self, cx: &Context<Self>) -> Div {
        card()
            .child(eyebrow("Voice").mb(css(4.0)))
            .child(
                faint(
                    "Optional local speech-to-text, text-to-speech and a local model for live tutoring. Without a local model, voice uses your agent CLI at higher latency. Stored in `voice.json` beside your courses.",
                    13.0,
                )
                .mb(css(14.0)),
            )
            .child(self.fields["voice"].clone())
            .child(
                div()
                    .flex()
                    .gap(css(10.0))
                    .mt(css(10.0))
                    .child(
                        self.button("discover-voice", "Find local services", Action::DiscoverVoice, cx)
                            .size(Size::Sm),
                    )
                    .child(
                        self.button("save-voice", "Save", Action::SaveSettings, cx)
                            .size(Size::Sm),
                    ),
            )
    }

    /// A developer tool row: title, detail, optional status line, button.
    fn dev_row(&self, title: &str, detail: &str, status: Option<Div>, button: impl IntoElement) -> Div {
        div()
            .flex()
            .gap(css(14.0))
            .items_start()
            .py(css(10.0))
            .child(
                div()
                    .flex_1()
                    .child(title.to_owned())
                    .child(faint(detail, 12.5))
                    .children(status),
            )
            .child(button)
    }

    fn developer_card(&self, cx: &Context<Self>) -> Div {
        let mut card = card().child(eyebrow("Developer").mb(css(14.0))).child(self.toggle_row(
            "dev-mode",
            "Developer mode",
            "Adds tools for working on Summer Camp itself. Nothing here affects a normal install.",
            self.config.dev_mode,
            ConfigChange::DevMode,
            cx,
        ));
        if !self.config.dev_mode {
            return card;
        }
        let error = |which: &str| {
            self.dev_error
                .as_ref()
                .filter(|(w, _)| w == which)
                .map(|(_, e)| {
                    div()
                        .mt(css(6.0))
                        .text_size(css(12.5))
                        .text_color(crate::style::color(color::WRONG))
                        .child(e.clone())
                })
        };
        let made = self.fixture_title.as_ref().map(|t| {
            faint(
                &format!("Created “{t}” — open it and read the lesson, then hover the paragraphs."),
                12.5,
            )
            .mt(css(6.0))
        });
        card = card.child(self.dev_row(
            "Create source-check test course",
            "One lesson, one exercise, one archived source. Its notes contain a word-for-word paragraph, a reworded one, and one that appears in no source — so all three states are visible at once. Costs nothing to make.",
            made.or_else(|| error("fixture")),
            self.button(
                "fixture",
                if self.fixture_title.is_some() { "Create another" } else { "Create" },
                Action::Fixture,
                cx,
            )
            .size(Size::Sm),
        ));
        let probe = div()
            .flex()
            .flex_col()
            .child(
                faint(
                    "Runs a real build on a topic you choose, capped at a single unit and a single lesson, with research on. Watch the build log to see the agent archive its sources, record claims, and get quotes rejected. This spends usage.",
                    12.5,
                )
                .mb(css(8.0)),
            )
            .child(self.fields["probe"].clone())
            .children(error("probe"));
        card.child(
            div()
                .flex()
                .gap(css(14.0))
                .items_start()
                .py(css(10.0))
                .child(div().flex_1().child("One-lesson research test").child(probe))
                .child(self.button("probe", "Build", Action::Probe, cx).size(Size::Sm)),
        )
        .child(
            div().pt(css(10.0)).child(
                self.button("refill", "Refill hearts", Action::Refill, cx)
                    .size(Size::Sm),
            ),
        )
    }

    pub fn settings(&self, cx: &Context<Self>) -> Div {
        page(Some(620.0), false)
            .child(pagehead("Summer Camp", "Settings", None))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(css(16.0))
                    .child(self.harness_card(cx))
                    .child(self.command_card(cx))
                    .child(self.learning_card(cx))
                    .child(self.voice_card(cx))
                    .child(self.developer_card(cx))
                    .child(faint(
                        &format!("Data: `{}`", camp_core::store::default_data_dir().display()),
                        12.0,
                    )),
            )
    }
}
