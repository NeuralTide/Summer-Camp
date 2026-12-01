//! Narrated lectures synchronized with widget cues and graded checkpoints.
use crate::{exercise::ExerciseView, interactive::WidgetView, style::css};
use camp_ui::{button::Button, card::card, input::TextInput, markdown::markdown};
use camp_widgets::{
    instance::PredictionAnswer,
    lecture::{CheckItem, LecturePlayer, PlayerEvent, PlayerStatus},
    spec::PredictionCheck,
};
use gpui::{Context, Entity, Timer, Window, div, prelude::*};
use std::{
    collections::{BTreeMap, VecDeque},
    path::PathBuf,
};
#[derive(Clone)]
enum Action {
    Play,
    Pause,
    Continue,
    NextSentence,
    Skip,
    Seek(String),
    Predict(PredictionAnswer),
    Number,
}
pub struct PreparedLecture {
    player: LecturePlayer,
    widgets: Vec<(String, camp_widgets::WidgetInstance)>,
    voice: Option<camp_voice::VoiceSession>,
    asset_dir: PathBuf,
}
pub struct LectureView {
    player: LecturePlayer,
    widgets: BTreeMap<String, Entity<WidgetView>>,
    active: Option<String>,
    caption: String,
    check: Option<Entity<ExerciseView>>,
    prediction: Option<(String, PredictionCheck)>,
    number: Entity<TextInput>,
    voice: Option<camp_voice::VoiceSession>,
    voice_events: Option<flume::Receiver<camp_voice::VoiceEvent>>,
    pending: bool,
    error: Option<String>,
}
impl LectureView {
    pub fn prepare(player: LecturePlayer, asset_dir: PathBuf) -> Result<PreparedLecture, String> {
        let mut widgets = vec![];
        for (key, spec) in player.lecture().widget_specs() {
            let instance =
                camp_widgets::WidgetInstance::new(spec.clone()).map_err(|e| e.to_string())?;
            widgets.push((key, instance));
        }
        let config = crate::voice::config()?;
        let voice = if config.tts.is_some() {
            Some(
                camp_voice::VoiceSession::builder(config)
                    .build()
                    .map_err(|e| e.to_string())?,
            )
        } else {
            None
        };
        Ok(PreparedLecture {
            player,
            widgets,
            voice,
            asset_dir,
        })
    }
    pub fn new(prepared: PreparedLecture, cx: &mut Context<Self>) -> Self {
        let PreparedLecture {
            player,
            widgets: instances,
            voice,
            asset_dir,
        } = prepared;
        let mut widgets = BTreeMap::new();
        for (key, instance) in instances {
            let dir = asset_dir.clone();
            let view = cx.new(|cx| {
                let mut view = WidgetView::new(instance, cx);
                view.asset_dir = Some(dir);
                view
            });
            widgets.insert(key, view);
        }
        let number = cx.new(TextInput::new);
        let voice_events = voice.as_ref().map(|v| v.events());
        cx.spawn(async move |this, cx| {
            loop {
                Timer::after(std::time::Duration::from_millis(50)).await;
                if this.update(cx, |this, cx| this.poll(cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        Self {
            player,
            widgets,
            active: None,
            caption: String::new(),
            check: None,
            prediction: None,
            number,
            voice,
            voice_events,
            pending: false,
            error: None,
        }
    }
    fn poll(&mut self, cx: &mut Context<Self>) {
        let mut finished = false;
        if let Some(events) = &self.voice_events {
            while let Ok(event) = events.try_recv() {
                match event {
                    camp_voice::VoiceEvent::SpeakingStopped { interrupted: false } => {
                        finished = true
                    }
                    camp_voice::VoiceEvent::Error { message } => {
                        self.error = Some(message);
                        cx.notify();
                    }
                    _ => {}
                }
            }
        }
        if finished && self.pending && self.player.status() == PlayerStatus::Playing {
            self.pending = false;
            let events = self.player.sentence_finished();
            self.events(events, cx);
        }
        let mut signals = vec![];
        for widget in self.widgets.values() {
            widget.update(cx, |view, _| signals.append(&mut view.signals));
        }
        for name in signals {
            let events = self.player.widget_signal(&name);
            self.events(events, cx);
        }
    }
    fn events(&mut self, events: Vec<PlayerEvent>, cx: &mut Context<Self>) {
        let mut queue: VecDeque<_> = events.into();
        while let Some(event) = queue.pop_front() {
            match event {
                PlayerEvent::Speak { text, .. } => {
                    self.caption = text.clone();
                    self.pending = true;
                    if let Some(voice) = &self.voice {
                        voice.speak(text);
                    }
                }
                PlayerEvent::ShowWidget { widget } => self.active = Some(widget),
                PlayerEvent::HideWidget => self.active = None,
                PlayerEvent::ResetWidget { widget } => {
                    if let Some(view) = self.widgets.get(&widget) {
                        view.update(cx, |view, cx| {
                            view.dispatch(camp_widgets::instance::Event::Reset, cx)
                        });
                    }
                }
                PlayerEvent::Cue { widget, set, run } => {
                    if let Some(view) = self.widgets.get(&widget) {
                        view.update(cx, |view, cx| {
                            match camp_widgets::lecture::apply_cue(
                                &mut view.instance,
                                &set,
                                run.as_deref(),
                            ) {
                                Ok(effects) => view.effects(effects),
                                Err(e) => self.error = Some(e.to_string()),
                            }
                            cx.notify();
                        });
                    }
                }
                PlayerEvent::AwaitAnswer { check, .. } => {
                    self.pending = false;
                    self.check = None;
                    self.prediction = None;
                    match check {
                        CheckItem::Exercise { exercise } => {
                            let view = cx.new(|cx| ExerciseView::new(exercise, cx));
                            cx.subscribe(&view, |this, _, grade: &camp_core::GradeResult, cx| {
                                let events = this.player.answer(grade.correct);
                                this.events(events, cx);
                            })
                            .detach();
                            self.check = Some(view);
                        }
                        CheckItem::Prediction { prompt, check } => {
                            self.prediction = Some((prompt, check))
                        }
                    }
                }
                PlayerEvent::SegmentStarted { .. } => {
                    self.check = None;
                    self.prediction = None;
                }
                PlayerEvent::Summary { points } => self.caption = points.join("\n\n"),
                PlayerEvent::Finished => {
                    self.pending = false;
                    self.caption = "Lecture complete.".into();
                }
                PlayerEvent::Paused => {
                    self.pending = false;
                    if let Some(voice) = &self.voice {
                        voice.interrupt();
                    }
                }
                _ => {}
            }
        }
        cx.notify();
    }
    fn act(&mut self, action: Action, cx: &mut Context<Self>) {
        let events = match action {
            Action::Play => self.player.play(),
            Action::Pause => self.player.pause(),
            Action::Continue => self.player.continue_on(),
            Action::NextSentence => {
                self.pending = false;
                if let Some(voice) = &self.voice {
                    voice.interrupt();
                }
                self.player.sentence_finished()
            }
            Action::Skip => {
                if let Some(voice) = &self.voice {
                    voice.interrupt();
                }
                self.player.skip()
            }
            Action::Seek(id) => {
                if let Some(voice) = &self.voice {
                    voice.interrupt();
                }
                self.player.seek(&id)
            }
            Action::Predict(answer) => self.player.answer_prediction(&answer),
            Action::Number => {
                let value = self.number.read(cx).text().parse::<f64>();
                match value {
                    Ok(value) => self
                        .player
                        .answer_prediction(&PredictionAnswer::Number(value)),
                    Err(_) => {
                        self.error = Some("Enter a number.".into());
                        vec![]
                    }
                }
            }
        };
        self.events(events, cx);
    }
    fn button(&self, id: String, label: String, action: Action, cx: &Context<Self>) -> Button {
        Button::new(gpui::SharedString::from(id), label)
            .on_click(cx.listener(move |this, _, _, cx| this.act(action.clone(), cx)))
    }
}
impl gpui::Render for LectureView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut root = div()
            .flex()
            .flex_col()
            .gap(css(16.0))
            .child(card().child(self.player.lecture().title.clone()))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(css(8.0))
                    .child(self.button("play".into(), "Play".into(), Action::Play, cx))
                    .child(self.button("pause".into(), "Pause".into(), Action::Pause, cx))
                    .child(self.button("skip".into(), "Next segment".into(), Action::Skip, cx)),
            );
        let mut seek = div().flex().flex_wrap().gap(css(8.0));
        for i in self.player.main_flow() {
            let segment = &self.player.lecture().segments[i];
            seek = seek.child(self.button(
                format!("seek-{i}"),
                segment.id.clone(),
                Action::Seek(segment.id.clone()),
                cx,
            ));
        }
        root = root.child(seek);
        if let Some(error) = &self.error {
            root = root.child(card().child(error.clone()));
        }
        root = root.child(card().child(markdown(&self.caption)));
        if self.pending {
            root = root.child(
                self.button(
                    "next-sentence".into(),
                    if self.voice.is_some() {
                        "Next sentence"
                    } else {
                        "Continue reading"
                    }
                    .into(),
                    Action::NextSentence,
                    cx,
                ),
            );
        }
        if self.player.status() == PlayerStatus::WaitingForContinue {
            root = root.child(self.button(
                "continue".into(),
                "Continue lecture".into(),
                Action::Continue,
                cx,
            ));
        }
        if let Some(active) = &self.active
            && let Some(widget) = self.widgets.get(active) {
                root = root.child(widget.clone());
            }
        if let Some(check) = &self.check {
            root = root.child(check.clone());
        }
        if let Some((prompt, check)) = &self.prediction {
            root = root.child(card().child(prompt.clone()));
            match check {
                PredictionCheck::Choice { options, .. } => {
                    for (i, option) in options.iter().enumerate() {
                        root = root.child(self.button(
                            format!("predict-{i}"),
                            option.clone(),
                            Action::Predict(PredictionAnswer::Choice(option.clone())),
                            cx,
                        ));
                    }
                }
                PredictionCheck::Number { .. } => {
                    root = root.child(self.number.clone()).child(self.button(
                        "predict-number".into(),
                        "Check prediction".into(),
                        Action::Number,
                        cx,
                    ));
                }
            }
        }
        root
    }
}
