use camp_core::store::{AppConfig, default_data_dir};
use camp_core::{
    Answer, Progress, Session, SessionKind,
    time,
};
use camp_engine::{
    AnswerResult, Completion, Engine,
    error::{EngineError, Result},
    prompts::{ChatRole, ChatTurn},
};
use camp_sfx::{Cue, Sfx};
use camp_ui::{
    button::Button,
    input::{Chrome, TextInput},
    shell::Route,
};
use gpui::{App, Context, Entity, PathPromptOptions, Timer, Window, prelude::*};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Clone, PartialEq)]
pub enum Page {
    Nav(Route),
    Course(String),
    Player,
    Results,
    Sources(String),
    SourceClaim(String, String),
    Widget,
    Lecture,
}
/// One saved-as-you-go setting. Settings patch the config the moment a
/// control changes, as the web app's `patch` does.
#[derive(Clone)]
pub enum ConfigChange {
    Driver(String),
    Model(String),
    Effort(String),
    Hearts(bool),
    Grading(bool),
    Sound(bool),
    DevMode(bool),
}
#[derive(Clone)]
pub enum Action {
    Config(ConfigChange),
    SaveCommand,
    Fixture,
    Probe,
    OpenWidget,
    ResetWidget,
    Nav(Route),
    Open(String),
    Start(String, Option<String>, SessionKind),
    /// Course, lesson ids (None = whole course), adaptive, question count.
    Quiz(String, Option<Vec<String>>, bool, usize),
    BuildIt,
    Resume(String, bool),
    Cancel(String),
    Delete(String),
    ConfirmDelete(String),
    Import,
    Export(String),
    ExportLesson(String, String),
    ImportLesson(String, String),
    SaveSettings,
    DiscoverVoice,
    NotesDone,
    Check,
    DontKnow,
    Next,
    Chat,
    /// Send this text to the tutor (a starter question).
    Ask(String),
    StopChat,
    Voice,
    Speak,
    Sources(String),
    SourceClaim(String, String),
    Refill,
    Report(String, String),
}
#[derive(Clone)]
pub enum Background {
    Reply(std::result::Result<String, String>),
    /// A piece of the tutor's reply as it is written.
    Delta(String),
    Report(std::result::Result<String, String>),
    Drivers(Vec<camp_harness::DriverStatus>),
    VoiceConfig(std::result::Result<Box<camp_voice::VoiceConfig>, String>),
    Interview(std::result::Result<camp_engine::interview::InterviewReply, String>),
    Archived(String, std::result::Result<camp_engine::archiver::ArchiveReport, String>),
}
pub struct Playing {
    pub session: Session,
    pub index: Option<usize>,
    pub feedback: Option<AnswerResult>,
    pub selected: Vec<usize>,
    pub pairings: Vec<Option<usize>>,
    pub ordering: Vec<String>,
    pub categories: Vec<Option<usize>>,
    pub revealed: bool,
    /// Match pairs: a tile picked on one side, waiting for its partner.
    pub pick_left: Option<usize>,
    pub pick_right: Option<usize>,
    /// Categorize: the item picked, waiting for a bucket.
    pub pick_item: Option<usize>,
    /// Fill-blank word bank: the word in each slot, and the slot to fill next.
    pub blanks: Vec<String>,
    pub active_blank: usize,
    /// Flashcard self-rating, submitted by Check.
    pub rating: Option<camp_core::grading::SelfRating>,
}
impl Playing {
    /// A session at its first step, nothing answered yet.
    pub fn new(session: Session) -> Self {
        Self {
            session,
            index: None,
            feedback: None,
            selected: vec![],
            pairings: vec![],
            ordering: vec![],
            categories: vec![],
            revealed: false,
            pick_left: None,
            pick_right: None,
            pick_item: None,
            blanks: vec![],
            active_blank: 0,
            rating: None,
        }
    }
}
pub struct CampApp {
    pub lecture: Option<Entity<crate::lecture::LectureView>>,
    pub widget: Option<Entity<crate::interactive::WidgetView>>,
    pub engine: Option<Arc<Engine>>,
    pub runtime: Arc<tokio::runtime::Runtime>,
    pub error: Option<String>,
    pub notice: Option<String>,
    pub page: Page,
    pub courses: Vec<camp_core::store::CourseSummary>,
    pub progress: Progress,
    pub config: AppConfig,
    pub fields: BTreeMap<String, Entity<TextInput>>,
    pub answer_inputs: Vec<Entity<TextInput>>,
    pub playing: Option<Playing>,
    pub completion: Option<Completion>,
    pub last_course: Option<String>,
    pub confirm_delete: Option<String>,
    pub interview: crate::build::Interview,
    pub driver_menu: bool,
    /// The library row whose ⋯ menu is open.
    pub library_menu: Option<String>,
    /// "Saved" shows on the custom-command button for a moment after saving.
    pub command_saved: bool,
    pub fixture_title: Option<String>,
    /// (tool, message) for the developer card's inline errors.
    pub dev_error: Option<(String, String)>,
    pub messages: Vec<(String, String)>,
    pub busy: bool,
    pub chat_cancel: Option<camp_voice::CancellationToken>,
    pub drivers: Vec<camp_harness::DriverStatus>,
    pub voice: Option<camp_voice::VoiceSession>,
    pub voice_events: Option<flume::Receiver<camp_voice::VoiceEvent>>,
    pub listening: bool,
    pub tx: flume::Sender<Background>,
    pub rx: flume::Receiver<Background>,
    pub events: Option<flume::Receiver<camp_engine::events::EngineEvent>>,
    /// Build log entries, tagged with their course.
    pub logs: Vec<(String, camp_engine::events::BuildLogEntry)>,
    pub course_tab: crate::course::CourseTab,
    /// The path node whose lesson panel is open.
    pub node_open: Option<String>,
    pub quiz_setup: Option<crate::course::QuizSetup>,
    pub archiving: Option<crate::course::Archiving>,
    pub chat_open: bool,
    pub outline: Option<crate::outline::OutlineDraft>,
    /// The playing lesson's paragraph sources, keyed by lesson id.
    pub provenance: Option<(String, camp_engine::provenance::LessonProvenance)>,
    /// The source open beside the lesson, and its archived text.
    pub viewer: Option<camp_engine::provenance::BlockSource>,
    pub viewer_text: Option<String>,
    /// The lesson tutor's own conversation, cleared when the lesson changes.
    pub lesson_messages: Vec<(String, String)>,
    /// Which thread the pending tutor reply belongs to.
    pub reply_to_lesson: bool,
    /// The tutor's reply so far, shown while it is written.
    pub live_reply: String,
    /// The window's size at the last render, for layouts that depend on it.
    pub viewport: gpui::Size<gpui::Pixels>,
    /// The shell's scroll, for sticky signs and fading headers.
    pub main_scroll: gpui::ScrollHandle,
    pub course_scroll: crate::course::CourseScroll,
    /// Focus for the player's Enter/Escape keys when no field has it.
    pub player_focus: gpui::FocusHandle,
    /// When the results confetti started.
    pub confetti_at: Option<std::time::Instant>,
    pub reporting: bool,
    pub report_result: Option<std::result::Result<String, String>>,
    pub sfx: Sfx,
}
/// `CAMP_START_PAGE=settings` (or home, library, build, transfer, profile,
/// course for the first course) opens that screen first, for smoke-testing a
/// screen's render path.
fn start_page(courses: &[camp_core::store::CourseSummary]) -> Page {
    let route = match std::env::var("CAMP_START_PAGE").as_deref() {
        Ok("course") if !courses.is_empty() => return Page::Course(courses[0].id.clone()),
        Ok(other) if other.starts_with("course:") => return Page::Course(other[7..].to_owned()),
        Ok(other) if other.starts_with("sources:") => return Page::Sources(other[8..].to_owned()),
        Ok("library") => Route::Library,
        Ok("build" | "build:tray") => Route::Build,
        Ok("transfer") => Route::Transfer,
        Ok("profile") => Route::Profile,
        Ok("settings") => Route::Settings,
        _ => Route::Home,
    };
    Page::Nav(route)
}
impl CampApp {
    pub fn new(runtime: Arc<tokio::runtime::Runtime>, cx: &mut Context<Self>) -> Self {
        let (engine, error) = match Engine::open(default_data_dir()) {
            Ok(e) => (Some(e), None),
            Err(e) => (None, Some(e.to_string())),
        };
        let config = engine
            .as_ref()
            .map(|e| e.store.config())
            .unwrap_or_default();
        let progress = engine
            .as_ref()
            .map(|e| e.store.progress(time::now()))
            .unwrap_or_default();
        let courses = engine
            .as_ref()
            .map(|e| e.store.list_courses())
            .unwrap_or_default();
        let events = engine.as_ref().map(|e| e.events.subscribe());
        let (tx, rx) = flume::unbounded();
        let mut fields = BTreeMap::new();
        for (key, placeholder, area, value) in [
            ("topic", "I want to learn about…", true, String::new()),
            ("build-model", "Or type another", false, config.model.clone()),
            ("chat", "Ask me anything…", true, String::new()),
            ("lesson-chat", "Ask about this lesson…", true, String::new()),
            ("model", "Default", false, config.model.clone()),
            (
                "probe",
                "e.g. how noise-cancelling headphones work",
                false,
                String::new(),
            ),
            (
                "command",
                "my-agent --mcp-config '{mcp}' {prompt}",
                false,
                config.custom_command.clone(),
            ),
            (
                "goal",
                "Daily XP goal",
                false,
                config.daily_goal_xp.to_string(),
            ),
            (
                "concurrency",
                "Author concurrency",
                false,
                config.author_concurrency.to_string(),
            ),
            ("report", "What looks incorrect?", true, String::new()),
            (
                "reflection",
                "Optional quiz reflection",
                false,
                String::new(),
            ),
            (
                "voice",
                "Optional local voice service configuration (JSON)",
                true,
                "{}".into(),
            ),
        ] {
            fields.insert(
                key.into(),
                cx.new(|cx| {
                    TextInput::new(cx)
                        .placeholder(placeholder)
                        .chrome(match key {
                            // `.composer textarea`: no box of its own.
                            "topic" | "chat" | "lesson-chat" => Chrome::Bare,
                            "build-model" => Chrome::Small,
                            _ if area => Chrome::Area,
                            _ => Chrome::Field,
                        })
                        // The interview composer sends on Enter, Shift-Enter breaks.
                        .submit_on_enter(matches!(key, "topic" | "chat" | "lesson-chat"))
                        .with_text(value)
                }),
            );
        }
        if let Ok(text) = std::fs::read_to_string(default_data_dir().join("voice.json")) {
            fields["voice"].update(cx, |f, cx| f.set_text(text, cx));
        }
        cx.spawn(async move |this, cx| {
            loop {
                Timer::after(std::time::Duration::from_millis(200)).await;
                if this.update(cx, |this, cx| this.poll(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.subscribe(&fields["topic"], |this: &mut Self, input, event, cx| {
            if matches!(event, camp_ui::input::InputEvent::Submit) {
                let text = input.read(cx).text().to_owned();
                this.interview_send(text, cx);
            }
        })
        .detach();
        // Send buttons enable as soon as there is something to send.
        for key in ["topic", "chat", "lesson-chat"] {
            cx.observe(&fields[key], |_, _, cx| cx.notify()).detach();
        }
        for key in ["chat", "lesson-chat"] {
            cx.subscribe(&fields[key], |this: &mut Self, _, event, cx| {
                if matches!(event, camp_ui::input::InputEvent::Submit) {
                    if let Err(e) = this.chat(None, cx) {
                        this.error = Some(e.to_string());
                    }
                    cx.notify();
                }
            })
            .detach();
        }
        cx.subscribe(&fields["build-model"], |this: &mut Self, input, event, cx| {
            if matches!(event, camp_ui::input::InputEvent::Changed) {
                this.interview.model = input.read(cx).text().trim().to_owned();
                cx.notify();
            }
        })
        .detach();
        // Text settings save as they change, like the web app's inputs.
        for key in ["model", "goal", "concurrency"] {
            cx.subscribe(&fields[key], move |this: &mut Self, input, event, cx| {
                if !matches!(event, camp_ui::input::InputEvent::Changed) {
                    return;
                }
                let text = input.read(cx).text().trim().to_owned();
                let Some(engine) = this.engine.clone() else {
                    return;
                };
                let saved = match key {
                    "model" if text != this.config.model => {
                        engine.store.update_config(|c| c.model = text).map(|_| ())
                    }
                    "goal" => match text.parse::<u32>() {
                        Ok(goal) if (10..=500).contains(&goal) => engine
                            .store
                            .update_config(|c| c.daily_goal_xp = goal)
                            .and_then(|_| engine.store.update_progress(|p| p.daily_goal_xp = goal))
                            .map(|_| ()),
                        _ => Ok(()),
                    },
                    "concurrency" => match text.parse::<u32>() {
                        Ok(n) if (1..=8).contains(&n) => engine
                            .store
                            .update_config(|c| c.author_concurrency = n)
                            .map(|_| ()),
                        _ => Ok(()),
                    },
                    _ => Ok(()),
                };
                if let Err(e) = saved {
                    this.error = Some(e.to_string());
                }
                this.refresh();
                cx.notify();
            })
            .detach();
        }
        let send = tx.clone();
        let command = config.custom_command.clone();
        runtime.spawn(async move {
            let statuses = camp_harness::DriverRegistry::new(&command).statuses().await;
            let _ = send.send(Background::Drivers(statuses));
        });
        let mut app = Self {
            interview: crate::build::Interview::new(&config),
            lecture: None,
            widget: None,
            engine,
            runtime,
            error,
            notice: None,
            page: start_page(&courses),
            courses,
            progress,
            config,
            fields,
            answer_inputs: vec![],
            playing: None,
            completion: None,
            last_course: None,
            confirm_delete: None,
            driver_menu: false,
            library_menu: None,
            command_saved: false,
            fixture_title: None,
            dev_error: None,
            messages: vec![],
            voice: None,
            voice_events: None,
            listening: false,
            busy: false,
            chat_cancel: None,
            drivers: vec![],
            tx,
            rx,
            events,
            logs: vec![],
            course_tab: Default::default(),
            node_open: None,
            quiz_setup: None,
            archiving: None,
            chat_open: false,
            outline: None,
            provenance: None,
            viewer: None,
            viewer_text: None,
            lesson_messages: vec![],
            reply_to_lesson: false,
            live_reply: String::new(),
            viewport: gpui::size(gpui::px(1440.0), gpui::px(960.0)),
            main_scroll: gpui::ScrollHandle::new(),
            course_scroll: Default::default(),
            player_focus: cx.focus_handle(),
            confetti_at: None,
            reporting: false,
            report_result: None,
            sfx: Sfx::new(),
        };
        app.smoke_start(cx);
        app.ensure_outline(cx);
        app.ensure_provenance();
        app
    }
    /// `CAMP_START_PAGE=lesson` / `exercise` opens the first written lesson
    /// (its reading page or first exercise) for smoke tests. Sessions live in
    /// memory; nothing is written until a session completes.
    fn smoke_start(&mut self, cx: &mut Context<Self>) {
        // `CAMP_SCROLL=<css px>` scrolls the page once it has laid out, for
        // captures of the scroll-linked effects.
        if let Some(y) = std::env::var("CAMP_SCROLL").ok().and_then(|v| v.parse::<f32>().ok()) {
            let handle = self.main_scroll.clone();
            cx.spawn(async move |this, cx| {
                gpui::Timer::after(std::time::Duration::from_millis(1500)).await;
                // set_offset does not clamp; a wheel would stop at the end.
                let y = crate::style::css(y).min(handle.max_offset().height);
                handle.set_offset(gpui::point(gpui::px(0.0), -y));
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }
        let want = std::env::var("CAMP_START_PAGE").unwrap_or_default();
        let raw = want.clone();
        // `tutor:empty` opens the dock before anything is asked.
        let empty = want.ends_with(":empty");
        // `exercise:<n>:pick=<text>` chooses the option with that text and
        // checks it, for the feedback state. By text, because option order
        // is shuffled by the (random) session id.
        let pick: Option<String> = want.split_once(":pick=").map(|(_, t)| t.to_owned());
        let (want, step) = match want.split_once(':') {
            Some((w, n)) => (w.to_owned(), n.split(':').next().unwrap_or("").parse().unwrap_or(0)),
            None => (want, 0),
        };
        if want == "build" && step_is_tray(&raw) {
            self.interview.show_options = true;
            self.interview.tray.snap_open();
            return;
        }
        if want == "results" || want == "quiz-results" {
            let quiz = want == "quiz-results";
            self.completion = Some(Completion {
                score: 0.8,
                perfect: false,
                xp_awarded: 12,
                crown_earned: !quiz,
                correct_count: 4,
                total: 5,
                passed: true,
                kind: if quiz { SessionKind::Quiz } else { SessionKind::Lesson },
                dont_know_count: 1,
                weak_tags: if quiz { vec!["orbits".into()] } else { vec![] },
                reflection_notes: if quiz { vec!["Unsure about tides.".into()] } else { vec![] },
            });
            self.page = Page::Results;
            if !quiz {
                self.celebrate(cx);
            }
            return;
        }
        if want == "provenance" || want == "docks" {
            // The source-check fixture, saved into this (smoke-test) data dir,
            // with its lesson open and its first cited source in the viewer.
            let Some(engine) = self.engine.clone() else { return };
            let Ok((course, archive)) = camp_engine::fixture::provenance_fixture() else { return };
            let Ok(course) = engine.store.save_course(course) else { return };
            let _ = engine.store.save_archives(&course.id, vec![archive]);
            let lesson = course.units[0].lessons[0].id.clone();
            let Ok(session) = engine.start_session(&course.id, Some(&lesson), SessionKind::Lesson, None) else {
                return;
            };
            self.playing = Some(Playing::new(session));
            self.page = Page::Player;
            self.ensure_provenance();
            let first = self.provenance.as_ref().and_then(|(_, p)| p.blocks.values().next().cloned());
            if let Some(hit) = first {
                self.open_source(hit);
            }
            self.chat_open = want == "docks";
            return;
        }
        let tutor = want == "tutor";
        let want = if tutor { "lesson".to_owned() } else { want };
        if want != "lesson" && want != "exercise" {
            return;
        }
        let Some(engine) = self.engine.clone() else { return };
        let found = self.courses.iter().find_map(|c| {
            let course = engine.course(&c.id).ok()?;
            let lesson = course.units.iter().flat_map(|u| &u.lessons).find(|l| l.authored)?;
            Some((c.id.clone(), lesson.id.clone()))
        });
        let Some((course, lesson)) = found else { return };
        let Ok(session) = engine.start_session(&course, Some(&lesson), SessionKind::Lesson, None) else {
            return;
        };
        self.playing = Some(Playing::new(session));
        self.page = Page::Player;
        if tutor {
            self.ensure_provenance();
            self.chat_open = true;
            self.lesson_messages = if empty { Vec::new() } else { vec![
                ("You".into(), "Why does that follow?".into()),
                ("Tutor".into(), "Because **each step** keeps $x$ the same.".into()),
            ] };
        }
        if want == "exercise" {
            let last = self.playing.as_ref().map_or(0, |p| p.session.exercises.len().saturating_sub(1));
            self.prepare_exercise(step.min(last), cx);
            if let Some(text) = pick {
                if let Some(p) = self.playing.as_mut()
                    && let Some(i) = p.index
                {
                    let options: Vec<String> = match &p.session.exercises[i].kind {
                        camp_core::session::PlayableKind::MultipleChoice { choices }
                        | camp_core::session::PlayableKind::MultiSelect { choices } => choices.clone(),
                        _ => vec!["True".into(), "False".into()],
                    };
                    p.selected = options.iter().position(|o| *o == text).into_iter().collect();
                }
                if let Err(e) = self.collect_answer(cx).and_then(|a| self.submit(a, cx)) {
                    log::error!("smoke check failed: {e}");
                }
            }
        }
    }
    pub fn field(&self, key: &str, cx: &App) -> String {
        self.fields[key].read(cx).text().to_owned()
    }
    pub fn engine(&self) -> Result<Arc<Engine>> {
        self.engine
            .clone()
            .ok_or_else(|| EngineError::internal("The data store could not be opened."))
    }
    pub fn refresh(&mut self) {
        if let Some(e) = &self.engine {
            self.courses = e.store.list_courses();
            self.progress = e.store.progress(time::now());
            self.config = e.store.config();
        }
    }
    fn poll(&mut self, cx: &mut Context<Self>) {
        let mut changed = false;
        if let Some(events) = &self.events {
            while let Ok(event) = events.try_recv() {
                changed = true;
                match event {
                    camp_engine::events::EngineEvent::BuildLog { course_id, entry, .. } => {
                        self.logs.push((course_id, entry));
                        if self.logs.len() > 600 {
                            self.logs.drain(..100);
                        }
                    }
                    camp_engine::events::EngineEvent::GradeUpdated {
                        exercise_id,
                        correct,
                        score,
                        feedback,
                    } => {
                        if let Some(p) = &mut self.playing
                            && p.index
                                .is_some_and(|i| p.session.exercises[i].id == exercise_id)
                                && let Some(result) = &mut p.feedback {
                                    result.result.feedback = format!(
                                        "Model second opinion: {feedback} (score {:.0}%). The recorded attempt keeps its original local grade.",
                                        score * 100.0
                                    );
                                    result.result.provisional = false;
                                    let _ = correct;
                                }
                    }
                    camp_engine::events::EngineEvent::BuildFinished { ok, error, .. } => {
                        if !ok {
                            self.error = error;
                        } else {
                            self.notice = Some("Course updated.".into());
                            self.sfx.play(Cue::Notification);
                        }
                    }
                    _ => {}
                }
            }
        }
        while let Ok(event) = self.rx.try_recv() {
            changed = true;
            match event {
                Background::Delta(piece) => self.live_reply.push_str(&piece),
                Background::Reply(result) => {
                    self.busy = false;
                    self.live_reply.clear();
                    self.chat_cancel = None;
                    match result {
                        Ok(text) => self.accept_reply(text, cx),
                        Err(e) => self.error = Some(e),
                    }
                }
                Background::Report(result) => {
                    self.busy = false;
                    if self.reporting {
                        if result.is_ok() {
                            self.fields["report"].update(cx, |f, cx| f.set_text("", cx));
                        }
                        self.report_result = Some(result);
                    } else {
                        match result {
                            Ok(text) => self.notice = Some(text),
                            Err(e) => self.error = Some(e),
                        }
                    }
                }
                Background::Drivers(statuses) => self.drivers = statuses,
                Background::Interview(result) => self.interview_reply(result),
                Background::Archived(course_id, result) => {
                    if let Some(a) = self.archiving.as_mut().filter(|a| a.course_id == course_id) {
                        a.working = false;
                        match result {
                            Ok(report) => a.report = Some(report),
                            Err(e) => a.error = Some(e),
                        }
                    }
                }
                Background::VoiceConfig(result) => match result {
                    Ok(config) => {
                        if let Ok(text) = serde_json::to_string_pretty(&config) {
                            self.fields["voice"].update(cx, |f, cx| f.set_text(text, cx));
                            self.notice = Some(
                                "Local services discovered. Review and save the configuration."
                                    .into(),
                            );
                        }
                    }
                    Err(e) => self.error = Some(e),
                },
            }
        }
        if let Some(events) = &self.voice_events {
            while let Ok(event) = events.try_recv() {
                changed = true;
                match event {
                    camp_voice::VoiceEvent::FinalTranscript { text } => {
                        self.messages.push(("You".into(), text))
                    }
                    camp_voice::VoiceEvent::TurnFinished { text, .. } => {
                        self.messages.push(("Tutor".into(), text))
                    }
                    camp_voice::VoiceEvent::Listening => self.listening = true,
                    camp_voice::VoiceEvent::StoppedListening => self.listening = false,
                    camp_voice::VoiceEvent::Error { message } => {
                        self.error = Some(message);
                        self.listening = false;
                    }
                    _ => {}
                }
            }
        }
        if let Some(engine) = &self.engine
            && engine.store.progress(time::now()).hearts != self.progress.hearts {
                changed = true;
            }
        if changed {
            self.refresh();
            self.ensure_outline(cx);
            cx.notify();
        }
    }
    pub fn button(
        &self,
        id: impl Into<gpui::SharedString>,
        label: impl Into<gpui::SharedString>,
        action: Action,
        cx: &Context<Self>,
    ) -> Button {
        Button::new(id.into(), label).on_click(
            cx.listener(move |this, _, window, cx| this.dispatch(action.clone(), window, cx)),
        )
    }
    pub fn dispatch(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        self.notice = None;
        let was_playing = self.page == Page::Player;
        // After a step moves on, Enter should press the next button rather
        // than land in whichever answer field had focus.
        let refocus = matches!(
            action,
            Action::Check | Action::Next | Action::NotesDone | Action::DontKnow | Action::Start(..) | Action::Quiz(..)
        );
        if let Err(e) = self.act(action, window, cx) {
            self.error = Some(e.to_string());
            self.sfx.play(Cue::Error);
        }
        self.refresh();
        self.ensure_outline(cx);
        self.ensure_provenance();
        if self.page == Page::Player && (refocus || !was_playing) {
            self.player_focus.focus(window);
        }
        cx.notify();
    }
    fn act(&mut self, action: Action, _window: &mut Window, cx: &mut Context<Self>) -> Result<()> {
        match action {
            Action::OpenWidget => self.widget_dialog(cx),
            Action::ResetWidget => {
                if let Some(widget) = &self.widget {
                    widget.update(cx, |w, cx| {
                        w.dispatch(camp_widgets::instance::Event::Reset, cx)
                    });
                }
            }
            Action::Nav(route) => {
                if route == Route::Build && self.page != Page::Nav(Route::Build) {
                    self.interview = crate::build::Interview::new(&self.config);
                    let model = self.config.model.clone();
                    self.fields["build-model"].update(cx, |f, cx| f.set_text(model, cx));
                }
                self.page = Page::Nav(route);
                self.confirm_delete = None;
                self.sfx.play(Cue::PageTransition);
            }
            Action::Open(id) => {
                self.engine()?.course(&id)?;
                if self.page != Page::Course(id.clone()) {
                    self.course_tab = Default::default();
                    self.node_open = None;
                    self.quiz_setup = None;
                }
                self.page = Page::Course(id);
            }
            Action::Start(id, lesson, kind) => {
                let session = self
                    .engine()?
                    .start_session(&id, lesson.as_deref(), kind, None)?;
                self.last_course = Some(id);
                self.playing = Some(Playing::new(session));
                self.page = Page::Player;
            }
            Action::Quiz(id, lesson_ids, adaptive, limit) => {
                let session = self.engine()?.start_session(
                    &id,
                    None,
                    SessionKind::Quiz,
                    Some(camp_core::session::QuizOptions {
                        limit,
                        lesson_ids,
                        mode: if adaptive {
                            camp_core::QuizMode::Adaptive
                        } else {
                            camp_core::QuizMode::Standard
                        },
                    }),
                )?;
                self.last_course = Some(id);
                self.playing = Some(Playing::new(session));
                self.page = Page::Player;
            }
            Action::BuildIt => self.interview_build()?,
            Action::Resume(id, all) => {
                let engine = self.engine()?;
                let _guard = self.runtime.enter();
                engine.start_build(&id, None, all)?;
            }
            Action::Cancel(id) => self.engine()?.cancel_job(&id),
            Action::Delete(id) => self.confirm_delete = Some(id),
            Action::ConfirmDelete(id) => {
                self.engine()?.delete_course(&id)?;
                self.confirm_delete = None;
                self.page = Page::Nav(Route::Library);
            }
            Action::Import => self.import_dialog(cx),
            Action::Export(id) => {
                let engine = self.engine()?;
                let name = crate::transfer::export_filename(&engine.course(&id)?.title, "course");
                let value = engine.export_course(&id)?;
                self.export_dialog(value, &name, cx);
            }
            Action::ExportLesson(id, lesson) => {
                let engine = self.engine()?;
                let course = engine.course(&id)?;
                let title = course
                    .find_lesson(&lesson)
                    .map(|(_, l)| l.title.clone())
                    .unwrap_or_default();
                let name = crate::transfer::export_filename(&title, "lesson");
                let value = engine.export_lesson(&id, &lesson)?;
                self.export_dialog(value, &name, cx);
            }
            Action::ImportLesson(id, unit) => self.import_lesson_dialog(id, unit, cx),
            Action::SaveSettings => {
                let voice: camp_voice::VoiceConfig =
                    serde_json::from_str(&self.field("voice", cx))?;
                std::fs::write(
                    default_data_dir().join("voice.json"),
                    serde_json::to_vec_pretty(&voice)?,
                )
                .map_err(|e| EngineError::internal(e.to_string()))?;
                self.notice = Some("Voice settings saved.".into());
            }
            Action::Config(change) => {
                self.sfx.play(Cue::Toggle);
                let store = &self.engine()?.store;
                match change {
                    ConfigChange::Driver(d) => store.update_config(|c| c.driver = d)?,
                    ConfigChange::Model(m) => {
                        self.fields["model"].update(cx, |f, cx| f.set_text(m.clone(), cx));
                        store.update_config(|c| c.model = m)?
                    }
                    ConfigChange::Effort(e) => store.update_config(|c| c.effort = e)?,
                    ConfigChange::Hearts(v) => store.update_config(|c| c.unlimited_hearts = v)?,
                    ConfigChange::Grading(v) => store.update_config(|c| c.llm_grading = v)?,
                    ConfigChange::DevMode(v) => store.update_config(|c| c.dev_mode = v)?,
                    ConfigChange::Sound(on) => {
                        self.sfx.set_muted(!on);
                        return Ok(());
                    }
                };
            }
            Action::SaveCommand => {
                let command = self.field("command", cx);
                self.engine()?
                    .store
                    .update_config(|c| c.custom_command = command.clone())?;
                // Re-probe so a custom driver shows up as available.
                let tx = self.tx.clone();
                self.runtime.spawn(async move {
                    let statuses = camp_harness::DriverRegistry::new(&command).statuses().await;
                    let _ = tx.send(Background::Drivers(statuses));
                });
                self.command_saved = true;
                cx.spawn(async move |this, cx| {
                    Timer::after(std::time::Duration::from_millis(1500)).await;
                    let _ = this.update(cx, |this, cx| {
                        this.command_saved = false;
                        cx.notify();
                    });
                })
                .detach();
            }
            Action::Fixture => {
                self.dev_error = None;
                match self.engine()?.create_fixture() {
                    Ok(course) => self.fixture_title = Some(course.title),
                    Err(e) => self.dev_error = Some(("fixture".into(), e.to_string())),
                }
            }
            Action::Probe => {
                self.dev_error = None;
                let topic = self.field("probe", cx);
                let engine = self.engine()?;
                let _guard = self.runtime.enter();
                match engine.dev_probe(&topic) {
                    // Straight to the course: its build log is the thing to watch.
                    Ok(course) => {
                        self.fields["probe"].update(cx, |f, cx| f.set_text("", cx));
                        self.page = Page::Course(course.id);
                    }
                    Err(e) => self.dev_error = Some(("probe".into(), e.to_string())),
                }
            }
            Action::DiscoverVoice => {
                let tx = self.tx.clone();
                self.runtime.spawn(async move {
                    let found = camp_voice::discovery::discover(
                        &camp_voice::discovery::default_candidates(),
                        std::time::Duration::from_secs(2),
                    )
                    .await;
                    let result = crate::voice::config().map(|current| {
                        camp_voice::discovery::fill_from_discovery(&current, &found)
                    });
                    let _ = tx.send(Background::VoiceConfig(result.map(Box::new)));
                });
            }
            Action::NotesDone => self.prepare_exercise(0, cx),
            Action::Check => {
                let answer = self.collect_answer(cx)?;
                self.submit(answer, cx)?;
            }
            Action::DontKnow => self.submit(Answer::DontKnow, cx)?,
            Action::Next => {
                let p = self
                    .playing
                    .as_ref()
                    .ok_or_else(|| EngineError::invalid("No session"))?;
                let next = p.index.unwrap_or(0) + 1;
                if next < p.session.exercises.len() {
                    self.prepare_exercise(next, cx);
                } else {
                    let complete = self.engine()?.complete(&p.session.id)?;
                    self.sfx.play(if complete.perfect {
                        Cue::PerfectLesson
                    } else if complete.crown_earned {
                        Cue::CrownEarned
                    } else {
                        Cue::LessonComplete
                    });
                    let party = complete.passed && complete.kind != SessionKind::Quiz;
                    self.completion = Some(complete);
                    self.page = Page::Results;
                    if party {
                        self.celebrate(cx);
                    }
                }
            }
            Action::Chat => self.chat(None, cx)?,
            Action::Ask(text) => self.chat(Some(text), cx)?,
            Action::Voice => {
                self.ensure_voice()?;
                if self.listening {
                    self.voice.as_ref().unwrap().stop_listening();
                    self.listening = false;
                    self.sfx.play(Cue::MicOff);
                } else {
                    self.voice.as_ref().unwrap().start_listening();
                    self.sfx.play(Cue::MicOn);
                }
            }
            Action::Speak => {
                self.ensure_voice()?;
                let text = self
                    .playing
                    .as_ref()
                    .map(|p| p.session.notes.clone())
                    .filter(|s| !s.is_empty())
                    .or_else(|| {
                        self.messages
                            .iter()
                            .rev()
                            .find(|(role, _)| role == "Tutor")
                            .map(|(_, text)| text.clone())
                    })
                    .ok_or_else(|| {
                        EngineError::invalid("Open lesson notes or ask your tutor first.")
                    })?;
                self.voice.as_ref().unwrap().speak(text);
            }
            Action::StopChat => {
                if let Some(cancel) = &self.chat_cancel {
                    cancel.cancel();
                }
            }
            Action::Sources(id) => self.page = Page::Sources(id),
            Action::SourceClaim(id, claim) => self.page = Page::SourceClaim(id, claim),
            Action::Refill => {
                self.engine()?
                    .store
                    .update_progress(|p| p.refill_hearts(time::now()))?;
                self.sfx.play(Cue::HeartsRefilled);
            }
            Action::Report(id, lesson) => self.report(id, lesson, cx)?,
        }
        Ok(())
    }
    fn accept_reply(&mut self, text: String, _cx: &mut Context<Self>) {
        let thread = if self.reply_to_lesson { &mut self.lesson_messages } else { &mut self.messages };
        thread.push(("Tutor".into(), text));
    }
    fn ensure_voice(&mut self) -> Result<()> {
        if self.voice.is_some() {
            return Ok(());
        }
        let config = crate::voice::config().map_err(EngineError::invalid)?;
        if config.stt.is_none() && config.tts.is_none() {
            return Err(EngineError::invalid(
                "Configure local STT or TTS in Settings before using voice.",
            ));
        }
        let use_agent = config.llm.is_none();
        let mut builder = camp_voice::VoiceSession::builder(config).system_prompt(
            "You are Summer Camp's learning tutor. Explain carefully and admit uncertainty.",
        );
        if use_agent {
            builder = builder.llm(Arc::new(crate::voice::AgentLlm(self.engine()?)));
        }
        let session = builder
            .build()
            .map_err(|e| EngineError::invalid(e.to_string()))?;
        self.voice_events = Some(session.events());
        self.voice = Some(session);
        Ok(())
    }
    /// Ask the tutor. In a lesson this is the lesson tutor with its own
    /// thread; elsewhere it is the home tutor. `text` overrides the input.
    pub fn chat(&mut self, text: Option<String>, cx: &mut Context<Self>) -> Result<()> {
        if self.busy {
            return Ok(());
        }
        let lesson = self.page == Page::Player
            && self.playing.as_ref().is_some_and(|p| p.session.lesson_id.is_some());
        let key = if lesson { "lesson-chat" } else { "chat" };
        let text = text.unwrap_or_else(|| self.field(key, cx));
        if text.trim().is_empty() {
            return Ok(());
        }
        self.fields[key].update(cx, |f, cx| f.set_text("", cx));
        self.reply_to_lesson = lesson;
        let thread = if lesson { &mut self.lesson_messages } else { &mut self.messages };
        thread.push(("You".into(), text.trim().to_owned()));
        let history = thread.clone();
        let turns: Vec<_> = history
            .iter()
            .map(|(role, text)| ChatTurn {
                role: if role == "You" {
                    ChatRole::User
                } else {
                    ChatRole::Assistant
                },
                text: text.clone(),
            })
            .collect();
        let engine = self.engine()?;
        let playing = self.playing.as_ref().filter(|_| lesson);
        let (prompt, system) = if let Some(p) = playing {
            if let Some(lesson_id) = &p.session.lesson_id {
                let course = engine.course(&p.session.course_id)?;
                let (_, lesson) = course.find_lesson(lesson_id).unwrap();
                (
                    camp_engine::prompts::tutor_reply_prompt(
                        &camp_engine::prompts::TutorPromptInput {
                            course_title: &course.title,
                            lesson_title: &lesson.title,
                            objective: &lesson.objective,
                            notes: &lesson.notes,
                            // Only the claims this lesson rests on, as in the
                            // TS builder: the course's whole research pile would
                            // bury the ones in front of the learner.
                            claims: course
                                .claims
                                .iter()
                                .filter(|c| lesson.citations.iter().any(|x| x.claim_id == c.id))
                                .map(|c| (c.text.as_str(), c.quote.as_str()))
                                .collect(),
                            turns: &turns,
                        },
                    ),
                    None,
                )
            } else {
                (
                    format!(
                        "You are a learning tutor. Answer accurately and distinguish uncertainty.\n{}",
                        history
                            .iter()
                            .map(|(r, t)| format!("{r}: {t}"))
                            .collect::<Vec<_>>()
                            .join("\n")
                    ),
                    None,
                )
            }
        } else {
            (
                format!(
                    "You are Summer Camp's learning tutor. Help the learner understand and practise. Never claim you changed their courses.\n{}",
                    history
                        .iter()
                        .map(|(r, t)| format!("{r}: {t}"))
                        .collect::<Vec<_>>()
                        .join("\n")
                ),
                None,
            )
        };
        let cancel = camp_voice::CancellationToken::new();
        self.chat_cancel = Some(cancel.clone());
        self.busy = true;
        let tx = self.tx.clone();
        self.live_reply.clear();
        let deltas = self.tx.clone();
        let on_text: camp_engine::authoring::TextSink = Arc::new(move |piece: &str| {
            let _ = deltas.send(Background::Delta(piece.to_owned()));
        });
        self.runtime.spawn(async move {
            let result = crate::voice::reply(engine, prompt, system, cancel, Some(on_text)).await;
            let _ = tx.send(Background::Reply(result));
        });
        Ok(())
    }
    fn report(&mut self, id: String, lesson_id: String, cx: &mut Context<Self>) -> Result<()> {
        let objection = self.field("report", cx);
        if objection.trim().is_empty() {
            return Err(EngineError::invalid("Describe what seems wrong first."));
        }
        let engine = self.engine()?;
        self.busy = true;
        let tx = self.tx.clone();
        self.runtime.spawn(async move {
            let result = engine
                .revise(&id, &lesson_id, &objection)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(Background::Report(result));
        });
        Ok(())
    }

    fn widget_dialog(&self, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Open interactive widget".into()),
        });
        cx.spawn(async move |this, cx| {
            let result = prompt.await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(Ok(Some(paths))) = result {
                    let result = (|| {
                        let text = std::fs::read_to_string(&paths[0]).map_err(|e| e.to_string())?;
                        let value: serde_json::Value =
                            serde_json::from_str(&text).map_err(|e| e.to_string())?;
                        let asset_dir = paths[0]
                            .parent()
                            .unwrap_or_else(|| std::path::Path::new("."))
                            .to_path_buf();
                        if value.get("segments").is_some() {
                            let lecture =
                                serde_json::from_value(value).map_err(|e| e.to_string())?;
                            let player = camp_widgets::LecturePlayer::new(lecture)
                                .map_err(|e| e.to_string())?;
                            let prepared = crate::lecture::LectureView::prepare(player, asset_dir)?;
                            let view = cx.new(|cx| crate::lecture::LectureView::new(prepared, cx));
                            this.lecture = Some(view);
                            this.page = Page::Lecture;
                            return Ok(());
                        }

                        let spec = camp_widgets::instance::check_widget(&text)
                            .map_err(|e| e.to_string())?;
                        let instance =
                            camp_widgets::WidgetInstance::new(spec).map_err(|e| e.to_string())?;
                        let view = cx.new(|cx| {
                            let mut view = crate::interactive::WidgetView::new(instance, cx);
                            view.asset_dir = Some(asset_dir);
                            view
                        });
                        this.widget = Some(view);
                        this.page = Page::Widget;
                        Ok::<_, String>(())
                    })();
                    if let Err(error) = result {
                        this.error = Some(error);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn import_dialog(&self, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import course".into()),
        });
        cx.spawn(async move |this, cx| {
            let result = prompt.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(Ok(Some(paths))) => {
                        let result = (|| {
                            let bytes = std::fs::read(&paths[0])
                                .map_err(|e| EngineError::invalid(e.to_string()))?;
                            let course = this
                                .engine()?
                                .import_course(serde_json::from_slice(&bytes)?)?;
                            this.page = Page::Course(course.id);
                            Ok::<_, EngineError>(())
                        })();
                        if let Err(e) = result {
                            this.error = Some(e.to_string());
                        }
                        this.refresh();
                    }
                    Ok(Ok(None)) => {}
                    other => this.error = Some(format!("File picker: {other:?}")),
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn export_dialog(&self, value: serde_json::Value, name: &str, cx: &mut Context<Self>) {
        // Start where a browser download would land, not in the data dir.
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(std::path::PathBuf::from)
            .unwrap_or_default();
        let downloads = home.join("Downloads");
        let start = if downloads.is_dir() { downloads } else { home };
        let prompt = cx.prompt_for_new_path(&start, Some(name));
        cx.spawn(async move |this, cx| {
            let result = prompt.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(Ok(Some(path))) => {
                        match std::fs::write(&path, serde_json::to_vec_pretty(&value).unwrap()) {
                            Ok(()) => this.notice = Some(format!("Exported to {}.", path.display())),
                            Err(e) => this.error = Some(e.to_string()),
                        }
                    }
                    Ok(Ok(None)) => {}
                    other => this.error = Some(format!("File picker: {other:?}")),
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn import_lesson_dialog(&self, id: String, unit: String, cx: &mut Context<Self>) {
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import lesson".into()),
        });
        cx.spawn(async move |this, cx| {
            let result = prompt.await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(Ok(Some(paths))) = result {
                    let result = (|| {
                        let value = serde_json::from_slice(
                            &std::fs::read(&paths[0])
                                .map_err(|e| EngineError::invalid(e.to_string()))?,
                        )?;
                        this.engine()?.import_lesson(&id, &unit, value)?;
                        Ok::<_, EngineError>(())
                    })();
                    if let Err(e) = result {
                        this.error = Some(e.to_string());
                    }
                    this.refresh();
                }
                cx.notify();
            });
        })
        .detach();
    }
}

/// `build:tray` opens the harness tray under the composer.
fn step_is_tray(raw: &str) -> bool {
    raw == "build:tray"
}
