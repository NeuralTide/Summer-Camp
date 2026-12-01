//! Speech-to-text and text-to-speech HTTP clients.

use crate::config::{SttApi, SttEndpoint, TtsApi, TtsEndpoint};
use crate::error::{Result, VoiceError, check_status, join_url};
use crate::llm::auth;
use crate::wav::{AudioClip, decode_pcm_i16, decode_wav, encode_wav_i16};
use futures_util::StreamExt;
use reqwest::multipart::{Form, Part};
use serde_json::{Value, json};
use std::time::Duration;

/// Sample rate the capture side produces and STT servers are sent.
pub const STT_SAMPLE_RATE: u32 = 16_000;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Transcript {
    pub text: String,
    pub language: Option<String>,
}

#[derive(Clone)]
pub struct SttClient {
    endpoint: SttEndpoint,
    http: reqwest::Client,
}

impl SttClient {
    pub fn new(endpoint: SttEndpoint) -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_millis(endpoint.timeout_ms.max(1)))
            .build()
            .expect("reqwest client builds with static options");
        Self { endpoint, http }
    }

    pub fn endpoint(&self) -> &SttEndpoint {
        &self.endpoint
    }

    /// Transcribe 16 kHz mono audio. `on_partial` receives the text so far
    /// when the endpoint streams (`stream: true` and a server that supports
    /// it); otherwise it is never called.
    pub async fn transcribe(
        &self,
        samples_16k: &[f32],
        mut on_partial: impl FnMut(&str) + Send,
    ) -> Result<Transcript> {
        let wav = encode_wav_i16(samples_16k, STT_SAMPLE_RATE);
        let file = Part::bytes(wav)
            .file_name("speech.wav")
            .mime_str("audio/wav")
            .expect("static mime");
        let ep = &self.endpoint;
        let (url, mut form) = match ep.api {
            SttApi::OpenAi => {
                let mut f = Form::new()
                    .part("file", file)
                    .text("response_format", "json");
                if !ep.model.is_empty() {
                    f = f.text("model", ep.model.clone());
                }
                if ep.stream {
                    f = f.text("stream", "true");
                }
                (join_url(&ep.base_url, "/v1/audio/transcriptions"), f)
            }
            SttApi::WhisperCpp => (
                join_url(&ep.base_url, "/inference"),
                Form::new()
                    .part("file", file)
                    .text("response_format", "json")
                    .text("temperature", "0.0"),
            ),
        };
        if let Some(lang) = ep.language.as_ref().filter(|l| !l.is_empty()) {
            form = form.text("language", lang.clone());
        }
        let resp = self
            .http
            .post(&url)
            .headers(auth(&ep.api_key))
            .multipart(form)
            .send()
            .await
            .map_err(|e| VoiceError::from_reqwest(&url, e))?;
        let resp = check_status(&url, resp).await?;
        let is_sse = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with("text/event-stream"));
        if !is_sse {
            let v: Value = resp
                .json()
                .await
                .map_err(|e| VoiceError::Protocol(e.to_string()))?;
            return Ok(transcript_from_json(&v));
        }
        // Streamed transcription. Two shapes in the wild: OpenAI's typed
        // events (`transcript.text.delta` / `.done`) and speaches' plain
        // `{"text": ...}` per segment.
        let mut text = String::new();
        let mut done_text: Option<String> = None;
        let mut buf = Vec::new();
        let mut body = resp.bytes_stream();
        while let Some(chunk) = body.next().await {
            buf.extend_from_slice(&chunk.map_err(|e| VoiceError::from_reqwest(&url, e))?);
            while let Some(pos) = buf.iter().position(|&b| b == b'\n') {
                let line: Vec<u8> = buf.drain(..=pos).collect();
                let line = String::from_utf8_lossy(&line);
                let Some(data) = line.trim().strip_prefix("data:").map(str::trim) else {
                    continue;
                };
                if data == "[DONE]" || data.is_empty() {
                    continue;
                }
                let Ok(v) = serde_json::from_str::<Value>(data) else {
                    continue;
                };
                match v.get("type").and_then(Value::as_str) {
                    Some("transcript.text.delta") => {
                        text.push_str(v.get("delta").and_then(Value::as_str).unwrap_or(""));
                        on_partial(text.trim());
                    }
                    Some("transcript.text.done") => {
                        done_text = v.get("text").and_then(Value::as_str).map(str::to_string);
                    }
                    _ => {
                        if let Some(t) = v.get("text").and_then(Value::as_str) {
                            if !text.is_empty() && !text.ends_with(' ') && !t.starts_with(' ') {
                                text.push(' ');
                            }
                            text.push_str(t);
                            on_partial(text.trim());
                        }
                    }
                }
            }
        }
        Ok(Transcript {
            text: done_text.unwrap_or(text).trim().to_string(),
            language: None,
        })
    }
}

fn transcript_from_json(v: &Value) -> Transcript {
    Transcript {
        text: v
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string(),
        language: v
            .get("language")
            .and_then(Value::as_str)
            .map(str::to_string),
    }
}

#[derive(Clone)]
pub struct TtsClient {
    endpoint: TtsEndpoint,
    http: reqwest::Client,
}

impl TtsClient {
    pub fn new(endpoint: TtsEndpoint) -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_millis(endpoint.timeout_ms.max(1)))
            .build()
            .expect("reqwest client builds with static options");
        Self { endpoint, http }
    }

    pub fn endpoint(&self) -> &TtsEndpoint {
        &self.endpoint
    }

    /// Synthesise one chunk of plain spoken text (run it through
    /// [`crate::speakable`] first).
    pub async fn synthesize(&self, text: &str) -> Result<AudioClip> {
        let ep = &self.endpoint;
        let (url, body) = match ep.api {
            TtsApi::OpenAi => {
                let mut b = json!({
                    "input": text,
                    "response_format": "wav",
                    "speed": ep.speed,
                });
                if !ep.model.is_empty() {
                    b["model"] = json!(ep.model);
                }
                if !ep.voice.is_empty() {
                    b["voice"] = json!(ep.voice);
                }
                (join_url(&ep.base_url, "/v1/audio/speech"), b)
            }
            TtsApi::Piper => {
                let mut b = json!({ "text": text });
                if !ep.voice.is_empty() {
                    b["voice"] = json!(ep.voice);
                }
                if (ep.speed - 1.0).abs() > f32::EPSILON && ep.speed > 0.0 {
                    b["length_scale"] = json!(1.0 / ep.speed);
                }
                (join_url(&ep.base_url, "/"), b)
            }
        };
        let resp = self
            .http
            .post(&url)
            .headers(auth(&ep.api_key))
            .json(&body)
            .send()
            .await
            .map_err(|e| VoiceError::from_reqwest(&url, e))?;
        let resp = check_status(&url, resp).await?;
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| VoiceError::from_reqwest(&url, e))?;
        if bytes.starts_with(b"RIFF") {
            decode_wav(&bytes)
        } else if bytes.is_empty() {
            Err(VoiceError::Protocol(
                "the speech server returned no audio".into(),
            ))
        } else {
            // Some servers ignore response_format and send raw 24 kHz PCM.
            Ok(decode_pcm_i16(&bytes, 24_000))
        }
    }
}
