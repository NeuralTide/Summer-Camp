//! [`VoiceSession`]: the full voice loop behind a synchronous API.
//!
//! The session owns a small tokio runtime, so the GPUI thread just calls
//! methods (they never block) and reads [`VoiceEvent`]s from a channel,
//! with `recv_async` from a GPUI task or `try_recv` on a timer.
//!
//! One turn: microphone → VAD (or push-to-talk) → STT → [`Llm`] (with tool
//! calls) → sentence chunker → pipelined TTS → playback. Learner speech
//! during playback interrupts it (barge-in) and starts a new turn.

use crate::audio::{AudioSink, AudioSource, PlaybackEvent, Player};
use crate::config::{TurnMode, VoiceConfig};
use crate::error::{Result, VoiceError};
use crate::llm::{
    CancellationToken, ChatMessage, ChatRequest, Llm, LlmEvent, LocalLlm, ToolCall, ToolSpec, Usage,
};
use crate::pipeline::{PipelineEvent, SentenceTiming, Speaker, Synthesizer, Transcriber};
use crate::speech::{SttClient, TtsClient};
use crate::vad::{UtteranceDetector, UtteranceParams, VadEvent};
use futures_util::StreamExt;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

/// What the session reports to the UI.
#[derive(Debug, Clone, PartialEq)]
pub enum VoiceEvent {
    /// The microphone is open and waiting for speech.
    Listening,
    /// The microphone is closed.
    StoppedListening,
    UserSpeechStarted,
    /// The learner stopped talking; transcription is under way.
    UserSpeechEnded,
    /// Text so far, when the STT server streams.
    PartialTranscript {
        text: String,
    },
    FinalTranscript {
        text: String,
    },
    /// Raw reply text as the model streams it (for a chat transcript).
    AssistantDelta {
        text: String,
    },
    /// A complete sentence of the reply, as written (markdown).
    AssistantSentence {
        index: u64,
        text: String,
    },
    /// Its audio is queued; carries estimated word timings for highlighting.
    SentenceAudio(SentenceTiming),
    /// Playback reached this sentence / finished it.
    SentenceStarted {
        index: u64,
    },
    SentenceFinished {
        index: u64,
    },
    SpeakingStarted,
    SpeakingStopped {
        interrupted: bool,
    },
    ToolCall {
        call: ToolCall,
    },
    ToolResult {
        id: String,
        content: String,
    },
    /// The model finished its reply (audio may still be playing).
    TurnFinished {
        text: String,
        usage: Option<Usage>,
    },
    Error {
        message: String,
    },
}

/// Runs the model's tool calls. Called on a blocking thread, so it may do I/O.
pub trait ToolHandler: Send + Sync {
    /// Returns the tool's result as text (often JSON) for the model.
    fn call(&self, call: &ToolCall) -> std::result::Result<String, String>;
}

enum Command {
    StartListening,
    StopListening,
    PushToTalk(bool),
    SetMode(TurnMode),
    Interrupt,
    SendText(String),
    Speak(String),
    SetSystemPrompt(String),
    ClearHistory,
    Audio(Vec<f32>),
    Playback(PlaybackEvent),
    TurnDone(u64),
    Shutdown,
}

pub struct VoiceSessionBuilder {
    config: VoiceConfig,
    llm: Option<Arc<dyn Llm>>,
    synth: Option<Arc<dyn Synthesizer>>,
    transcriber: Option<Arc<dyn Transcriber>>,
    source: Option<Box<dyn AudioSource>>,
    sink: Option<Box<dyn AudioSink>>,
    system_prompt: String,
    tools: Vec<ToolSpec>,
    tool_handler: Option<Arc<dyn ToolHandler>>,
    max_tool_rounds: usize,
}

impl VoiceSessionBuilder {
    /// Use this model instead of the configured local one (e.g. the agent CLI).
    pub fn llm(mut self, llm: Arc<dyn Llm>) -> Self {
        self.llm = Some(llm);
        self
    }
    pub fn synthesizer(mut self, s: Arc<dyn Synthesizer>) -> Self {
        self.synth = Some(s);
        self
    }
    pub fn transcriber(mut self, t: Arc<dyn Transcriber>) -> Self {
        self.transcriber = Some(t);
        self
    }
    pub fn audio_source(mut self, s: Box<dyn AudioSource>) -> Self {
        self.source = Some(s);
        self
    }
    pub fn audio_sink(mut self, s: Box<dyn AudioSink>) -> Self {
        self.sink = Some(s);
        self
    }
    pub fn system_prompt(mut self, p: impl Into<String>) -> Self {
        self.system_prompt = p.into();
        self
    }
    pub fn tools(mut self, tools: Vec<ToolSpec>, handler: Arc<dyn ToolHandler>) -> Self {
        self.tools = tools;
        self.tool_handler = Some(handler);
        self
    }
    pub fn max_tool_rounds(mut self, n: usize) -> Self {
        self.max_tool_rounds = n;
        self
    }

    /// Start the session. Without an explicit source/sink, the system's
    /// default devices are used (feature `device`); without one at all,
    /// listening reports an error and replies are text-only.
    pub fn build(self) -> Result<VoiceSession> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("camp-voice")
            .enable_all()
            .build()
            .map_err(|e| VoiceError::Audio(format!("could not start the voice runtime: {e}")))?;
        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let (ev_tx, ev_rx) = flume::unbounded();

        let llm: Option<Arc<dyn Llm>> = self.llm.or_else(|| {
            self.config
                .llm
                .clone()
                .map(|ep| Arc::new(LocalLlm::new(ep)) as Arc<dyn Llm>)
        });
        let synth: Option<Arc<dyn Synthesizer>> = self.synth.or_else(|| {
            self.config
                .tts
                .clone()
                .map(|ep| Arc::new(TtsClient::new(ep)) as Arc<dyn Synthesizer>)
        });
        let transcriber: Option<Arc<dyn Transcriber>> = self.transcriber.or_else(|| {
            self.config
                .stt
                .clone()
                .map(|ep| Arc::new(SttClient::new(ep)) as Arc<dyn Transcriber>)
        });

        #[cfg(feature = "device")]
        let source = self.source.or_else(|| {
            Some(Box::new(crate::audio::cpal_backend::CpalSource::new(
                self.config.audio.input_device.clone(),
            )) as Box<dyn AudioSource>)
        });
        #[cfg(not(feature = "device"))]
        let source = self.source;

        let player = Player::new();
        player.set_volume(self.config.audio.volume);
        let (pb_tx, pb_rx) = flume::unbounded();
        player.set_event_sender(pb_tx);

        #[cfg(feature = "device")]
        let sink = if synth.is_some() {
            self.sink.or_else(|| {
                Some(Box::new(crate::audio::cpal_backend::CpalSink::new(
                    self.config.audio.output_device.clone(),
                )) as Box<dyn AudioSink>)
            })
        } else {
            self.sink
        };
        #[cfg(not(feature = "device"))]
        let sink = self.sink;

        let mut sink = sink;
        let mut synth = synth;
        if let Some(s) = sink.as_mut()
            && let Err(e) = s.start(player.clone())
        {
            let _ = ev_tx.send(VoiceEvent::Error {
                message: format!("speaker unavailable, replies will be text only: {e}"),
            });
            synth = None;
            sink = None;
        }
        if sink.is_none() {
            synth = None;
        }

        // Forward playback events into the actor.
        let fwd = cmd_tx.clone();
        runtime.spawn(async move {
            while let Ok(e) = pb_rx.recv_async().await {
                if fwd.send(Command::Playback(e)).is_err() {
                    break;
                }
            }
        });

        let turn = &self.config.turn;
        let actor = Actor {
            config: self.config.clone(),
            mode: turn.mode,
            listening: false,
            detector: UtteranceDetector::energy(turn.threshold_db, UtteranceParams::from(turn)),
            ptt: None,
            speaking: false,
            source,
            sink,
            speaker: Speaker::new(synth, player.clone()),
            llm,
            transcriber,
            shared: Arc::new(Shared {
                history: Mutex::new(Vec::new()),
                system_prompt: Mutex::new(self.system_prompt),
                tools: self.tools,
                tool_handler: self.tool_handler,
                max_tool_rounds: self.max_tool_rounds,
            }),
            events: ev_tx.clone(),
            cmd_tx: cmd_tx.clone(),
            turn: None,
            turn_seq: 0,
        };
        runtime.spawn(actor.run(cmd_rx));
        Ok(VoiceSession {
            cmd_tx,
            events: ev_rx,
            player,
            runtime: Some(runtime),
        })
    }
}

/// A live voice conversation. Dropping it closes the microphone and stops playback.
pub struct VoiceSession {
    cmd_tx: mpsc::UnboundedSender<Command>,
    events: flume::Receiver<VoiceEvent>,
    player: Player,
    runtime: Option<tokio::runtime::Runtime>,
}

impl VoiceSession {
    pub fn builder(config: VoiceConfig) -> VoiceSessionBuilder {
        VoiceSessionBuilder {
            config,
            llm: None,
            synth: None,
            transcriber: None,
            source: None,
            sink: None,
            system_prompt: String::new(),
            tools: Vec::new(),
            tool_handler: None,
            max_tool_rounds: 4,
        }
    }

    /// The event stream. Clones share one queue (each event goes to one reader).
    pub fn events(&self) -> flume::Receiver<VoiceEvent> {
        self.events.clone()
    }

    fn send(&self, c: Command) {
        let _ = self.cmd_tx.send(c);
    }

    /// Open the microphone. In hands-free mode the VAD then starts turns by itself.
    pub fn start_listening(&self) {
        self.send(Command::StartListening);
    }
    /// Close the microphone (any turn in progress carries on).
    pub fn stop_listening(&self) {
        self.send(Command::StopListening);
    }
    /// Talk key pressed (`true`) or released (`false`). Pressing opens the
    /// microphone if needed and interrupts the teacher.
    pub fn push_to_talk(&self, pressed: bool) {
        self.send(Command::PushToTalk(pressed));
    }
    pub fn set_mode(&self, mode: TurnMode) {
        self.send(Command::SetMode(mode));
    }
    /// Stop speaking and abandon the current reply.
    pub fn interrupt(&self) {
        self.send(Command::Interrupt);
    }
    /// A typed message: runs a turn exactly as if it had been spoken.
    pub fn send_text(&self, text: impl Into<String>) {
        self.send(Command::SendText(text.into()));
    }
    /// Read `text` aloud without asking the model (lecture mode). It is
    /// added to the history so follow-up questions have context.
    pub fn speak(&self, text: impl Into<String>) {
        self.send(Command::Speak(text.into()));
    }
    pub fn set_system_prompt(&self, prompt: impl Into<String>) {
        self.send(Command::SetSystemPrompt(prompt.into()));
    }
    pub fn clear_history(&self) {
        self.send(Command::ClearHistory);
    }
    pub fn set_volume(&self, volume: f32) {
        self.player.set_volume(volume);
    }
    pub fn is_speaking(&self) -> bool {
        self.player.is_playing()
    }
}

impl Drop for VoiceSession {
    fn drop(&mut self) {
        self.send(Command::Shutdown);
        self.player.interrupt();
        if let Some(rt) = self.runtime.take() {
            rt.shutdown_timeout(std::time::Duration::from_millis(500));
        }
    }
}

struct Shared {
    history: Mutex<Vec<ChatMessage>>,
    system_prompt: Mutex<String>,
    tools: Vec<ToolSpec>,
    tool_handler: Option<Arc<dyn ToolHandler>>,
    max_tool_rounds: usize,
}

impl Shared {
    fn push(&self, m: ChatMessage) {
        self.history
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(m);
    }
    fn request(&self) -> ChatRequest {
        let mut messages = Vec::new();
        let sys = self
            .system_prompt
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if !sys.is_empty() {
            messages.push(ChatMessage::system(sys));
        }
        messages.extend(
            self.history
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .cloned(),
        );
        ChatRequest {
            messages,
            tools: self.tools.clone(),
            ..Default::default()
        }
    }
}

enum TurnInput {
    Audio(Vec<f32>),
    Text(String),
    Lecture(String),
}

struct Actor {
    config: VoiceConfig,
    mode: TurnMode,
    listening: bool,
    detector: UtteranceDetector,
    ptt: Option<Vec<f32>>,
    speaking: bool,
    source: Option<Box<dyn AudioSource>>,
    sink: Option<Box<dyn AudioSink>>,
    speaker: Speaker,
    llm: Option<Arc<dyn Llm>>,
    transcriber: Option<Arc<dyn Transcriber>>,
    shared: Arc<Shared>,
    events: flume::Sender<VoiceEvent>,
    cmd_tx: mpsc::UnboundedSender<Command>,
    turn: Option<(u64, CancellationToken)>,
    turn_seq: u64,
}

impl Actor {
    fn emit(&self, e: VoiceEvent) {
        let _ = self.events.send(e);
    }

    fn error(&self, e: impl std::fmt::Display) {
        self.emit(VoiceEvent::Error {
            message: e.to_string(),
        });
    }

    async fn run(mut self, mut rx: mpsc::UnboundedReceiver<Command>) {
        while let Some(cmd) = rx.recv().await {
            match cmd {
                Command::StartListening => self.start_listening(),
                Command::StopListening => self.stop_listening(),
                Command::PushToTalk(down) => self.push_to_talk(down),
                Command::SetMode(m) => {
                    self.mode = m;
                    self.detector.reset();
                    self.ptt = None;
                }
                Command::Interrupt => self.interrupt(),
                Command::SendText(t) => self.start_turn(TurnInput::Text(t)),
                Command::Speak(t) => self.start_turn(TurnInput::Lecture(t)),
                Command::SetSystemPrompt(p) => {
                    *self
                        .shared
                        .system_prompt
                        .lock()
                        .unwrap_or_else(|e| e.into_inner()) = p
                }
                Command::ClearHistory => self
                    .shared
                    .history
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clear(),
                Command::Audio(samples) => self.on_audio(&samples),
                Command::Playback(e) => self.on_playback(e),
                Command::TurnDone(seq) => {
                    if self.turn.as_ref().is_some_and(|(s, _)| *s == seq) {
                        self.turn = None;
                    }
                }
                Command::Shutdown => break,
            }
        }
        self.interrupt();
        if let Some(s) = self.source.as_mut() {
            s.stop();
        }
        if let Some(s) = self.sink.as_mut() {
            s.stop();
        }
    }

    fn start_listening(&mut self) {
        if self.listening {
            return;
        }
        if self.transcriber.is_none() {
            self.error(VoiceError::NotConfigured("speech-to-text"));
            return;
        }
        let Some(source) = self.source.as_mut() else {
            self.error(VoiceError::Audio("no microphone available".into()));
            return;
        };
        let tx = self.cmd_tx.clone();
        match source.start(Box::new(move |s: &[f32]| {
            let _ = tx.send(Command::Audio(s.to_vec()));
        })) {
            Ok(()) => {
                self.listening = true;
                self.detector.reset();
                self.emit(VoiceEvent::Listening);
            }
            Err(e) => self.error(e),
        }
    }

    fn stop_listening(&mut self) {
        if !self.listening {
            return;
        }
        if let Some(s) = self.source.as_mut() {
            s.stop();
        }
        self.listening = false;
        self.ptt = None;
        self.detector.reset();
        self.emit(VoiceEvent::StoppedListening);
    }

    fn push_to_talk(&mut self, down: bool) {
        if down {
            if !self.listening {
                self.start_listening();
                if !self.listening {
                    return;
                }
            }
            self.interrupt();
            self.ptt = Some(Vec::new());
            self.emit(VoiceEvent::UserSpeechStarted);
        } else if let Some(audio) = self.ptt.take() {
            self.emit(VoiceEvent::UserSpeechEnded);
            // Under 150 ms is a tap, not speech.
            if audio.len() > crate::vad::SAMPLE_RATE as usize * 15 / 100 {
                self.start_turn(TurnInput::Audio(audio));
            }
        }
    }

    fn on_audio(&mut self, samples: &[f32]) {
        if !self.listening {
            return;
        }
        if let Some(buf) = self.ptt.as_mut() {
            let cap = self.config.turn.max_utterance_ms as usize * crate::vad::SAMPLE_RATE as usize
                / 1000;
            if buf.len() < cap {
                buf.extend_from_slice(samples);
            }
            return;
        }
        if self.mode != TurnMode::HandsFree {
            return;
        }
        for ev in self.detector.push(samples) {
            match ev {
                VadEvent::SpeechStarted => {
                    if self.speaking && !self.config.turn.barge_in {
                        // No barge-in: ignore speech over the teacher.
                        self.detector.reset();
                        continue;
                    }
                    self.interrupt();
                    self.emit(VoiceEvent::UserSpeechStarted);
                }
                VadEvent::SpeechEnded { audio } => {
                    self.emit(VoiceEvent::UserSpeechEnded);
                    self.start_turn(TurnInput::Audio(audio));
                }
            }
        }
    }

    fn set_speaking(&mut self, speaking: bool) {
        self.speaking = speaking;
        let margin = if speaking {
            self.config.turn.barge_in_margin_db
        } else {
            0.0
        };
        self.detector.set_extra_margin_db(margin);
    }

    fn on_playback(&mut self, e: PlaybackEvent) {
        match e {
            PlaybackEvent::Started(index) => {
                if !self.speaking {
                    self.set_speaking(true);
                    self.emit(VoiceEvent::SpeakingStarted);
                }
                self.emit(VoiceEvent::SentenceStarted { index });
            }
            PlaybackEvent::Finished(index) => self.emit(VoiceEvent::SentenceFinished { index }),
            PlaybackEvent::Drained => {
                if self.speaking {
                    self.set_speaking(false);
                    self.emit(VoiceEvent::SpeakingStopped { interrupted: false });
                }
            }
        }
    }

    /// Cancel the reply in progress and silence playback.
    fn interrupt(&mut self) {
        if let Some((_, cancel)) = self.turn.take() {
            cancel.cancel();
        }
        let was_playing = self.speaker.player().interrupt();
        if self.speaking || was_playing {
            self.set_speaking(false);
            self.emit(VoiceEvent::SpeakingStopped { interrupted: true });
        }
    }

    fn start_turn(&mut self, input: TurnInput) {
        self.interrupt();
        if !matches!(input, TurnInput::Lecture(_)) && self.llm.is_none() {
            self.error(VoiceError::NotConfigured("a language model"));
            return;
        }
        self.turn_seq += 1;
        let seq = self.turn_seq;
        let cancel = CancellationToken::new();
        self.turn = Some((seq, cancel.clone()));
        let ctx = TurnCtx {
            llm: self.llm.clone(),
            transcriber: self.transcriber.clone(),
            speaker: self.speaker.clone(),
            shared: self.shared.clone(),
            events: self.events.clone(),
            cancel,
        };
        let done = self.cmd_tx.clone();
        tokio::spawn(async move {
            match ctx.run(input).await {
                Ok(()) | Err(VoiceError::Cancelled) => {}
                Err(e) => {
                    let _ = ctx.events.send(VoiceEvent::Error {
                        message: e.to_string(),
                    });
                }
            }
            let _ = done.send(Command::TurnDone(seq));
        });
    }
}

struct TurnCtx {
    llm: Option<Arc<dyn Llm>>,
    transcriber: Option<Arc<dyn Transcriber>>,
    speaker: Speaker,
    shared: Arc<Shared>,
    events: flume::Sender<VoiceEvent>,
    cancel: CancellationToken,
}

impl TurnCtx {
    fn emit(&self, e: VoiceEvent) {
        let _ = self.events.send(e);
    }

    fn pipeline_sink(&self) -> impl FnMut(PipelineEvent) + Send + 'static {
        let events = self.events.clone();
        move |e| {
            let _ = events.send(match e {
                PipelineEvent::Sentence { index, text } => {
                    VoiceEvent::AssistantSentence { index, text }
                }
                PipelineEvent::Queued(t) => VoiceEvent::SentenceAudio(t),
                PipelineEvent::Error(e) => VoiceEvent::Error {
                    message: format!("could not speak a sentence: {e}"),
                },
            });
        }
    }

    async fn run(&self, input: TurnInput) -> Result<()> {
        let user_text = match input {
            TurnInput::Lecture(text) => {
                self.shared.push(ChatMessage::assistant(text.clone()));
                return self
                    .speaker
                    .speak_text(&text, self.cancel.clone(), self.pipeline_sink())
                    .await;
            }
            TurnInput::Text(t) => t,
            TurnInput::Audio(audio) => {
                let stt = self
                    .transcriber
                    .clone()
                    .ok_or(VoiceError::NotConfigured("speech-to-text"))?;
                let events = self.events.clone();
                let partial = Box::new(move |t: &str| {
                    let _ = events.send(VoiceEvent::PartialTranscript {
                        text: t.to_string(),
                    });
                });
                let t = tokio::select! {
                    _ = self.cancel.cancelled() => return Err(VoiceError::Cancelled),
                    t = stt.transcribe(&audio, partial) => t?,
                };
                self.emit(VoiceEvent::FinalTranscript {
                    text: t.text.clone(),
                });
                if !t.text.chars().any(char::is_alphanumeric) {
                    return Ok(()); // noise, a cough, "[BLANK_AUDIO]"-style empties
                }
                t.text
            }
        };
        if user_text.trim().is_empty() {
            return Ok(());
        }
        let llm = self
            .llm
            .clone()
            .ok_or(VoiceError::NotConfigured("a language model"))?;
        self.shared.push(ChatMessage::user(user_text));

        let (tx, rx) = mpsc::unbounded_channel::<String>();
        let speaker = self.speaker.clone();
        let speak_cancel = self.cancel.clone();
        let sink = self.pipeline_sink();
        let speaking =
            tokio::spawn(async move { speaker.speak_deltas(rx, speak_cancel, sink).await });

        let mut said = String::new();
        let mut usage_total: Option<Usage> = None;
        let result = self
            .model_rounds(llm.as_ref(), &tx, &mut said, &mut usage_total)
            .await;
        drop(tx);
        match result {
            Ok(()) => {
                self.shared.push(ChatMessage::assistant(said.clone()));
                self.emit(VoiceEvent::TurnFinished {
                    text: said,
                    usage: usage_total,
                });
                match speaking.await {
                    Ok(r) => r,
                    Err(_) => Ok(()),
                }
            }
            Err(e) => {
                speaking.abort();
                // Keep what was already said so the model knows it was cut off.
                if !said.trim().is_empty() {
                    self.shared
                        .push(ChatMessage::assistant(format!("{said} [interrupted]")));
                }
                Err(e)
            }
        }
    }

    async fn model_rounds(
        &self,
        llm: &dyn Llm,
        tx: &mpsc::UnboundedSender<String>,
        said: &mut String,
        usage_total: &mut Option<Usage>,
    ) -> Result<()> {
        for _round in 0..=self.shared.max_tool_rounds {
            let mut stream = llm.chat(self.shared.request(), self.cancel.clone());
            let mut text = String::new();
            let mut calls = Vec::new();
            while let Some(ev) = stream.next().await {
                match ev? {
                    LlmEvent::Text(t) => {
                        text.push_str(&t);
                        let _ = tx.send(t.clone());
                        self.emit(VoiceEvent::AssistantDelta { text: t });
                    }
                    LlmEvent::ToolCall(c) => calls.push(c),
                    LlmEvent::Usage(u) => {
                        let acc = usage_total.get_or_insert_with(Usage::default);
                        acc.prompt_tokens += u.prompt_tokens;
                        acc.completion_tokens += u.completion_tokens;
                        acc.total_tokens += u.total_tokens;
                    }
                    LlmEvent::Done(_) => {}
                }
            }
            said.push_str(&text);
            let handler = match (&self.shared.tool_handler, calls.is_empty()) {
                (Some(h), false) => h.clone(),
                _ => return Ok(()),
            };
            // Separate this round's text from the next one's in the speech stream.
            if !text.is_empty() {
                let _ = tx.send("\n".into());
                said.push('\n');
            }
            self.shared
                .push(ChatMessage::assistant_with_calls(text, calls.clone()));
            for call in calls {
                self.emit(VoiceEvent::ToolCall { call: call.clone() });
                let h = handler.clone();
                let c = call.clone();
                let out = tokio::task::spawn_blocking(move || h.call(&c))
                    .await
                    .map_err(|e| VoiceError::Protocol(format!("tool handler panicked: {e}")))?;
                let content = out.unwrap_or_else(|e| format!("error: {e}"));
                self.emit(VoiceEvent::ToolResult {
                    id: call.id.clone(),
                    content: content.clone(),
                });
                self.shared.push(ChatMessage::tool_result(&call, content));
            }
            if self.cancel.is_cancelled() {
                return Err(VoiceError::Cancelled);
            }
        }
        Ok(())
    }
}
