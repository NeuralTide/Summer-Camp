//! The harness abstraction.
//!
//! A "harness" is any coding agent that can be run headlessly with a prompt and
//! a set of MCP servers. Summer Camp never talks to a model provider directly —
//! it shells out to whatever agent CLI the user already has installed and
//! authenticated. Swapping Claude Code for Codex is a config change, not a code
//! change, and the app needs no API key of its own.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct McpServerSpec {
    pub command: String,
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub env: Option<BTreeMap<String, String>>,
}

/// Receives every event of a run as it happens.
pub type EventSink = Arc<dyn Fn(&HarnessEvent) + Send + Sync>;

#[derive(Clone, Default)]
pub struct RunOptions {
    pub prompt: String,
    /// Prepended as a system/steering instruction where the CLI supports it.
    pub system_prompt: Option<String>,
    /// Model, in whatever spelling the CLI expects. Not validated or mapped:
    /// the set of valid names belongs to the installed CLI, and a fixed list
    /// here would go stale the moment one shipped a new model. Empty = default.
    pub model: String,
    /// Reasoning effort in the CLI's own vocabulary; dropped by drivers whose
    /// CLI has no equivalent. Empty = default.
    pub effort: String,
    pub cwd: Option<PathBuf>,
    /// MCP servers the agent should be able to call, keyed by server name.
    pub mcp_servers: BTreeMap<String, McpServerSpec>,
    /// Tools the agent may use without prompting. Always an explicit allowlist
    /// rather than a blanket "skip permissions" flag: authoring needs its own
    /// MCP tools plus web search, so there is no reason to hand an autonomous
    /// agent file-write or shell access.
    pub allowed_tools: Vec<String>,
    /// Hard ceiling on wall-clock time; the process is killed when it elapses.
    pub timeout: Option<Duration>,
    pub cancel: Option<CancellationToken>,
    pub on_event: Option<EventSink>,
}

impl std::fmt::Debug for RunOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunOptions")
            .field("prompt_len", &self.prompt.len())
            .field("model", &self.model)
            .field("effort", &self.effort)
            .field("cwd", &self.cwd)
            .field("mcp_servers", &self.mcp_servers.keys().collect::<Vec<_>>())
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

impl RunOptions {
    /// Prompt with the system prompt folded in, for CLIs with no separate flag.
    pub fn combined_prompt(&self) -> String {
        match &self.system_prompt {
            Some(sys) if !sys.is_empty() => format!("{sys}\n\n---\n\n{}", self.prompt),
            _ => self.prompt.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum HarnessEvent {
    Start {
        driver: String,
        command: String,
    },
    /// Assistant prose, streamed as it arrives.
    Text {
        text: String,
    },
    Reasoning {
        text: String,
    },
    Tool {
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        input: Option<serde_json::Value>,
    },
    ToolResult {
        name: String,
        ok: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summary: Option<String>,
    },
    Usage {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        input_tokens: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        output_tokens: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cost_usd: Option<f64>,
    },
    Stderr {
        text: String,
    },
    Done {
        ok: bool,
        exit_code: Option<i32>,
    },
    Error {
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HarnessResult {
    pub ok: bool,
    /// Concatenated assistant text output.
    pub text: String,
    pub exit_code: Option<i32>,
    pub events: Vec<HarnessEvent>,
    pub duration_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriverStatus {
    pub id: String,
    pub name: String,
    pub available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub supports_mcp: bool,
    pub install: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Model names this CLI accepts, for a picker instead of a text field.
    ///
    /// Read off the installed binary wherever it will say, declared by the
    /// driver only where it won't: a list baked into source goes stale when a
    /// CLI ships a new model. Advisory either way — callers must still accept
    /// a name that isn't in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub models: Option<Vec<String>>,
    /// Effort levels this CLI accepts, or empty where it has no such concept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub efforts: Option<Vec<String>>,
}

#[async_trait::async_trait]
pub trait Driver: Send + Sync {
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;
    /// Human-readable note shown when the driver is unavailable.
    fn install(&self) -> &'static str;
    async fn detect(&self) -> DriverStatus;
    async fn run(&self, options: RunOptions) -> HarnessResult;
}
