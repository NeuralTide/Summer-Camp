//! Settings for the optional local servers, as the app persists them.
//!
//! The struct lives under a `voice` key in the app's `config.json`, so every
//! field is camelCase and every field has a default: an old or partial file
//! still loads. Nothing here is required. With no LLM configured the tutor
//! uses the agent-CLI path; with no STT or TTS configured, voice is off.

use serde::{Deserialize, Serialize};
use std::time::Duration;

/// Everything the voice teacher needs to know about local servers and turn-taking.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct VoiceConfig {
    /// Local chat model. `None` means "use the agent CLI".
    pub llm: Option<LlmEndpoint>,
    /// Speech-to-text server. `None` means voice input is unavailable.
    pub stt: Option<SttEndpoint>,
    /// Text-to-speech server. `None` means replies are not spoken.
    pub tts: Option<TtsEndpoint>,
    pub turn: TurnConfig,
    pub audio: AudioConfig,
}

impl VoiceConfig {
    /// Voice input and output both have a server configured.
    pub fn voice_available(&self) -> bool {
        self.stt.is_some() && self.tts.is_some()
    }
}

/// Which wire protocol a chat server speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum LlmApi {
    /// `POST /v1/chat/completions` with SSE streaming: llama.cpp server,
    /// LM Studio, vLLM, speaches, Ollama's compatibility layer, and so on.
    #[default]
    OpenAi,
    /// Ollama's native `POST /api/chat` with NDJSON streaming.
    Ollama,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LlmEndpoint {
    pub api: LlmApi,
    /// Server root without the `/v1` suffix, e.g. `http://127.0.0.1:11434`.
    pub base_url: String,
    pub model: String,
    /// Sent as a bearer token when set. Local servers mostly ignore it.
    pub api_key: Option<String>,
    pub temperature: Option<f32>,
    pub max_tokens: Option<u32>,
    /// How long to wait for the first streamed token.
    pub first_token_timeout_ms: u64,
    /// How long a stream may go quiet between chunks before it is abandoned.
    pub idle_timeout_ms: u64,
}

impl Default for LlmEndpoint {
    fn default() -> Self {
        Self {
            api: LlmApi::OpenAi,
            base_url: String::new(),
            model: String::new(),
            api_key: None,
            temperature: None,
            max_tokens: None,
            first_token_timeout_ms: 60_000,
            idle_timeout_ms: 30_000,
        }
    }
}

impl LlmEndpoint {
    pub fn first_token_timeout(&self) -> Duration {
        Duration::from_millis(self.first_token_timeout_ms)
    }
    pub fn idle_timeout(&self) -> Duration {
        Duration::from_millis(self.idle_timeout_ms)
    }
}

/// Which wire protocol a speech-to-text server speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum SttApi {
    /// `POST /v1/audio/transcriptions` (multipart): faster-whisper-server /
    /// speaches, LocalAI, whisper.cpp builds that expose the OpenAI route.
    #[default]
    OpenAi,
    /// whisper.cpp's bundled `server`: `POST /inference` (multipart).
    WhisperCpp,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SttEndpoint {
    pub api: SttApi,
    pub base_url: String,
    /// e.g. `Systran/faster-whisper-small.en`. whisper.cpp ignores it.
    pub model: String,
    /// ISO-639-1 hint such as `en`; `None` lets the server detect it.
    pub language: Option<String>,
    pub api_key: Option<String>,
    /// Ask for a streamed (SSE) transcription and surface partial text.
    /// Only some servers support it; the client falls back to the final text.
    pub stream: bool,
    pub timeout_ms: u64,
}

impl Default for SttEndpoint {
    fn default() -> Self {
        Self {
            api: SttApi::OpenAi,
            base_url: String::new(),
            model: String::new(),
            language: None,
            api_key: None,
            stream: false,
            timeout_ms: 30_000,
        }
    }
}

/// Which wire protocol a text-to-speech server speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum TtsApi {
    /// `POST /v1/audio/speech` returning WAV: Kokoro-FastAPI, speaches, LocalAI.
    #[default]
    OpenAi,
    /// Piper's HTTP server (`python -m piper.http_server`): `POST /` with
    /// `{"text": ...}` returning WAV.
    Piper,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TtsEndpoint {
    pub api: TtsApi,
    pub base_url: String,
    /// e.g. `kokoro`, or `speaches-ai/Kokoro-82M-v1.0-ONNX` on speaches.
    pub model: String,
    /// e.g. `af_heart`. Piper uses it as the voice name when set.
    pub voice: String,
    /// Speaking rate, 1.0 is normal.
    pub speed: f32,
    pub api_key: Option<String>,
    pub timeout_ms: u64,
}

impl Default for TtsEndpoint {
    fn default() -> Self {
        Self {
            api: TtsApi::OpenAi,
            base_url: String::new(),
            model: String::new(),
            voice: String::new(),
            speed: 1.0,
            api_key: None,
            timeout_ms: 30_000,
        }
    }
}

/// How the learner hands the turn over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum TurnMode {
    /// The VAD decides when speech starts and ends.
    #[default]
    HandsFree,
    /// Speech is captured only while the talk key is held.
    PushToTalk,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TurnConfig {
    pub mode: TurnMode,
    /// Learner speech stops the teacher mid-sentence.
    pub barge_in: bool,
    /// Silence that ends an utterance.
    pub end_silence_ms: u32,
    /// Speech must last this long before it counts as speech.
    pub min_speech_ms: u32,
    /// Audio kept from before the detected onset, so first syllables survive.
    pub pre_roll_ms: u32,
    /// Hard cap on one utterance.
    pub max_utterance_ms: u32,
    /// How far above the noise floor (dB) a frame must be to count as speech.
    pub threshold_db: f32,
    /// Extra margin (dB) while the teacher is speaking, so speaker bleed into
    /// the microphone does not interrupt it. There is no echo cancellation;
    /// headphones work best.
    pub barge_in_margin_db: f32,
}

impl Default for TurnConfig {
    fn default() -> Self {
        Self {
            mode: TurnMode::HandsFree,
            barge_in: true,
            end_silence_ms: 700,
            min_speech_ms: 120,
            pre_roll_ms: 300,
            max_utterance_ms: 30_000,
            threshold_db: 12.0,
            barge_in_margin_db: 15.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AudioConfig {
    /// Device name; `None` is the system default.
    pub input_device: Option<String>,
    pub output_device: Option<String>,
    /// Playback gain, 0.0 to 1.0.
    pub volume: f32,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            input_device: None,
            output_device: None,
            volume: 1.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_object_loads_defaults() {
        let c: VoiceConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(c, VoiceConfig::default());
        assert!(!c.voice_available());
    }

    #[test]
    fn field_names_are_camel_case() {
        let c = VoiceConfig {
            llm: Some(LlmEndpoint {
                api: LlmApi::Ollama,
                base_url: "http://127.0.0.1:11434".into(),
                model: "qwen3:0.6b".into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        let v = serde_json::to_value(&c).unwrap();
        assert_eq!(v["llm"]["api"], "ollama");
        assert_eq!(v["llm"]["baseUrl"], "http://127.0.0.1:11434");
        assert!(v["llm"].get("firstTokenTimeoutMs").is_some());
        assert_eq!(v["turn"]["mode"], "handsFree");
        assert!(v["turn"].get("endSilenceMs").is_some());
        let back: VoiceConfig = serde_json::from_value(v).unwrap();
        assert_eq!(back, c);
    }

    #[test]
    fn partial_endpoint_fills_defaults() {
        let c: VoiceConfig = serde_json::from_str(
            r#"{"tts":{"baseUrl":"http://localhost:8880","voice":"af_heart"}}"#,
        )
        .unwrap();
        let tts = c.tts.unwrap();
        assert_eq!(tts.api, TtsApi::OpenAi);
        assert_eq!(tts.speed, 1.0);
        assert_eq!(tts.timeout_ms, 30_000);
    }
}
