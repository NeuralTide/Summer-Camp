//! Find local AI servers, list their models, and check they answer.
//!
//! Probing is read-only (`GET`s on listing routes) with short timeouts, so it
//! is safe to run at startup. A refused connection returns at once; a port
//! held by something unrelated costs at most one timeout per route.

use crate::config::{LlmApi, LlmEndpoint, SttApi, SttEndpoint, TtsApi, TtsEndpoint, VoiceConfig};
use crate::error::{Result, VoiceError, join_url};
use crate::llm::{CancellationToken, ChatMessage, ChatRequest, Llm, LocalLlm, collect};
use crate::speech::{SttClient, TtsClient};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::{Duration, Instant};

/// Ports the usual local servers listen on by default.
pub const DEFAULT_PORTS: &[(u16, &str)] = &[
    (11434, "Ollama"),
    (8080, "llama.cpp / whisper.cpp server"),
    (1234, "LM Studio"),
    (8880, "Kokoro-FastAPI"),
    (8000, "speaches / faster-whisper-server"),
    (5000, "Piper HTTP server"),
];

pub fn default_candidates() -> Vec<String> {
    DEFAULT_PORTS
        .iter()
        .map(|(p, _)| format!("http://127.0.0.1:{p}"))
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ServerKind {
    /// Native Ollama API (it also serves `/v1`, but the native route is used).
    Ollama,
    /// Anything that serves `GET /v1/models`.
    OpenAiCompatible,
    /// whisper.cpp's bundled server (`POST /inference`).
    WhisperCpp,
    /// Piper's HTTP server.
    Piper,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredServer {
    pub base_url: String,
    pub kind: ServerKind,
    /// Best guess at the product, from the port and responses.
    pub label: String,
    pub llm_models: Vec<String>,
    pub stt_models: Vec<String>,
    pub tts_models: Vec<String>,
    pub voices: Vec<String>,
    /// True when the server speaks the protocol but has no models of that
    /// kind listed (whisper.cpp and Piper serve one fixed model).
    pub serves_stt: bool,
    pub serves_tts: bool,
}

impl DiscoveredServer {
    fn new(base_url: &str, kind: ServerKind) -> Self {
        let port_label = base_url
            .rsplit(':')
            .next()
            .and_then(|p| p.trim_end_matches('/').parse::<u16>().ok())
            .and_then(|p| DEFAULT_PORTS.iter().find(|(dp, _)| *dp == p))
            .map(|(_, l)| l.to_string())
            .unwrap_or_else(|| "local server".into());
        let label = match kind {
            ServerKind::Ollama => "Ollama".into(),
            ServerKind::WhisperCpp => "whisper.cpp server".into(),
            ServerKind::Piper => "Piper HTTP server".into(),
            ServerKind::OpenAiCompatible => port_label,
        };
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            kind,
            label,
            llm_models: vec![],
            stt_models: vec![],
            tts_models: vec![],
            voices: vec![],
            serves_stt: false,
            serves_tts: false,
        }
    }
}

fn probe_client(timeout: Duration) -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(timeout)
        .timeout(timeout)
        .build()
        .expect("reqwest client builds with static options")
}

async fn get_json(http: &reqwest::Client, url: &str) -> Option<Value> {
    let resp = http.get(url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    resp.json().await.ok()
}

/// Sort a model id into speech-to-text, text-to-speech or chat by its name.
/// Returns `None` for embedding/reranking models, which are no use here.
pub fn classify_model(id: &str) -> Option<ModelRole> {
    let l = id.to_ascii_lowercase();
    if ["embed", "rerank", "bge-", "nomic-embed"]
        .iter()
        .any(|k| l.contains(k))
    {
        return None;
    }
    if [
        "whisper",
        "transcri",
        "parakeet",
        "stt",
        "canary",
        "moonshine",
    ]
    .iter()
    .any(|k| l.contains(k))
    {
        return Some(ModelRole::Stt);
    }
    if [
        "kokoro",
        "piper",
        "tts",
        "xtts",
        "orpheus",
        "speech",
        "chatterbox",
        "f5-",
    ]
    .iter()
    .any(|k| l.contains(k))
    {
        return Some(ModelRole::Tts);
    }
    Some(ModelRole::Llm)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelRole {
    Llm,
    Stt,
    Tts,
}

/// Probe one base URL. `None` when nothing recognisable answers.
pub async fn probe(base_url: &str, timeout: Duration) -> Option<DiscoveredServer> {
    let http = probe_client(timeout);
    // Ollama first: it also answers /v1/models, but the native API reports more.
    if let Some(v) = get_json(&http, &join_url(base_url, "/api/tags")).await
        && let Some(models) = v.get("models").and_then(Value::as_array)
    {
        let mut s = DiscoveredServer::new(base_url, ServerKind::Ollama);
        s.llm_models = models
            .iter()
            .filter_map(|m| {
                m.get("name")
                    .or_else(|| m.get("model"))
                    .and_then(Value::as_str)
            })
            .filter(|n| classify_model(n).is_some())
            .map(str::to_string)
            .collect();
        return Some(s);
    }
    if let Some(v) = get_json(&http, &join_url(base_url, "/v1/models")).await
        && let Some(data) = v.get("data").and_then(Value::as_array)
    {
        let mut s = DiscoveredServer::new(base_url, ServerKind::OpenAiCompatible);
        for id in data
            .iter()
            .filter_map(|m| m.get("id").and_then(Value::as_str))
        {
            match classify_model(id) {
                Some(ModelRole::Llm) => s.llm_models.push(id.into()),
                Some(ModelRole::Stt) => s.stt_models.push(id.into()),
                Some(ModelRole::Tts) => s.tts_models.push(id.into()),
                None => {}
            }
        }
        s.serves_stt = !s.stt_models.is_empty();
        s.serves_tts = !s.tts_models.is_empty();
        // Kokoro-FastAPI lists its voices here.
        if s.serves_tts
            && let Some(v) = get_json(&http, &join_url(base_url, "/v1/audio/voices")).await
            && let Some(voices) = v.get("voices").and_then(Value::as_array)
        {
            s.voices = voices
                .iter()
                .filter_map(|v| v.as_str().or_else(|| v.get("id").and_then(Value::as_str)))
                .map(str::to_string)
                .collect();
        }
        return Some(s);
    }
    // Piper's server lists voices at /voices.
    if let Some(v) = get_json(&http, &join_url(base_url, "/voices")).await
        && (v.is_object() || v.is_array())
    {
        let mut s = DiscoveredServer::new(base_url, ServerKind::Piper);
        s.serves_tts = true;
        s.voices = match &v {
            Value::Object(m) => m.keys().cloned().collect(),
            Value::Array(a) => a
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect(),
            _ => vec![],
        };
        return Some(s);
    }
    // whisper.cpp's server has no listing route; its index page names it.
    if let Ok(resp) = http.get(join_url(base_url, "/")).send().await
        && resp.status().is_success()
        && let Ok(body) = resp.text().await
        && body.to_ascii_lowercase().contains("whisper")
    {
        let mut s = DiscoveredServer::new(base_url, ServerKind::WhisperCpp);
        s.serves_stt = true;
        return Some(s);
    }
    None
}

/// Probe every candidate at once and return what answered, in candidate order.
pub async fn discover(candidates: &[String], timeout: Duration) -> Vec<DiscoveredServer> {
    let probes = candidates.iter().map(|c| probe(c, timeout));
    futures_util::future::join_all(probes)
        .await
        .into_iter()
        .flatten()
        .collect()
}

/// Probe the default local ports. Blocking; safe to call from any thread
/// that is not itself inside a tokio runtime.
pub fn discover_local_blocking(timeout: Duration) -> Vec<DiscoveredServer> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a current-thread runtime always builds");
    rt.block_on(discover(&default_candidates(), timeout))
}

/// Fill the empty slots of `current` from what discovery found. Slots the
/// user already configured are left alone.
pub fn fill_from_discovery(current: &VoiceConfig, found: &[DiscoveredServer]) -> VoiceConfig {
    let mut c = current.clone();
    if c.llm.is_none()
        && let Some(s) = found.iter().find(|s| !s.llm_models.is_empty())
    {
        c.llm = Some(LlmEndpoint {
            api: if s.kind == ServerKind::Ollama {
                LlmApi::Ollama
            } else {
                LlmApi::OpenAi
            },
            base_url: s.base_url.clone(),
            model: s.llm_models[0].clone(),
            ..Default::default()
        });
    }
    if c.stt.is_none()
        && let Some(s) = found.iter().find(|s| s.serves_stt)
    {
        c.stt = Some(SttEndpoint {
            api: if s.kind == ServerKind::WhisperCpp {
                SttApi::WhisperCpp
            } else {
                SttApi::OpenAi
            },
            base_url: s.base_url.clone(),
            model: s.stt_models.first().cloned().unwrap_or_default(),
            ..Default::default()
        });
    }
    if c.tts.is_none()
        && let Some(s) = found.iter().find(|s| s.serves_tts)
    {
        c.tts = Some(TtsEndpoint {
            api: if s.kind == ServerKind::Piper {
                TtsApi::Piper
            } else {
                TtsApi::OpenAi
            },
            base_url: s.base_url.clone(),
            model: s
                .tts_models
                .iter()
                .find(|m| m.contains("kokoro"))
                .or(s.tts_models.first())
                .cloned()
                .unwrap_or_default(),
            voice: s
                .voices
                .iter()
                .find(|v| *v == "af_heart")
                .or(s.voices.first())
                .cloned()
                .unwrap_or_default(),
            ..Default::default()
        });
    }
    c
}

/// List the models an LLM endpoint offers.
pub async fn list_llm_models(ep: &LlmEndpoint, timeout: Duration) -> Result<Vec<String>> {
    let s = probe(&ep.base_url, timeout)
        .await
        .ok_or_else(|| VoiceError::Unreachable {
            url: ep.base_url.clone(),
            message: "no Ollama or OpenAI-compatible server answered".into(),
        })?;
    Ok(s.llm_models)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Health {
    pub ok: bool,
    pub latency_ms: u64,
    /// What went wrong, or a short note on what was checked.
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct HealthReport {
    pub llm: Option<Health>,
    pub stt: Option<Health>,
    pub tts: Option<Health>,
}

fn health_of<T>(start: Instant, r: Result<T>, ok_detail: impl FnOnce(T) -> String) -> Health {
    let latency_ms = start.elapsed().as_millis() as u64;
    match r {
        Ok(v) => Health {
            ok: true,
            latency_ms,
            detail: ok_detail(v),
        },
        Err(e) => Health {
            ok: false,
            latency_ms,
            detail: e.to_string(),
        },
    }
}

/// Exercise each configured endpoint end to end with a tiny request: a
/// one-token chat, a short synthesis, and a transcription of that synthesis
/// (or of silence when TTS is absent). Unconfigured slots stay `None`.
pub async fn health_check(config: &VoiceConfig, timeout: Duration) -> HealthReport {
    let mut report = HealthReport::default();
    if let Some(ep) = &config.llm {
        let start = Instant::now();
        let llm = LocalLlm::new(LlmEndpoint {
            first_token_timeout_ms: timeout.as_millis() as u64,
            idle_timeout_ms: timeout.as_millis() as u64,
            ..ep.clone()
        });
        let req = ChatRequest {
            messages: vec![ChatMessage::user("Reply with the word ok.")],
            max_tokens: Some(8),
            ..Default::default()
        };
        let r = tokio::time::timeout(
            timeout * 2,
            collect(llm.chat(req, CancellationToken::new())),
        )
        .await
        .unwrap_or(Err(VoiceError::Timeout("the model")));
        report.llm = Some(health_of(start, r, |resp| {
            format!("model {} replied {:?}", ep.model, resp.text.trim())
        }));
    }
    let mut sample = None;
    if let Some(ep) = &config.tts {
        let start = Instant::now();
        let tts = TtsClient::new(TtsEndpoint {
            timeout_ms: timeout.as_millis() as u64,
            ..ep.clone()
        });
        let r = tts.synthesize("Hello.").await;
        report.tts = Some(health_of(
            start,
            r.as_ref().map(|c| c.duration_ms()).map_err(clone_err),
            |ms| format!("synthesised {ms} ms of audio"),
        ));
        sample = r.ok();
    }
    if let Some(ep) = &config.stt {
        let start = Instant::now();
        let stt = SttClient::new(SttEndpoint {
            timeout_ms: timeout.as_millis() as u64,
            stream: false,
            ..ep.clone()
        });
        let audio = match &sample {
            Some(c) => {
                crate::wav::resample(&c.samples, c.sample_rate, crate::speech::STT_SAMPLE_RATE)
            }
            None => vec![0.0; 8_000],
        };
        let r = stt.transcribe(&audio, |_| {}).await;
        report.stt = Some(health_of(start, r, |t| format!("heard {:?}", t.text)));
    }
    report
}

fn clone_err(e: &VoiceError) -> VoiceError {
    VoiceError::Protocol(e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_model_names() {
        assert_eq!(
            classify_model("Systran/faster-whisper-small.en"),
            Some(ModelRole::Stt)
        );
        assert_eq!(
            classify_model("speaches-ai/Kokoro-82M-v1.0-ONNX"),
            Some(ModelRole::Tts)
        );
        assert_eq!(classify_model("tts-1"), Some(ModelRole::Tts));
        assert_eq!(classify_model("qwen3:0.6b"), Some(ModelRole::Llm));
        assert_eq!(classify_model("nomic-embed-text"), None);
    }
}
