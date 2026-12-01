//! Bridges the optional local voice stack to the same agent-CLI tutor.
use camp_engine::Engine;
use camp_voice::{
    CancellationToken, ChatMessage, ChatRequest, FinishReason, Llm, LlmEvent, LlmStream, VoiceError,
};
use futures_util::StreamExt;
use std::sync::Arc;
pub struct AgentLlm(pub Arc<Engine>);
impl Llm for AgentLlm {
    fn label(&self) -> String {
        "Agent CLI".into()
    }
    fn chat(&self, request: ChatRequest, cancel: CancellationToken) -> LlmStream {
        let engine = self.0.clone();
        let prompt = request
            .messages
            .into_iter()
            .map(|m| format!("{:?}: {}", m.role, m.content))
            .collect::<Vec<_>>()
            .join("\n\n");
        Box::pin(
            futures_util::stream::once(async move {
                engine
                    .reply(prompt, None, cancel)
                    .await
                    .map(LlmEvent::Text)
                    .map_err(|e| VoiceError::Protocol(e.to_string()))
            })
            .chain(futures_util::stream::once(async {
                Ok(LlmEvent::Done(FinishReason::Stop))
            })),
        )
    }
}
pub fn config() -> Result<camp_voice::VoiceConfig, String> {
    let path = camp_core::store::default_data_dir().join("voice.json");
    if !path.exists() {
        return Ok(Default::default());
    }
    serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())
}
pub async fn reply(
    engine: Arc<Engine>,
    prompt: String,
    system: Option<String>,
    cancel: CancellationToken,
    on_text: Option<camp_engine::authoring::TextSink>,
) -> Result<String, String> {
    let config = config()?;
    if let Some(endpoint) = config.llm {
        let llm = camp_voice::LocalLlm::new(endpoint);
        let mut messages = Vec::new();
        if let Some(system) = system {
            messages.push(ChatMessage::system(system));
        }
        messages.push(ChatMessage::user(prompt));
        let mut stream = llm.chat(
            ChatRequest {
                messages,
                ..Default::default()
            },
            cancel,
        );
        let mut text = String::new();
        while let Some(event) = stream.next().await {
            match event.map_err(|e| e.to_string())? {
                LlmEvent::Text(piece) => {
                    if let Some(f) = &on_text {
                        f(&piece);
                    }
                    text.push_str(&piece);
                }
                LlmEvent::Done(_) => break,
                _ => {}
            }
        }
        Ok(text)
    } else {
        engine
            .reply_streaming(prompt, system, cancel, on_text)
            .await
            .map_err(|e| e.to_string())
    }
}
