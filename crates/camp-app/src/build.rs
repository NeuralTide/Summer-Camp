//! Course setup as a conversation, ported from
//! `packages/ui/src/screens/BuildScreen.tsx`.
//!
//! The agent drives it: each turn sends the whole transcript and gets back
//! prose plus, optionally, tappable replies or a finished setup. Nothing is
//! created until the setup card's button is pressed.

use crate::app::{Action, Background, CampApp, Page};
use crate::style::{self, css};
use camp_core::{CourseLevel, CurationMode, LessonKind, PlanLesson, PlanUnit};
use camp_engine::{
    authoring::RunOverrides,
    interview::Ready,
    prompts::{ChatRole, ChatTurn},
};
use camp_theme::{Rgba, color, font, radius};
use camp_ui::{
    button::{Button, Size, Variant},
    card::{Plank, notice, setup_card},
    controls::spinner,
    icon::{Icon, icon},
    markdown::{inline, markdown_compact},
    pill::{option_chip, suggestion_pill},
    shell::page,
    text::{Tracked, eyebrow},
};
use gpui::{AnimationExt, Context, Div, SharedString, Timer, div, prelude::*};
use std::time::Duration;

const SUGGESTIONS: [(&str, &str, u32); 6] = [
    ("Science", "How ferrofluids work", 0x769826),
    ("History", "The French Revolution", 0xffde4e),
    ("Math", "Bayesian statistics", 0xa1cb35),
    ("Games", "Chess openings", 0xff9d4d),
    ("CS", "How compilers work", 0x769826),
    ("AI", "How transformers work", 0x769826),
];

/// What the agent is doing while you wait. Rotating copy shows a working
/// request is live; a fixed "Thinking…" reads as a stall.
const THINKING_VERBS: [&str; 20] = [
    "Whittling",
    "Kindling",
    "Foraging",
    "Scouting ahead",
    "Reading the map",
    "Tying knots",
    "Stoking the fire",
    "Gathering kindling",
    "Blazing the trail",
    "Checking the compass",
    "Pitching the tent",
    "Sharpening the axe",
    "Following tracks",
    "Fetching water",
    "Counting rings",
    "Skipping stones",
    "Toasting marshmallows",
    "Charting the route",
    "Lashing poles",
    "Portaging",
];
const VERB_ROTATE: Duration = Duration::from_millis(2600);

/// The interview's state. Reset whenever the Build screen is opened afresh,
/// as the web screen's state is on remount.
#[derive(Default)]
pub struct Interview {
    pub turns: Vec<ChatTurn>,
    pub suggest: Vec<String>,
    pub ready: Option<Ready>,
    pub thinking: bool,
    pub building: bool,
    pub error: Option<String>,
    pub show_options: bool,
    /// Tray choices; start from the saved config.
    pub driver: String,
    pub model: String,
    pub effort: String,
    pub verb: usize,
    /// Bumped per wait so a stale rotation task stops itself.
    pub wait: u64,
    pub drift: Drift,
    pub tray: TraySlide,
}

/// `.tray` sliding through `.tray-slot`: `transform` from its own height
/// plus 34px out of view to 0, over 0.28s. The panel measures itself, since
/// GPUI has no percentage transforms.
pub struct TraySlide {
    tween: std::cell::Cell<camp_ui::motion::Tween>,
    height: std::rc::Rc<std::cell::Cell<f32>>,
}

impl Default for TraySlide {
    fn default() -> Self {
        Self {
            tween: std::cell::Cell::new(camp_ui::motion::Tween::new(0.0, 280, camp_ui::motion::Curve::App)),
            height: Default::default(),
        }
    }
}

impl TraySlide {
    /// Open without the slide, for a screen that starts with the tray out.
    pub fn snap_open(&self) {
        let mut t = self.tween.get();
        t.snap(1.0);
        self.tween.set(t);
    }
}

/// `.suggestions__track`'s marquee: one copy of the list every 48s, from
/// `translateX(-50%)` to 0, paused under the pointer. GPUI has no percentage
/// transforms, so the track measures itself each frame and the offset is
/// taken from the last width.
#[derive(Default)]
pub struct Drift {
    elapsed: std::cell::Cell<Duration>,
    last: std::rc::Rc<std::cell::Cell<Option<std::time::Instant>>>,
    hovered: std::rc::Rc<std::cell::Cell<bool>>,
    width: std::rc::Rc<std::cell::Cell<f32>>,
}

impl Drift {
    const PERIOD: Duration = Duration::from_secs(48);

    /// The track's left offset now, in pixels.
    fn offset(&self) -> f32 {
        let now = std::time::Instant::now();
        // A long gap means the row was off screen; the web remounts it and
        // starts over, which is also what a pause this long should look like.
        match self.last.get() {
            Some(last) if now - last > Duration::from_secs(1) => self.elapsed.set(Duration::ZERO),
            Some(last) if !self.hovered.get() => self.elapsed.set(self.elapsed.get() + (now - last)),
            _ => {}
        }
        self.last.set(Some(now));
        let phase = (self.elapsed.get().as_secs_f32() / Self::PERIOD.as_secs_f32()).fract();
        -self.width.get() / 2.0 * (1.0 - phase)
    }
}

impl Interview {
    pub fn new(config: &camp_core::AppConfig) -> Self {
        Self {
            driver: config.driver.clone(),
            model: config.model.clone(),
            effort: config.effort.clone(),
            ..Default::default()
        }
    }

    /// Only what differs from the config is sent, as in the TS screen.
    pub fn overrides(&self, config: &camp_core::AppConfig) -> RunOverrides {
        RunOverrides {
            driver: (self.driver != "auto").then(|| self.driver.clone()),
            model: (self.model != config.model).then(|| self.model.clone()),
            effort: (self.effort != config.effort).then(|| self.effort.clone()),
        }
    }
}

fn level_label(level: CourseLevel) -> &'static str {
    match level {
        CourseLevel::Beginner => "Beginner",
        CourseLevel::Intermediate => "Intermediate",
        CourseLevel::Advanced => "Advanced",
    }
}

fn curation_label(mode: CurationMode) -> &'static str {
    match mode {
        CurationMode::Auto => "Built end to end",
        CurationMode::Review => "Outline for review first",
        CurationMode::Manual => "You write the outline",
    }
}

impl CampApp {
    fn build_driver(&self) -> Option<&camp_harness::DriverStatus> {
        let chosen = &self.interview.driver;
        self.drivers.iter().find(|d| d.id == *chosen).or_else(|| {
            self.drivers
                .iter()
                .find(|d| d.supports_mcp && d.available)
        })
    }

    fn none_available(&self) -> bool {
        !self.drivers.is_empty() && self.drivers.iter().all(|d| !d.available || !d.supports_mcp)
    }

    /// Send one learner turn. The learner's message stays in the transcript
    /// on failure, so retrying replays it rather than needing it retyped.
    pub fn interview_send(&mut self, text: String, cx: &mut Context<Self>) {
        let message = text.trim().to_owned();
        let started = !self.interview.turns.is_empty();
        if message.is_empty() || self.interview.thinking || (self.none_available() && !started) {
            return;
        }
        let Some(engine) = self.engine.clone() else {
            return;
        };
        self.fields["topic"].update(cx, |f, cx| f.set_text("", cx));
        let i = &mut self.interview;
        i.turns.push(ChatTurn {
            role: ChatRole::User,
            text: message,
        });
        i.suggest.clear();
        i.ready = None;
        i.error = None;
        i.thinking = true;
        i.wait += 1;
        // Each wait opens on a different word, then advances in order.
        i.verb = (std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos() as usize)
            .unwrap_or(0))
            % THINKING_VERBS.len();
        let wait = i.wait;
        cx.spawn(async move |this, cx| {
            loop {
                Timer::after(VERB_ROTATE).await;
                let live = this
                    .update(cx, |this, cx| {
                        let live = this.interview.thinking && this.interview.wait == wait;
                        if live {
                            this.interview.verb = (this.interview.verb + 1) % THINKING_VERBS.len();
                            cx.notify();
                        }
                        live
                    })
                    .unwrap_or(false);
                if !live {
                    break;
                }
            }
        })
        .detach();
        let turns = i.turns.clone();
        let overrides = i.overrides(&self.config);
        let tx = self.tx.clone();
        let cancel = camp_voice::CancellationToken::new();
        self.runtime.spawn(async move {
            let result = engine
                .interview(&turns, &overrides, cancel)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(Background::Interview(result));
        });
        cx.notify();
    }

    pub fn interview_reply(
        &mut self,
        result: Result<camp_engine::interview::InterviewReply, String>,
    ) {
        let i = &mut self.interview;
        i.thinking = false;
        match result {
            Ok(reply) => {
                i.turns.push(ChatTurn {
                    role: ChatRole::Assistant,
                    text: reply.text,
                });
                i.suggest = reply.suggest;
                i.ready = reply.ready;
            }
            Err(e) => i.error = Some(e),
        }
    }

    /// The setup card's button: the only thing on this screen that spends.
    pub fn interview_build(&mut self) -> camp_engine::error::Result<()> {
        let Some(ready) = self.interview.ready.clone() else {
            return Ok(());
        };
        if self.interview.building {
            return Ok(());
        }
        let engine = self.engine()?;
        self.interview.building = true;
        self.interview.error = None;
        let result = (|| {
            let course = engine.create_course(
                &ready.topic,
                ready.level,
                ready.build_config.clone(),
                ready.curation,
            )?;
            if ready.curation == CurationMode::Manual {
                // No agent runs yet: the shell gets one starter unit and the
                // learner lands in the outline editor.
                engine.plan(
                    &course.id,
                    camp_core::CoursePlan {
                        title: ready.title.clone(),
                        description: String::new(),
                        level: ready.level,
                        color: course.color.clone(),
                        units: vec![PlanUnit {
                            title: "Unit 1".into(),
                            description: String::new(),
                            lessons: vec![PlanLesson {
                                title: "Lesson 1".into(),
                                objective: String::new(),
                                kind: LessonKind::Concept,
                                blueprint: None,
                            }],
                        }],
                        sources: vec![],
                    },
                )?;
                engine.update(&course.id, |c| {
                    c.status = camp_core::CourseStatus::Reviewing;
                    Ok(())
                })?;
            } else {
                let _guard = self.runtime.enter();
                engine.start_build_focused(
                    &course.id,
                    None,
                    false,
                    ready.focus.clone(),
                    self.interview.overrides(&self.config),
                )?;
            }
            Ok::<_, camp_engine::error::EngineError>(course)
        })();
        self.interview.building = false;
        match result {
            Ok(course) => {
                self.interview = crate::build::Interview::new(&self.config);
                self.page = Page::Course(course.id);
                Ok(())
            }
            Err(e) => {
                self.interview.error = Some(e.to_string());
                Ok(())
            }
        }
    }

    fn tray_chip(
        &self,
        id: impl Into<SharedString>,
        text: impl Into<SharedString>,
        pressed: bool,
        disabled: bool,
        set: impl Fn(&mut crate::build::Interview) + 'static,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        option_chip(text, pressed, false)
            .id(gpui::ElementId::Name(id.into()))
            .when(disabled, |d| d.opacity(0.4))
            .when(!disabled, |d| {
                d.cursor_pointer()
                    .when(!pressed, |d| {
                        d.hover(|s| {
                            s.text_color(style::color(color::INK))
                                .border_color(style::color(color::INK_FAINT))
                        })
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        set(&mut this.interview);
                        cx.notify();
                    }))
            })
    }

    fn build_tray(&self, cx: &Context<Self>) -> Div {
        let i = &self.interview;
        let active = self.build_driver();
        let models = active.and_then(|d| d.models.clone()).unwrap_or_default();
        let efforts = active.and_then(|d| d.efforts.clone()).unwrap_or_default();
        let mut drivers = div().flex().flex_wrap().gap(css(6.0)).child(self.tray_chip(
            "tray-auto",
            "Auto",
            i.driver == "auto",
            false,
            |i| i.driver = "auto".into(),
            cx,
        ));
        for d in &self.drivers {
            let id = d.id.clone();
            drivers = drivers.child(self.tray_chip(
                format!("tray-driver-{}", d.id),
                d.name.clone(),
                i.driver == d.id,
                !d.available || !d.supports_mcp,
                move |i| i.driver = id.clone(),
                cx,
            ));
        }
        let label = |t: &str| eyebrow(t.to_owned()).mt(css(12.0)).mb(css(6.0));
        let mut tray = div().child(drivers).child(label("Model"));
        if !models.is_empty() {
            let mut group = div().flex().flex_wrap().gap(css(6.0)).child(self.tray_chip(
                "tray-model-default",
                "Default",
                i.model.is_empty(),
                false,
                |i| i.model.clear(),
                cx,
            ));
            for (n, m) in models.iter().enumerate() {
                let value = m.clone();
                group = group.child(self.tray_chip(
                    format!("tray-model-{n}"),
                    m.clone(),
                    i.model == *m,
                    false,
                    move |i| i.model = value.clone(),
                    cx,
                ));
            }
            tray = tray.child(group);
        }
        tray = tray.child(div().mt(css(6.0)).text_size(css(13.0)).child(self.fields["build-model"].clone()));
        if !efforts.is_empty() {
            let mut group = div().flex().flex_wrap().gap(css(6.0)).child(self.tray_chip(
                "tray-effort-default",
                "Default",
                i.effort.is_empty(),
                false,
                |i| i.effort.clear(),
                cx,
            ));
            for (n, e) in efforts.iter().enumerate() {
                let value = e.clone();
                group = group.child(self.tray_chip(
                    format!("tray-effort-{n}"),
                    e.clone(),
                    i.effort == *e,
                    false,
                    move |i| i.effort = value.clone(),
                    cx,
                ));
            }
            tray = tray.child(label("Effort")).child(group);
        }
        tray.child(
            div()
                .mt(css(12.0))
                .text_size(css(11.5))
                .text_color(style::color(color::INK_FAINT))
                .child("Length, level and research are settled in the conversation."),
        )
    }

    fn composer(&self, started: bool, cx: &Context<Self>) -> Div {
        let i = &self.interview;
        let active = self.build_driver();
        let efforts = active.and_then(|d| d.efforts.clone()).unwrap_or_default();
        let mut chip_text = vec![
            active.map(|d| d.name.clone()).unwrap_or_else(|| "No harness".into()),
            if i.model.is_empty() { "default".into() } else { i.model.clone() },
        ];
        if !efforts.is_empty() {
            chip_text.push(if i.effort.is_empty() { "default".into() } else { i.effort.clone() });
        }
        let open = i.show_options;
        let mut chip = div()
            .id("composer-chip")
            .flex()
            .items_center()
            .gap(css(6.0))
            .py(css(6.0))
            .px(css(12.0))
            .rounded(style::len(radius::PILL))
            .border(camp_ui::style::bw(1.5))
            .font_family(font::MONO)
            .text_size(css(10.5))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .cursor_pointer()
            .when(open, |c| {
                c.text_color(style::color(color::INK))
                    .border_color(style::color(color::INK_FAINT))
                    .bg(style::color(color::CREAM))
            })
            .when(!open, |c| {
                c.text_color(style::color(color::INK_SOFT))
                    .border_color(style::color(color::BORDER_SOFT))
                    .bg(style::color(color::PAPER))
                    .hover(|s| {
                        s.text_color(style::color(color::INK))
                            .border_color(style::color(color::INK_FAINT))
                            .bg(style::color(color::CREAM))
                    })
            })
            .on_click(cx.listener(|this, _, _, cx| {
                this.interview.show_options = !this.interview.show_options;
                cx.notify();
            }))
            .child(icon(Icon::Gear, 13.0));
        for (n, part) in chip_text.into_iter().enumerate() {
            if n > 0 {
                chip = chip.child(div().text_color(style::color(color::INK_FAINT)).child(Tracked::new("·", 0.06)));
            }
            chip = chip.child(Tracked::upper(part, 0.06));
        }
        let draft_empty = self.field("topic", cx).trim().is_empty();
        let can_send = !draft_empty && !i.thinking && !(self.none_available() && !started);
        let send = Button::new("composer-send", if i.thinking { "…" } else { "↑" })
            .variant(Variant::Primary)
            .size(Size::RoundSm)
            .disabled(!can_send)
            .on_click(cx.listener(|this, _, _, cx| {
                let text = this.field("topic", cx);
                this.interview_send(text, cx);
            }));
        let composer = Plank::default()
            .el()
            .w_full()
            .pt(css(14.0))
            .px(css(16.0))
            .pb(css(18.0))
            .child(div().text_size(css(15.0)).child(self.fields["topic"].clone()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(css(8.0))
                    .mt(css(10.0))
                    .child(chip)
                    .child(div().flex_1())
                    .child(send),
            );
        // The tray hangs off the composer: below it before the chat starts,
        // above it once the composer sits at the bottom of the chat.
        let wrap = div().relative().w_full().max_w(css(640.0)).child(composer);
        // Follow the open state; the panel stays mounted until it is away.
        let mut tween = i.tray.tween.get();
        tween.set(if open { 1.0 } else { 0.0 });
        i.tray.tween.set(tween);
        let shown = tween.value();
        if shown <= 0.0 && !tween.is_animating() {
            return wrap;
        }
        let height = i.tray.height.clone();
        let animating = tween.is_animating();
        // Parked by its full height plus 34px, so the ledge and cast leave too.
        // Unmeasured (the first frame it exists), it waits out of sight.
        let measured = i.tray.height.get();
        let travel = if measured <= 0.0 {
            1.0e5
        } else {
            (measured + f32::from(css(34.0))) * (1.0 - shown)
        };
        let mut panel = Plank::default()
            .el()
            .relative()
            .pt(css(22.0))
            .px(css(16.0))
            .pb(css(14.0))
            .child(self.build_tray(cx))
            .child(
                gpui::canvas(
                    move |bounds, window, _| {
                        height.set(f32::from(bounds.size.height));
                        if animating {
                            window.request_animation_frame();
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            );
        // The slot: overlapping the composer by 10px, widened and padded so
        // its clip leaves room for the shadow.
        let slot = div().absolute().left(css(-18.0)).right(css(-18.0)).px(css(18.0)).overflow_hidden();
        let slot = if started {
            // Mirrored above a composer docked at the foot of the chat: no
            // ledge, the shadow cast upward.
            panel = panel
                .top(gpui::px(travel))
                .border_b(gpui::px(0.0))
                .rounded_b(gpui::px(0.0))
                .shadow(camp_ui::style::shadows(&[camp_ui::style::sh(0.0, -7.0, 18.0, color::INK.with_alpha(0.15))]));
            slot.bottom(gpui::relative(1.0)).mb(css(-10.0)).pt(css(24.0))
        } else {
            panel = panel.top(gpui::px(-travel)).border_t(gpui::px(0.0)).rounded_t(gpui::px(0.0));
            slot.top(gpui::relative(1.0)).mt(css(-10.0)).pb(css(24.0))
        };
        wrap.child(slot.child(panel))
    }

    fn bubble(&self, turn: &ChatTurn) -> Div {
        chat_bubble(turn.role == ChatRole::Assistant, &turn.text)
    }
}

/// `.chat__bubble`: the agent's markdown on a plank, the learner's plain
/// text on ink. Shared by the interview and the home tutor.
pub fn chat_bubble(agent: bool, text: &str) -> Div {
    {
        let turn_text = text.to_owned();
        let body = if agent {
            Plank::default()
                .depth(camp_ui::card::Depth::Sm)
                .el()
                .max_w(relative_pct(0.86))
                .py(css(11.0))
                .px(css(15.0))
                .child(markdown_compact(&turn_text))
        } else {
            div()
                .max_w(relative_pct(0.86))
                .py(css(11.0))
                .px(css(15.0))
                .rounded(style::len(radius::LG))
                .bg(style::color(color::INK))
                .text_color(style::color(color::PAPER))
                .text_size(css(14.5))
                .line_height(gpui::relative(1.55))
                .child(turn_text)
        };
        div()
            .flex()
            .when(agent, |r| r.justify_start())
            .when(!agent, |r| r.justify_end())
            .child(body)
    }
}

impl CampApp {
    fn setup(&self, ready: &Ready, cx: &Context<Self>) -> Div {
        let bc = &ready.build_config;
        let mut facts = vec![
            ("Level", level_label(ready.level).to_owned()),
            ("Size", format!("up to {} units × {} lessons", bc.max_units, bc.max_lessons_per_unit)),
            ("Exercises", format!("up to {} per lesson", bc.max_exercises_per_lesson)),
            (
                "Research",
                if bc.skip_research {
                    "Model knowledge only".into()
                } else {
                    format!("Web, up to {} sources", bc.max_sources)
                },
            ),
            ("Mode", curation_label(ready.curation).to_owned()),
        ];
        if let Some(focus) = &ready.focus {
            facts.push(("Focus", focus.clone()));
        }
        // `repeat(auto-fit, minmax(190px, 1fr))` in a ~600px card: 3 columns.
        let mut grid = div().flex().flex_col().gap(css(10.0)).mb(css(18.0));
        for row in facts.chunks(3) {
            let mut r = div().flex().gap(css(18.0));
            for (label, value) in row {
                r = r.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .font_family(font::MONO)
                                .text_size(css(10.0))
                                .text_color(style::color(color::INK_FAINT))
                                .child(Tracked::upper(*label, 0.08)),
                        )
                        .child(div().mt(css(2.0)).text_size(css(13.5)).child(value.clone())),
                );
            }
            for _ in row.len()..3 {
                r = r.child(div().flex_1());
            }
            grid = grid.child(r);
        }
        setup_card(color::ACCENT)
            .text_left()
            .child(eyebrow("Ready to build"))
            .child(
                div()
                    .font_family(font::DISPLAY)
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_size(css(18.0))
                    .mt(css(6.0))
                    .mb(css(14.0))
                    .line_height(gpui::relative(1.18))
                    .child(ready.title.clone()),
            )
            .child(grid)
            .child(
                Button::new(
                    "build-it",
                    if self.interview.building {
                        "Starting…"
                    } else if ready.curation == CurationMode::Manual {
                        "Create outline"
                    } else {
                        "Build it"
                    },
                )
                .variant(Variant::Primary)
                .size(Size::Lg)
                .disabled(self.interview.building)
                .on_click(cx.listener(|this, _, w, cx| this.dispatch(Action::BuildIt, w, cx))),
            )
    }

    pub fn build_screen(&self, cx: &Context<Self>) -> Div {
        let i = &self.interview;
        let started = !i.turns.is_empty();
        let mut create = div().flex().flex_col().items_center().w_full();

        if !started {
            let offset = i.drift.offset();
            let (width, hovered) = (i.drift.width.clone(), i.drift.hovered.clone());
            let mut pills = div()
                .relative()
                .left(gpui::px(offset))
                .flex()
                .flex_none()
                .gap(css(10.0))
                .pt(css(5.0))
                .px(css(2.0))
                .pb(css(8.0))
                .child(
                    gpui::canvas(
                        move |bounds, window, _| {
                            width.set(f32::from(bounds.size.width));
                            if !hovered.get() {
                                window.request_animation_frame();
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .size_full(),
                );
            // Twice, so at -50% the second copy sits where the first began.
            for (n, (badge, title, accent)) in SUGGESTIONS.iter().chain(SUGGESTIONS.iter()).enumerate() {
                let title = title.to_string();
                pills = pills.child(
                    suggestion_pill(Rgba::rgb(*accent), *badge, title.clone())
                        .id(("suggestion", n))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| this.interview_send(title.clone(), cx))),
                );
            }
            create = create
                .justify_center()
                .min_h(css(500.0))
                .text_center()
                .child(
                    div()
                        .font_family(font::DISPLAY)
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_size(css(26.0))
                        .mb(css(8.0))
                        .line_height(gpui::relative(1.18))
                        .child("What do you want to learn?"),
                )
                .child(
                    div()
                        .text_color(style::color(color::INK_SOFT))
                        .mb(css(28.0))
                        .child("Tell it what you're curious about. It'll ask a couple of questions, then build the course."),
                )
                .child(
                    // `.suggestions`: clipped to the column, both edges faded
                    // over 36px (the web mask-image).
                    div()
                        .id("suggestions")
                        .on_hover({
                            let (hovered, last) = (i.drift.hovered.clone(), i.drift.last.clone());
                            move |h, window, _| {
                                hovered.set(*h);
                                // Resume from here, not from when the clock last ran.
                                last.set(Some(std::time::Instant::now()));
                                window.refresh();
                            }
                        })
                        .flex()
                        .relative()
                        .w_full()
                        .overflow_hidden()
                        .mb(css(22.0))
                        .child(pills)
                        .child(
                            div().absolute().left_0().top_0().bottom_0().w(css(36.0)).bg(gpui::linear_gradient(
                                90.0,
                                gpui::linear_color_stop(style::color(color::PAPER), 0.0),
                                gpui::linear_color_stop(style::color(color::PAPER.with_alpha(0.0)), 1.0),
                            )),
                        )
                        .child(
                            div().absolute().right_0().top_0().bottom_0().w(css(36.0)).bg(gpui::linear_gradient(
                                90.0,
                                gpui::linear_color_stop(style::color(color::PAPER.with_alpha(0.0)), 0.0),
                                gpui::linear_color_stop(style::color(color::PAPER), 1.0),
                            )),
                        ),
                );
        } else {
            let mut feed = div()
                .id("interview-feed")
                .w_full()
                .max_w(css(640.0))
                .flex()
                .flex_col()
                .gap(css(14.0))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .justify_end()
                .pt(css(4.0))
                .px(css(16.0))
                .pb(css(12.0))
                .children(i.turns.iter().map(|t| self.bubble(t)));
            if i.thinking {
                feed = feed.child(
                    div().flex().justify_start().child(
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
                            .child(spinner("thinking", 16.0))
                            .child(format!("{}…", THINKING_VERBS[i.verb])),
                    ),
                );
            }
            if let Some(ready) = &i.ready {
                feed = feed.child(self.setup(ready, cx));
            }
            create = create.flex_1().min_h_0().justify_end().child(feed);
        }

        if !i.suggest.is_empty() && !i.thinking {
            let mut replies = div()
                .flex()
                .flex_wrap()
                .gap(css(8.0))
                .justify_center()
                .w_full()
                .max_w(css(640.0))
                .mb(css(12.0));
            for (n, s) in i.suggest.iter().enumerate() {
                let text = s.clone();
                replies = replies.child(
                    div()
                        .id(("reply", n))
                        .py(css(8.0))
                        .px(css(15.0))
                        .rounded(style::len(radius::PILL))
                        .border(camp_ui::style::bw(1.5))
                        .border_color(style::color(color::ACCENT.mix(color::BORDER_SOFT, 0.45)))
                        .bg(style::color(color::PAPER_RAISED))
                        .shadow(style::shadows(&camp_theme::shadow::STICKER_SM))
                        .text_size(css(13.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| this.interview_send(text.clone(), cx)))
                        .child(s.clone()),
                );
            }
            create = create.child(replies);
        }

        create = if started {
            // `composer-dock`: drops the last 30px into its place at the foot.
            create.child(self.composer(started, cx).relative().with_animation(
                "composer-dock",
                gpui::Animation::new(Duration::from_millis(340)).with_easing(|t| camp_ui::motion::Curve::App.at(t)),
                |el, t| el.top(css(-30.0 * (1.0 - t))),
            ))
        } else {
            create.child(self.composer(started, cx))
        };

        if self.none_available() {
            create = create.child(
                notice(false).max_w(css(640.0)).mt(css(16.0)).text_left().child(inline(
                    "No agent CLI capable of authoring was found. Install Claude Code (`npm i -g @anthropic-ai/claude-code`) or another supported harness, then reload.",
                    Rgba::rgb(0x8a2c23),
                )),
            );
        }
        if let Some(error) = &i.error {
            create = create.child(
                notice(false)
                    .max_w(css(640.0))
                    .mt(css(16.0))
                    .text_left()
                    .child(error.clone()),
            );
        }

        let page = page(Some(900.0), false);
        if started {
            // `.page--chat`: a fixed-height column whose feed scrolls on its own.
            page.h_full().pb(css(20.0)).overflow_hidden().child(create)
        } else {
            page.child(create)
        }
    }
}

fn relative_pct(f: f32) -> gpui::DefiniteLength {
    gpui::relative(f)
}
