//! OpenAI Codex driver, covering both generations of the CLI:
//!
//!  - Modern (Rust) `codex exec --json`: streams JSONL and accepts MCP servers
//!    via `-c mcp_servers.<name>.…` config overrides. Full authoring support.
//!  - Legacy (npm) `codex -q`: plain text, no MCP. Reported as MCP-incapable,
//!    so it is still offered for short-answer grading (prompt in, text out) but
//!    not for authoring courses.

use std::sync::Arc;

use serde_json::Value;
use tokio::sync::OnceCell;

use crate::process::{
    Locator, RunCollector, SpawnOptions, Stream, read_output, read_version, safe_json_parse,
    spawn_lines, summarize_value,
};
use crate::types::{Driver, DriverStatus, HarnessEvent, HarnessResult, RunOptions};

pub struct CodexDriver {
    locator: Arc<Locator>,
    modern: OnceCell<bool>,
}

impl CodexDriver {
    pub const ID: &'static str = "codex";
    pub fn new(locator: Arc<Locator>) -> Self {
        Self {
            locator,
            modern: OnceCell::new(),
        }
    }

    /// The modern CLI has an `exec` subcommand; the legacy npm one does not.
    async fn is_modern(&self, path: &std::path::Path) -> bool {
        *self
            .modern
            .get_or_init(|| async {
                let help = read_output(path, &["exec", "--help"], true)
                    .await
                    .map(|(_, out)| out)
                    .unwrap_or_default();
                // Legacy prints its generic usage banner and treats "exec" as a prompt.
                help.contains("--json")
                    && regex::Regex::new(r"\bexec\b")
                        .expect("regex")
                        .is_match(&help)
                    && !help.contains("Write and run a python program")
            })
            .await
    }
}

#[async_trait::async_trait]
impl Driver for CodexDriver {
    fn id(&self) -> &'static str {
        Self::ID
    }
    fn name(&self) -> &'static str {
        "Codex"
    }
    fn install(&self) -> &'static str {
        "npm i -g @openai/codex"
    }

    async fn detect(&self) -> DriverStatus {
        let mut status = DriverStatus {
            id: self.id().into(),
            name: self.name().into(),
            supports_mcp: true,
            install: self.install().into(),
            ..Default::default()
        };
        let Some(path) = self.locator.which("codex") else {
            return status;
        };
        let modern = self.is_modern(&path).await;
        status.available = true;
        status.supports_mcp = modern;
        status.version = read_version(&path).await;
        status.path = Some(path.display().to_string());
        if !modern {
            status.detail =
                Some("This codex build has no `exec`/MCP support; usable for grading but not authoring. Upgrade for authoring.".into());
        }
        // Codex names no models in its help — only a default — so these are
        // declared, and deliberately short: starting points for a picker, not a
        // whitelist.
        status.models = Some(if modern {
            ["gpt-5-codex", "gpt-5", "o4-mini", "o3"]
                .map(String::from)
                .to_vec()
        } else {
            vec![]
        });
        // `model_reasoning_effort` is a config key rather than a flag, which is
        // why it rides -c alongside the MCP wiring.
        status.efforts = Some(if modern {
            ["low", "medium", "high"].map(String::from).to_vec()
        } else {
            vec![]
        });
        status
    }

    async fn run(&self, options: RunOptions) -> HarnessResult {
        let mut c = RunCollector::new(options.on_event.clone());
        let path = self
            .locator
            .which("codex")
            .unwrap_or_else(|| "codex".into());
        let modern = self.is_modern(&path).await;
        let prompt = options.combined_prompt();

        let mut args: Vec<String> = Vec::new();
        if modern {
            args.extend(codex_args(&options));
            // Modern accepts the prompt on stdin with `-`.
            args.push("-".into());
        } else {
            if !options.mcp_servers.is_empty() {
                c.emit(HarnessEvent::Error { message: "This codex build predates MCP support; choose another driver to author courses.".into() });
                return c.finish(None, Some("codex: MCP unsupported".into()));
            }
            args.push("-q".into());
            // Legacy codex reads the prompt from argv.
            args.push(prompt.clone());
        }

        let shown: Vec<&str> = args.iter().take(4).map(String::as_str).collect();
        c.emit(HarnessEvent::Start {
            driver: self.id().into(),
            command: format!("codex {}…", shown.join(" ")),
        });

        let result = spawn_lines(
            SpawnOptions {
                command: &path,
                args: &args,
                cwd: options.cwd.as_deref(),
                env: &[],
                stdin: modern.then_some(prompt.as_str()),
                timeout: options.timeout,
                cancel: options.cancel.as_ref(),
            },
            |stream, line| match stream {
                Stream::Stdout if modern => handle_codex_line(&line, &mut c),
                Stream::Stdout => c.emit(HarnessEvent::Text {
                    text: format!("{line}\n"),
                }),
                Stream::Stderr => c.emit(HarnessEvent::Stderr { text: line }),
            },
        )
        .await;
        c.finish_spawn(result)
    }
}

/// `exec` arguments for the modern CLI, without the trailing prompt marker.
pub fn codex_args(options: &RunOptions) -> Vec<String> {
    let mut args: Vec<String> = ["exec", "--json", "--skip-git-repo-check"]
        .map(String::from)
        .to_vec();
    for (name, spec) in &options.mcp_servers {
        args.push("-c".into());
        args.push(format!(
            "mcp_servers.{name}.command={}",
            Value::String(spec.command.clone())
        ));
        args.push("-c".into());
        args.push(format!(
            "mcp_servers.{name}.args={}",
            serde_json::to_string(&spec.args).unwrap_or_default()
        ));
        if let Some(env) = spec.env.as_ref().filter(|e| !e.is_empty()) {
            args.push("-c".into());
            args.push(format!(
                "mcp_servers.{name}.env={}",
                serde_json::to_string(env).unwrap_or_default()
            ));
        }
    }
    // Course authoring writes through MCP only, so the sandbox stays read-only.
    args.push("-c".into());
    args.push("sandbox_mode=\"read-only\"".into());
    if !options.model.is_empty() {
        args.push("--model".into());
        args.push(options.model.clone());
    }
    if !options.effort.is_empty() {
        args.push("-c".into());
        args.push(format!(
            "model_reasoning_effort={}",
            Value::String(options.effort.clone())
        ));
    }
    args
}

fn first_str<'a>(candidates: &[&'a Value]) -> Option<&'a Value> {
    candidates.iter().copied().find(|v| !v.is_null())
}

pub(crate) fn handle_codex_line(line: &str, c: &mut RunCollector) {
    let Some(event) = safe_json_parse(line) else {
        // Non-JSON chatter still belongs in the log.
        c.emit(HarnessEvent::Stderr { text: line.into() });
        return;
    };
    // The Rust CLI nests payloads under `msg`; older JSON builds are flat.
    let msg = if event["msg"].is_null() {
        &event
    } else {
        &event["msg"]
    };
    let kind = msg["type"]
        .as_str()
        .or(event["type"].as_str())
        .unwrap_or("");
    let text_of = |v: &Value| match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    match kind {
        "agent_message" | "assistant_message" => {
            if let Some(v) =
                first_str(&[&msg["message"], &msg["text"]]).filter(|v| v.as_str() != Some(""))
            {
                c.emit(HarnessEvent::Text { text: text_of(v) });
            }
        }
        "agent_reasoning" | "reasoning" => {
            if !msg["text"].is_null() && msg["text"].as_str() != Some("") {
                c.emit(HarnessEvent::Reasoning {
                    text: text_of(&msg["text"]),
                });
            }
        }
        "mcp_tool_call_begin" | "exec_command_begin" | "tool_call" => {
            let name = first_str(&[&msg["invocation"]["tool"], &msg["tool"], &msg["name"]])
                .map_or("tool".into(), text_of);
            let input = first_str(&[&msg["invocation"]["arguments"], &msg["arguments"]]).cloned();
            c.emit(HarnessEvent::Tool { name, input });
        }
        "mcp_tool_call_end" | "exec_command_end" => {
            let name = first_str(&[&msg["invocation"]["tool"], &msg["tool"]])
                .map_or("tool".into(), text_of);
            let ok = msg["result"]["is_error"] != Value::Bool(true)
                && msg["exit_code"] != serde_json::json!(1);
            let summary = first_str(&[&msg["result"], &msg["stdout"]])
                .cloned()
                .unwrap_or(Value::String(String::new()));
            c.emit(HarnessEvent::ToolResult {
                name,
                ok,
                summary: Some(summarize_value(&summary, 140)),
            });
        }
        "token_count" | "usage" => c.emit(HarnessEvent::Usage {
            input_tokens: msg["info"]["total_token_usage"]["input_tokens"]
                .as_u64()
                .or(msg["input_tokens"].as_u64()),
            output_tokens: msg["info"]["total_token_usage"]["output_tokens"]
                .as_u64()
                .or(msg["output_tokens"].as_u64()),
            cost_usd: None,
        }),
        "error" => {
            let m = if msg["message"].is_null() {
                msg.clone()
            } else {
                msg["message"].clone()
            };
            c.emit(HarnessEvent::Error {
                message: summarize_value(&m, 400),
            });
        }
        _ => {}
    }
}
