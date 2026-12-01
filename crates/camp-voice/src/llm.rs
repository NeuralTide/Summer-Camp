//! Streaming chat with tool calling, behind a trait the tutor can swap.
//!
//! [`Llm`] is the seam: [`LocalLlm`] talks to an OpenAI-compatible or Ollama
//! server; the agent-CLI driver (another crate) implements the same trait.
//! A call returns a stream of [`LlmEvent`]s. Dropping the stream or firing
//! the [`CancellationToken`] aborts the HTTP request.

use crate::config::{LlmApi, LlmEndpoint};
use crate::error::{Result, VoiceError, check_status, join_url};
use futures_util::StreamExt;
use futures_util::stream::BoxStream;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, VecDeque};
use std::time::Duration;
pub use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    System,
    User,
    Assistant,
    Tool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub role: Role,
    pub content: String,
    /// Calls the assistant made in this message.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<ToolCall>,
    /// For a `Tool` message: the call it answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_call_id: Option<String>,
    /// For a `Tool` message: the tool's name (Ollama wants it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl ChatMessage {
    fn new(role: Role, content: impl Into<String>) -> Self {
        Self {
            role,
            content: content.into(),
            tool_calls: vec![],
            tool_call_id: None,
            name: None,
        }
    }
    pub fn system(content: impl Into<String>) -> Self {
        Self::new(Role::System, content)
    }
    pub fn user(content: impl Into<String>) -> Self {
        Self::new(Role::User, content)
    }
    pub fn assistant(content: impl Into<String>) -> Self {
        Self::new(Role::Assistant, content)
    }
    pub fn assistant_with_calls(content: impl Into<String>, calls: Vec<ToolCall>) -> Self {
        Self {
            tool_calls: calls,
            ..Self::new(Role::Assistant, content)
        }
    }
    pub fn tool_result(call: &ToolCall, content: impl Into<String>) -> Self {
        Self {
            tool_call_id: Some(call.id.clone()),
            name: Some(call.name.clone()),
            ..Self::new(Role::Tool, content)
        }
    }
}

/// A function the model may call, in the OpenAI tools schema.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    /// JSON Schema for the arguments object.
    pub parameters: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    /// The arguments as JSON text, exactly as the model produced them.
    pub arguments: String,
}

impl ToolCall {
    pub fn arguments_json(&self) -> Result<Value> {
        if self.arguments.trim().is_empty() {
            return Ok(json!({}));
        }
        serde_json::from_str(&self.arguments)
            .map_err(|e| VoiceError::Protocol(format!("tool arguments are not JSON: {e}")))
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChatRequest {
    pub messages: Vec<ChatMessage>,
    pub tools: Vec<ToolSpec>,
    /// Overrides the endpoint's configured value.
    pub temperature: Option<f32>,
    pub max_tokens: Option<u32>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Usage {
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub total_tokens: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FinishReason {
    Stop,
    Length,
    ToolCalls,
    Other(String),
}

impl FinishReason {
    fn parse(s: &str) -> Self {
        match s {
            "stop" => Self::Stop,
            "length" => Self::Length,
            "tool_calls" | "function_call" => Self::ToolCalls,
            other => Self::Other(other.to_string()),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum LlmEvent {
    /// Visible reply text. Reasoning (`<think>` blocks, `reasoning_content`)
    /// is filtered out before it gets here.
    Text(String),
    /// A complete tool call, emitted once its arguments have finished streaming.
    ToolCall(ToolCall),
    Usage(Usage),
    /// Always the last event of a successful stream.
    Done(FinishReason),
}

pub type LlmStream = BoxStream<'static, Result<LlmEvent>>;

/// A chat backend: a local server or the agent CLI.
pub trait Llm: Send + Sync {
    /// Short label for logs and settings, e.g. `ollama qwen3:0.6b`.
    fn label(&self) -> String;
    /// Start one streamed completion. Firing `cancel` ends the stream with
    /// [`VoiceError::Cancelled`].
    fn chat(&self, request: ChatRequest, cancel: CancellationToken) -> LlmStream;
}

/// A whole reply, gathered from a stream.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChatResponse {
    pub text: String,
    pub tool_calls: Vec<ToolCall>,
    pub usage: Option<Usage>,
    pub finish_reason: Option<FinishReason>,
}

/// Drain a stream into a [`ChatResponse`].
pub async fn collect(mut stream: LlmStream) -> Result<ChatResponse> {
    let mut out = ChatResponse::default();
    while let Some(ev) = stream.next().await {
        match ev? {
            LlmEvent::Text(t) => out.text.push_str(&t),
            LlmEvent::ToolCall(c) => out.tool_calls.push(c),
            LlmEvent::Usage(u) => out.usage = Some(u),
            LlmEvent::Done(r) => out.finish_reason = Some(r),
        }
    }
    Ok(out)
}

/// A chat model served over HTTP on this machine (or anywhere).
#[derive(Clone)]
pub struct LocalLlm {
    endpoint: LlmEndpoint,
    http: reqwest::Client,
}

impl LocalLlm {
    pub fn new(endpoint: LlmEndpoint) -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(5))
            .build()
            .expect("reqwest client builds with static options");
        Self { endpoint, http }
    }

    pub fn endpoint(&self) -> &LlmEndpoint {
        &self.endpoint
    }

    fn url(&self) -> String {
        match self.endpoint.api {
            LlmApi::OpenAi => join_url(&self.endpoint.base_url, "/v1/chat/completions"),
            LlmApi::Ollama => join_url(&self.endpoint.base_url, "/api/chat"),
        }
    }

    fn body(&self, req: &ChatRequest) -> Value {
        let temperature = req.temperature.or(self.endpoint.temperature);
        let max_tokens = req.max_tokens.or(self.endpoint.max_tokens);
        match self.endpoint.api {
            LlmApi::OpenAi => {
                let mut body = json!({
                    "model": self.endpoint.model,
                    "messages": req.messages.iter().map(openai_message).collect::<Vec<_>>(),
                    "stream": true,
                    "stream_options": { "include_usage": true },
                });
                if !req.tools.is_empty() {
                    body["tools"] = tools_json(&req.tools);
                }
                if let Some(t) = temperature {
                    body["temperature"] = json!(t);
                }
                if let Some(m) = max_tokens {
                    body["max_tokens"] = json!(m);
                }
                body
            }
            LlmApi::Ollama => {
                let mut options = serde_json::Map::new();
                if let Some(t) = temperature {
                    options.insert("temperature".into(), json!(t));
                }
                if let Some(m) = max_tokens {
                    options.insert("num_predict".into(), json!(m));
                }
                let mut body = json!({
                    "model": self.endpoint.model,
                    "messages": req.messages.iter().map(ollama_message).collect::<Vec<_>>(),
                    "stream": true,
                });
                if !req.tools.is_empty() {
                    body["tools"] = tools_json(&req.tools);
                }
                if !options.is_empty() {
                    body["options"] = Value::Object(options);
                }
                body
            }
        }
    }
}

fn tools_json(tools: &[ToolSpec]) -> Value {
    Value::Array(
        tools
            .iter()
            .map(|t| {
                json!({
                    "type": "function",
                    "function": {
                        "name": t.name,
                        "description": t.description,
                        "parameters": t.parameters,
                    }
                })
            })
            .collect(),
    )
}

fn role_str(r: Role) -> &'static str {
    match r {
        Role::System => "system",
        Role::User => "user",
        Role::Assistant => "assistant",
        Role::Tool => "tool",
    }
}

fn openai_message(m: &ChatMessage) -> Value {
    let mut v = json!({ "role": role_str(m.role), "content": m.content });
    if !m.tool_calls.is_empty() {
        v["tool_calls"] = Value::Array(
            m.tool_calls
                .iter()
                .map(|c| {
                    json!({
                        "id": c.id,
                        "type": "function",
                        "function": { "name": c.name, "arguments": c.arguments }
                    })
                })
                .collect(),
        );
    }
    if let Some(id) = &m.tool_call_id {
        v["tool_call_id"] = json!(id);
    }
    v
}

fn ollama_message(m: &ChatMessage) -> Value {
    let mut v = json!({ "role": role_str(m.role), "content": m.content });
    if !m.tool_calls.is_empty() {
        v["tool_calls"] = Value::Array(
            m.tool_calls
                .iter()
                .map(|c| {
                    let args = serde_json::from_str::<Value>(&c.arguments).unwrap_or(json!({}));
                    json!({ "function": { "name": c.name, "arguments": args } })
                })
                .collect(),
        );
    }
    if m.role == Role::Tool
        && let Some(name) = &m.name
    {
        v["tool_name"] = json!(name);
    }
    v
}

impl Llm for LocalLlm {
    fn label(&self) -> String {
        let api = match self.endpoint.api {
            LlmApi::OpenAi => "openai",
            LlmApi::Ollama => "ollama",
        };
        format!("{api} {}", self.endpoint.model)
    }

    fn chat(&self, request: ChatRequest, cancel: CancellationToken) -> LlmStream {
        let state = StreamState {
            url: self.url(),
            pending_request: Some(
                self.http
                    .post(self.url())
                    .json(&self.body(&request))
                    .headers(auth(&self.endpoint.api_key)),
            ),
            body: None,
            decoder: match self.endpoint.api {
                LlmApi::OpenAi => Decoder::OpenAi(OpenAiDecoder::default()),
                LlmApi::Ollama => Decoder::Ollama(OllamaDecoder::default()),
            },
            think: ThinkFilter::default(),
            line_buf: Vec::new(),
            queue: VecDeque::new(),
            finished: false,
            got_first: false,
            first_timeout: self.endpoint.first_token_timeout(),
            idle_timeout: self.endpoint.idle_timeout(),
            cancel,
        };
        Box::pin(futures_util::stream::unfold(state, |mut st| async move {
            st.next_event().await.map(|ev| (ev, st))
        }))
    }
}

pub(crate) fn auth(key: &Option<String>) -> reqwest::header::HeaderMap {
    let mut h = reqwest::header::HeaderMap::new();
    if let Some(k) = key.as_deref().filter(|k| !k.is_empty())
        && let Ok(v) = format!("Bearer {k}").parse()
    {
        h.insert(reqwest::header::AUTHORIZATION, v);
    }
    h
}

type ByteStream = BoxStream<'static, reqwest::Result<bytes::Bytes>>;

struct StreamState {
    url: String,
    pending_request: Option<reqwest::RequestBuilder>,
    body: Option<ByteStream>,
    decoder: Decoder,
    think: ThinkFilter,
    line_buf: Vec<u8>,
    queue: VecDeque<LlmEvent>,
    finished: bool,
    got_first: bool,
    first_timeout: Duration,
    idle_timeout: Duration,
    cancel: CancellationToken,
}

impl StreamState {
    async fn next_event(&mut self) -> Option<Result<LlmEvent>> {
        loop {
            if let Some(ev) = self.queue.pop_front() {
                return Some(Ok(ev));
            }
            if self.finished {
                return None;
            }
            match self.step().await {
                Ok(()) => {}
                Err(e) => {
                    self.finished = true;
                    self.queue.clear();
                    return Some(Err(e));
                }
            }
        }
    }

    /// Read one more chunk from the server (opening the request first if needed).
    async fn step(&mut self) -> Result<()> {
        let timeout = if self.got_first {
            self.idle_timeout
        } else {
            self.first_timeout
        };
        if let Some(req) = self.pending_request.take() {
            let resp = tokio::select! {
                _ = self.cancel.cancelled() => return Err(VoiceError::Cancelled),
                r = tokio::time::timeout(timeout, req.send()) => r,
            };
            let resp = resp
                .map_err(|_| VoiceError::Timeout("the model's first token"))?
                .map_err(|e| VoiceError::from_reqwest(&self.url, e))?;
            let resp = check_status(&self.url, resp).await?;
            self.body = Some(resp.bytes_stream().boxed());
            return Ok(());
        }
        let body = self
            .body
            .as_mut()
            .expect("body is set once the request is sent");
        let chunk = tokio::select! {
            _ = self.cancel.cancelled() => return Err(VoiceError::Cancelled),
            c = tokio::time::timeout(timeout, body.next()) => c,
        };
        let chunk = chunk.map_err(|_| {
            VoiceError::Timeout(if self.got_first {
                "the model's next token"
            } else {
                "the model's first token"
            })
        })?;
        match chunk {
            Some(Ok(bytes)) => {
                self.line_buf.extend_from_slice(&bytes);
                while let Some(pos) = self.line_buf.iter().position(|&b| b == b'\n') {
                    let line: Vec<u8> = self.line_buf.drain(..=pos).collect();
                    let line = String::from_utf8_lossy(&line);
                    self.feed(line.trim_end_matches(['\n', '\r']))?;
                    if self.finished {
                        break;
                    }
                }
                Ok(())
            }
            Some(Err(e)) => Err(VoiceError::from_reqwest(&self.url, e)),
            None => {
                // Server closed. Flush a final unterminated line, then finish.
                if !self.line_buf.is_empty() {
                    let line =
                        String::from_utf8_lossy(&std::mem::take(&mut self.line_buf)).to_string();
                    self.feed(line.trim_end_matches('\r'))?;
                }
                if !self.finished {
                    self.finish(None);
                }
                Ok(())
            }
        }
    }

    fn feed(&mut self, line: &str) -> Result<()> {
        let mut raw = Vec::new();
        let done = match &mut self.decoder {
            Decoder::OpenAi(d) => d.feed_line(line, &mut raw)?,
            Decoder::Ollama(d) => d.feed_line(line, &mut raw)?,
        };
        for ev in raw {
            match ev {
                Raw::Text(t) => {
                    self.got_first = true;
                    let visible = self.think.push(&t);
                    if !visible.is_empty() {
                        self.queue.push_back(LlmEvent::Text(visible));
                    }
                }
                Raw::Other => self.got_first = true,
            }
        }
        if let Some(reason) = done {
            self.finish(Some(reason));
        }
        Ok(())
    }

    fn finish(&mut self, reason: Option<FinishReason>) {
        let tail = self.think.flush();
        if !tail.is_empty() {
            self.queue.push_back(LlmEvent::Text(tail));
        }
        let (calls, usage, decoder_reason) = match &mut self.decoder {
            Decoder::OpenAi(d) => d.take_final(),
            Decoder::Ollama(d) => d.take_final(),
        };
        let has_calls = !calls.is_empty();
        self.queue.extend(calls.into_iter().map(LlmEvent::ToolCall));
        if let Some(u) = usage {
            self.queue.push_back(LlmEvent::Usage(u));
        }
        let reason = reason.or(decoder_reason).unwrap_or(if has_calls {
            FinishReason::ToolCalls
        } else {
            FinishReason::Stop
        });
        self.queue.push_back(LlmEvent::Done(reason));
        self.finished = true;
    }
}

enum Raw {
    Text(String),
    /// Something arrived that is not visible text (reasoning, a tool-call
    /// fragment). It still counts as the model responding.
    Other,
}

enum Decoder {
    OpenAi(OpenAiDecoder),
    Ollama(OllamaDecoder),
}

#[derive(Default)]
struct PartialCall {
    id: String,
    name: String,
    arguments: String,
}

#[derive(Default)]
struct OpenAiDecoder {
    calls: BTreeMap<u64, PartialCall>,
    usage: Option<Usage>,
    finish: Option<FinishReason>,
}

impl OpenAiDecoder {
    /// Returns `Some` when the stream has ended (`[DONE]`).
    fn feed_line(&mut self, line: &str, out: &mut Vec<Raw>) -> Result<Option<FinishReason>> {
        let Some(data) = line.strip_prefix("data:") else {
            return Ok(None); // blank separators, comments, `event:` lines
        };
        let data = data.trim();
        if data == "[DONE]" {
            return Ok(Some(self.finish.clone().unwrap_or(FinishReason::Stop)));
        }
        if data.is_empty() {
            return Ok(None);
        }
        let v: Value = serde_json::from_str(data)
            .map_err(|e| VoiceError::Protocol(format!("bad stream chunk ({e}): {data}")))?;
        if let Some(err) = v.get("error") {
            return Err(VoiceError::Protocol(format!("server error: {err}")));
        }
        if let Some(u) = v.get("usage").filter(|u| !u.is_null()) {
            self.usage = Some(parse_usage(u));
        }
        let Some(choice) = v.get("choices").and_then(|c| c.get(0)) else {
            return Ok(None);
        };
        if let Some(delta) = choice.get("delta") {
            if let Some(t) = delta.get("content").and_then(Value::as_str)
                && !t.is_empty()
            {
                out.push(Raw::Text(t.to_string()));
            }
            if delta
                .get("reasoning_content")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty())
                || delta
                    .get("reasoning")
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.is_empty())
            {
                out.push(Raw::Other);
            }
            if let Some(calls) = delta.get("tool_calls").and_then(Value::as_array) {
                for (i, c) in calls.iter().enumerate() {
                    let idx = c.get("index").and_then(Value::as_u64).unwrap_or(i as u64);
                    let p = self.calls.entry(idx).or_default();
                    if let Some(id) = c.get("id").and_then(Value::as_str) {
                        p.id = id.to_string();
                    }
                    if let Some(f) = c.get("function") {
                        if let Some(n) = f.get("name").and_then(Value::as_str) {
                            p.name.push_str(n);
                        }
                        if let Some(a) = f.get("arguments").and_then(Value::as_str) {
                            p.arguments.push_str(a);
                        }
                    }
                    out.push(Raw::Other);
                }
            }
        }
        if let Some(r) = choice.get("finish_reason").and_then(Value::as_str) {
            self.finish = Some(FinishReason::parse(r));
        }
        Ok(None)
    }

    fn take_final(&mut self) -> (Vec<ToolCall>, Option<Usage>, Option<FinishReason>) {
        let calls = std::mem::take(&mut self.calls)
            .into_iter()
            .map(|(i, p)| ToolCall {
                id: if p.id.is_empty() {
                    format!("call_{i}")
                } else {
                    p.id
                },
                name: p.name,
                arguments: p.arguments,
            })
            .collect();
        (calls, self.usage.take(), self.finish.take())
    }
}

fn parse_usage(u: &Value) -> Usage {
    let get = |k: &str| u.get(k).and_then(Value::as_u64).unwrap_or(0) as u32;
    let prompt = get("prompt_tokens");
    let completion = get("completion_tokens");
    let total = match get("total_tokens") {
        0 => prompt + completion,
        t => t,
    };
    Usage {
        prompt_tokens: prompt,
        completion_tokens: completion,
        total_tokens: total,
    }
}

#[derive(Default)]
struct OllamaDecoder {
    calls: Vec<ToolCall>,
    usage: Option<Usage>,
}

impl OllamaDecoder {
    fn feed_line(&mut self, line: &str, out: &mut Vec<Raw>) -> Result<Option<FinishReason>> {
        let line = line.trim();
        if line.is_empty() {
            return Ok(None);
        }
        let v: Value = serde_json::from_str(line)
            .map_err(|e| VoiceError::Protocol(format!("bad stream chunk ({e}): {line}")))?;
        if let Some(err) = v.get("error") {
            return Err(VoiceError::Protocol(format!("server error: {err}")));
        }
        if let Some(msg) = v.get("message") {
            if let Some(t) = msg.get("content").and_then(Value::as_str)
                && !t.is_empty()
            {
                out.push(Raw::Text(t.to_string()));
            }
            if msg
                .get("thinking")
                .and_then(Value::as_str)
                .is_some_and(|s| !s.is_empty())
            {
                out.push(Raw::Other);
            }
            if let Some(calls) = msg.get("tool_calls").and_then(Value::as_array) {
                for c in calls {
                    let f = c.get("function").cloned().unwrap_or(Value::Null);
                    let args = match f.get("arguments") {
                        Some(Value::String(s)) => s.clone(),
                        Some(v) => v.to_string(),
                        None => "{}".into(),
                    };
                    let n = self.calls.len();
                    self.calls.push(ToolCall {
                        id: c
                            .get("id")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                            .unwrap_or_else(|| format!("call_{n}")),
                        name: f
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        arguments: args,
                    });
                    out.push(Raw::Other);
                }
            }
        }
        if v.get("done").and_then(Value::as_bool) == Some(true) {
            let prompt = v
                .get("prompt_eval_count")
                .and_then(Value::as_u64)
                .unwrap_or(0) as u32;
            let completion = v.get("eval_count").and_then(Value::as_u64).unwrap_or(0) as u32;
            self.usage = Some(Usage {
                prompt_tokens: prompt,
                completion_tokens: completion,
                total_tokens: prompt + completion,
            });
            let reason = if !self.calls.is_empty() {
                FinishReason::ToolCalls
            } else {
                FinishReason::parse(
                    v.get("done_reason")
                        .and_then(Value::as_str)
                        .unwrap_or("stop"),
                )
            };
            return Ok(Some(reason));
        }
        Ok(None)
    }

    fn take_final(&mut self) -> (Vec<ToolCall>, Option<Usage>, Option<FinishReason>) {
        (std::mem::take(&mut self.calls), self.usage.take(), None)
    }
}

/// Removes `<think>…</think>` spans from streamed text, even when a tag is
/// split across chunks. Reasoning models served without a separate
/// reasoning channel put their chain of thought inline; it must never be
/// spoken.
#[derive(Default)]
pub(crate) struct ThinkFilter {
    inside: bool,
    held: String,
}

impl ThinkFilter {
    const OPEN: &'static str = "<think>";
    const CLOSE: &'static str = "</think>";

    pub(crate) fn push(&mut self, chunk: &str) -> String {
        self.held.push_str(chunk);
        let mut out = String::new();
        loop {
            let tag = if self.inside { Self::CLOSE } else { Self::OPEN };
            if let Some(pos) = self.held.find(tag) {
                if !self.inside {
                    out.push_str(&self.held[..pos]);
                }
                self.held.drain(..pos + tag.len());
                self.inside = !self.inside;
                if !self.inside {
                    // Drop the blank line models put after </think>.
                    let trimmed = self.held.trim_start().len();
                    let cut = self.held.len() - trimmed;
                    self.held.drain(..cut);
                }
                continue;
            }
            // Keep any suffix that could be the start of the tag.
            let keep = (1..tag.len())
                .rev()
                .find(|&n| {
                    self.held.len() >= n
                        && self.held.is_char_boundary(self.held.len() - n)
                        && tag.starts_with(&self.held[self.held.len() - n..])
                })
                .unwrap_or(0);
            let split = self.held.len() - keep;
            if !self.inside {
                out.push_str(&self.held[..split]);
            }
            self.held.drain(..split);
            return out;
        }
    }

    pub(crate) fn flush(&mut self) -> String {
        let rest = std::mem::take(&mut self.held);
        if self.inside { String::new() } else { rest }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn think_filter_handles_split_tags() {
        let mut f = ThinkFilter::default();
        let mut out = String::new();
        for c in [
            "Hi <th",
            "ink>secret",
            " plan</thi",
            "nk>\n\nThe answer",
            " is 4. <",
            "b",
        ] {
            out.push_str(&f.push(c));
        }
        out.push_str(&f.flush());
        assert_eq!(out, "Hi The answer is 4. <b");
    }

    #[test]
    fn openai_decoder_assembles_tool_calls() {
        let mut d = OpenAiDecoder::default();
        let mut out = vec![];
        let lines = [
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","function":{"name":"grade","arguments":"{\"a"}}]}}]}"#,
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\":1}"}}]},"finish_reason":"tool_calls"}]}"#,
            r#"data: {"choices":[],"usage":{"prompt_tokens":5,"completion_tokens":3}}"#,
        ];
        for l in lines {
            assert!(d.feed_line(l, &mut out).unwrap().is_none());
        }
        assert_eq!(
            d.feed_line("data: [DONE]", &mut out).unwrap(),
            Some(FinishReason::ToolCalls)
        );
        let (calls, usage, _) = d.take_final();
        assert_eq!(calls[0].name, "grade");
        assert_eq!(calls[0].arguments_json().unwrap(), json!({"a": 1}));
        assert_eq!(usage.unwrap().total_tokens, 8);
    }
}
