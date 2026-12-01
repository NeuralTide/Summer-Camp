//! Voice teacher plumbing for Summer Camp.
//!
//! Local AI is optional and lives in external servers the app talks to over
//! HTTP; nothing here embeds a model. Without any server, the app uses the
//! agent CLI for text and voice is unavailable.
//!
//! - [`config`]: the persisted settings (`VoiceConfig`, camelCase JSON).
//! - [`discovery`]: probe localhost for Ollama, llama.cpp, LM Studio,
//!   Kokoro, speaches, whisper.cpp and Piper; list models; health checks.
//! - [`llm`]: the [`Llm`] trait and a streaming OpenAI/Ollama client with
//!   tool calling, cancellation, usage and timeouts.
//! - [`speech`]: speech-to-text and text-to-speech clients.
//! - [`audio`]: capture/playback traits, the [`Player`] queue, cpal devices.
//! - [`vad`]: voice activity and end-of-utterance detection.
//! - [`chunker`] and [`speakable`]: streamed text to speakable sentences.
//! - [`pipeline`]: sentences to pipelined TTS to playback, with timings.
//! - [`session`]: [`VoiceSession`], the whole loop behind a channel API for
//!   the GPUI thread.

pub mod audio;
pub mod chunker;
pub mod config;
pub mod discovery;
pub mod error;
pub mod llm;
pub mod pipeline;
pub mod session;
pub mod speakable;
pub mod speech;
pub mod vad;
pub mod wav;

pub use audio::{
    AudioSink, AudioSource, PlaybackEvent, Player, PushSource, PushSourceHandle, VirtualSink,
};
pub use chunker::SentenceChunker;
pub use config::{
    AudioConfig, LlmApi, LlmEndpoint, SttApi, SttEndpoint, TtsApi, TtsEndpoint, TurnConfig,
    TurnMode, VoiceConfig,
};
pub use discovery::{DiscoveredServer, Health, HealthReport, ServerKind};
pub use error::{Result, VoiceError};
pub use llm::{
    CancellationToken, ChatMessage, ChatRequest, ChatResponse, FinishReason, Llm, LlmEvent,
    LlmStream, LocalLlm, Role, ToolCall, ToolSpec, Usage,
};
pub use pipeline::{SentenceTiming, WordTiming};
pub use session::{ToolHandler, VoiceEvent, VoiceSession, VoiceSessionBuilder};
pub use speakable::{speak_math, speakable};
pub use speech::{SttClient, Transcript, TtsClient};
pub use wav::AudioClip;
