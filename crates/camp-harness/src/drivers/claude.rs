//! Claude Code driver.
//!
//! Runs headless with `-p --output-format stream-json`, which emits one JSON
//! object per line describing every assistant message and tool call — exactly
//! the feed the build screen renders live.
//!
//! The prompt goes in over stdin rather than argv: authoring prompts can exceed
//! ARG_MAX on some systems.

use std::sync::{Arc, LazyLock};

use regex::Regex;
use serde_json::Value;

use crate::process::{
    Locator, RunCollector, SpawnOptions, Stream, read_output, read_version, safe_json_parse,
    spawn_lines, summarize_value,
};
use crate::types::{Driver, DriverStatus, HarnessEvent, HarnessResult, RunOptions};

pub struct ClaudeDriver {
    locator: Arc<Locator>,
}

impl ClaudeDriver {
    pub const ID: &'static str = "claude";
    pub fn new(locator: Arc<Locator>) -> Self {
        Self { locator }
    }
}

/// Claude Code's `stream-json` events, shared with Cursor's near-identical feed.
pub(crate) fn handle_stream_json(line: &str, c: &mut RunCollector, claude_extras: bool) {
    let Some(event) = safe_json_parse(line) else {
        return;
    };
    let kind = event["type"].as_str().unwrap_or("");
    let content = event["message"]["content"].as_array();

    match (kind, content) {
        ("assistant", Some(blocks)) => {
            for block in blocks {
                match block["type"].as_str() {
                    Some("text") if block["text"].as_str().is_some_and(|t| !t.is_empty()) => c
                        .emit(HarnessEvent::Text {
                            text: block["text"].as_str().unwrap_or_default().into(),
                        }),
                    Some("thinking")
                        if claude_extras
                            && block["thinking"].as_str().is_some_and(|t| !t.is_empty()) =>
                    {
                        c.emit(HarnessEvent::Reasoning {
                            text: block["thinking"].as_str().unwrap_or_default().into(),
                        })
                    }
                    Some("tool_use") => c.emit(HarnessEvent::Tool {
                        name: block["name"].as_str().unwrap_or("tool").into(),
                        input: block.get("input").cloned(),
                    }),
                    _ => {}
                }
            }
        }
        ("user", Some(blocks)) => {
            for block in blocks.iter().filter(|b| b["type"] == "tool_result") {
                c.emit(HarnessEvent::ToolResult {
                    name: block["name"].as_str().unwrap_or("tool").into(),
                    ok: !block["is_error"].as_bool().unwrap_or(false),
                    summary: Some(summarize_value(
                        block.get("content").unwrap_or(&Value::Null),
                        140,
                    )),
                });
            }
        }
        ("result", _) => {
            if claude_extras
                && (event["total_cost_usd"].is_number()
                    || event.get("usage").is_some_and(|u| !u.is_null()))
            {
                c.emit(HarnessEvent::Usage {
                    input_tokens: event["usage"]["input_tokens"].as_u64(),
                    output_tokens: event["usage"]["output_tokens"].as_u64(),
                    cost_usd: event["total_cost_usd"].as_f64(),
                });
            }
            let is_error = event["is_error"].as_bool().unwrap_or(false);
            let failed = if claude_extras {
                event["subtype"] != "success" && is_error
            } else {
                false
            };
            // `result` carries the final answer; capture it when nothing streamed.
            if failed {
                let msg = event
                    .get("result")
                    .cloned()
                    .unwrap_or(Value::String("run failed".into()));
                c.emit(HarnessEvent::Error {
                    message: summarize_value(&msg, 400),
                });
            } else if let Some(r) = event["result"].as_str()
                && !c.has_text()
            {
                c.emit(HarnessEvent::Text { text: r.into() });
            }
            if !claude_extras && is_error {
                let msg = event
                    .get("result")
                    .cloned()
                    .unwrap_or(Value::String("failed".into()));
                c.emit(HarnessEvent::Error {
                    message: summarize_value(&msg, 400),
                });
            }
        }
        _ => {}
    }
}

#[async_trait::async_trait]
impl Driver for ClaudeDriver {
    fn id(&self) -> &'static str {
        Self::ID
    }
    fn name(&self) -> &'static str {
        "Claude Code"
    }
    fn install(&self) -> &'static str {
        "npm i -g @anthropic-ai/claude-code"
    }

    async fn detect(&self) -> DriverStatus {
        let mut status = DriverStatus {
            id: self.id().into(),
            name: self.name().into(),
            supports_mcp: true,
            install: self.install().into(),
            ..Default::default()
        };
        let Some(path) = self.locator.which("claude") else {
            return status;
        };
        let help = match read_output(&path, &["--help"], false).await {
            Some((Some(0), out)) => out,
            _ => String::new(),
        };
        status.available = true;
        status.version = read_version(&path).await;
        status.path = Some(path.display().to_string());
        status.models = Some(claude_models(&help));
        // Claude Code documents --effort in its help but not the values it
        // takes; the binary only names them when it rejects one, and finding
        // that out costs a real request. Declared here, gated on the flag being
        // present, so an install that predates --effort offers nothing.
        static EFFORT: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"--effort\b").expect("regex"));
        status.efforts = Some(if EFFORT.is_match(&help) {
            ["low", "medium", "high", "xhigh", "max"]
                .map(String::from)
                .to_vec()
        } else {
            vec![]
        });
        status
    }

    async fn run(&self, options: RunOptions) -> HarnessResult {
        let mut c = RunCollector::new(options.on_event.clone());
        let args = claude_args(&options);
        c.emit(HarnessEvent::Start {
            driver: self.id().into(),
            command: format!("claude {}", args.join(" ")),
        });
        let path = self
            .locator
            .which("claude")
            .unwrap_or_else(|| "claude".into());
        let result = spawn_lines(
            SpawnOptions {
                command: &path,
                args: &args,
                cwd: options.cwd.as_deref(),
                env: &[],
                stdin: Some(&options.prompt),
                timeout: options.timeout,
                cancel: options.cancel.as_ref(),
            },
            |stream, line| match stream {
                Stream::Stdout => handle_stream_json(&line, &mut c, true),
                Stream::Stderr => c.emit(HarnessEvent::Stderr { text: line }),
            },
        )
        .await;
        c.finish_spawn(result)
    }
}

pub fn claude_args(options: &RunOptions) -> Vec<String> {
    let mut args: Vec<String> = ["-p", "--output-format", "stream-json", "--verbose"]
        .map(String::from)
        .to_vec();
    if !options.mcp_servers.is_empty() {
        args.push("--mcp-config".into());
        args.push(serde_json::json!({ "mcpServers": options.mcp_servers }).to_string());
        // Ignore the user's globally configured MCP servers: authoring should
        // not depend on, or be slowed down by, whatever else they have installed.
        args.push("--strict-mcp-config".into());
    }
    if !options.allowed_tools.is_empty() {
        args.push("--allowedTools".into());
        args.push(options.allowed_tools.join(","));
    }
    if let Some(sys) = options.system_prompt.as_ref().filter(|s| !s.is_empty()) {
        args.push("--append-system-prompt".into());
        args.push(sys.clone());
    }
    if !options.model.is_empty() {
        args.push("--model".into());
        args.push(options.model.clone());
    }
    if !options.effort.is_empty() {
        args.push("--effort".into());
        args.push(options.effort.clone());
    }
    args
}

/// The tier aliases Claude Code accepts, smallest first.
///
/// Needed because `--help` gives *examples*, not an enumeration: `haiku`
/// appears nowhere in the help text despite being valid, so parsing alone
/// under-reports. These fill that gap without overriding detection.
const CLAUDE_TIERS: [&str; 4] = ["haiku", "sonnet", "opus", "fable"];

/// Detected names, with any missing tier alias folded in and tiers ordered.
pub fn claude_models(help: &str) -> Vec<String> {
    let mut out: Vec<String> = CLAUDE_TIERS.map(String::from).to_vec();
    // Full names keep the order help gave them and sit after the aliases.
    out.extend(
        parse_model_aliases(help)
            .into_iter()
            .filter(|m| !CLAUDE_TIERS.contains(&m.as_str())),
    );
    out
}

/// Model names out of Claude Code's own `--help`: the quoted run inside the
/// `--model` paragraph is the installed binary's own answer to what it accepts.
/// Returns [] when the shape changes, which callers treat as "no list".
pub fn parse_model_aliases(help: &str) -> Vec<String> {
    static NEXT_OPTION: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\n[ \t\r\n]{2,}-").expect("regex"));
    static QUOTED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)'([a-z0-9][a-z0-9.\-]{1,40})'").expect("regex"));
    let Some(start) = help.find("--model") else {
        return vec![];
    };
    let window: String = help[start..].chars().take(600).collect();
    // Up to the next option, so quotes from unrelated flags can't leak in.
    let block = NEXT_OPTION.split(&window).next().unwrap_or("");
    let mut seen: Vec<String> = Vec::new();
    for cap in QUOTED.captures_iter(block) {
        let name = cap[1].to_lowercase();
        if !seen.contains(&name) {
            seen.push(name);
        }
    }
    seen
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_aliases_from_help() {
        let help = "Options:\n  --model <model>   Provide an alias for the latest model (e.g. 'fable', 'opus', or 'sonnet') or a model's full name (e.g. 'claude-fable-5').\n  --other 'nope'\n";
        assert_eq!(
            parse_model_aliases(help),
            ["fable", "opus", "sonnet", "claude-fable-5"]
        );
        assert_eq!(
            claude_models(help),
            ["haiku", "sonnet", "opus", "fable", "claude-fable-5"]
        );
        assert!(parse_model_aliases("no flags").is_empty());
    }
}
