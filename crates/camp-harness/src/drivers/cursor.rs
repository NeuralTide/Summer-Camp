//! Cursor CLI driver (`cursor-agent`). Its headless stream-json feed mirrors
//! Claude Code's closely enough to share a parser, but MCP servers come from
//! the project's `.cursor/mcp.json` rather than a flag — so the caller writes
//! that file (see [`crate::prepare_workspace`]) and passes `cwd`.

use std::sync::Arc;

use super::claude::handle_stream_json;
use crate::process::{Locator, RunCollector, SpawnOptions, Stream, read_version, spawn_lines};
use crate::types::{Driver, DriverStatus, HarnessEvent, HarnessResult, RunOptions};

pub struct CursorAgentDriver {
    locator: Arc<Locator>,
}

impl CursorAgentDriver {
    pub const ID: &'static str = "cursor-agent";
    pub fn new(locator: Arc<Locator>) -> Self {
        Self { locator }
    }
}

#[async_trait::async_trait]
impl Driver for CursorAgentDriver {
    fn id(&self) -> &'static str {
        Self::ID
    }
    fn name(&self) -> &'static str {
        "Cursor CLI"
    }
    fn install(&self) -> &'static str {
        "curl https://cursor.com/install -fsS | bash"
    }

    async fn detect(&self) -> DriverStatus {
        let mut status = DriverStatus {
            id: self.id().into(),
            name: self.name().into(),
            supports_mcp: true,
            install: self.install().into(),
            ..Default::default()
        };
        let Some(path) = self.locator.which("cursor-agent") else {
            return status;
        };
        status.available = true;
        status.version = read_version(&path).await;
        status.path = Some(path.display().to_string());
        status.detail =
            Some("MCP servers are read from .cursor/mcp.json in the working directory.".into());
        // It neither enumerates its models nor has an effort setting, so both
        // come back empty and the UI falls back to a plain text field.
        status.models = Some(vec![]);
        status.efforts = Some(vec![]);
        status
    }

    async fn run(&self, options: RunOptions) -> HarnessResult {
        let mut c = RunCollector::new(options.on_event.clone());
        let mut args: Vec<String> = ["-p", "--output-format", "stream-json", "--force"]
            .map(String::from)
            .to_vec();
        if !options.model.is_empty() {
            args.push("--model".into());
            args.push(options.model.clone());
        }
        let prompt = options.combined_prompt();
        c.emit(HarnessEvent::Start {
            driver: self.id().into(),
            command: format!("cursor-agent {}", args.join(" ")),
        });
        let path = self
            .locator
            .which("cursor-agent")
            .unwrap_or_else(|| "cursor-agent".into());
        let result = spawn_lines(
            SpawnOptions {
                command: &path,
                args: &args,
                cwd: options.cwd.as_deref(),
                env: &[],
                stdin: Some(&prompt),
                timeout: options.timeout,
                cancel: options.cancel.as_ref(),
            },
            |stream, line| match stream {
                Stream::Stdout => handle_stream_json(&line, &mut c, false),
                Stream::Stderr => c.emit(HarnessEvent::Stderr { text: line }),
            },
        )
        .await;
        c.finish_spawn(result)
    }
}
