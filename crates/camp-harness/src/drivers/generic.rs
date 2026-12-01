//! Plain-text drivers: Gemini CLI and the user's own command template.

use std::sync::{Arc, RwLock};

use crate::process::{Locator, RunCollector, SpawnOptions, Stream, spawn_lines};
use crate::types::{Driver, DriverStatus, HarnessEvent, HarnessResult, RunOptions};

/// Gemini CLI. Emits plain text rather than a structured stream, so the
/// activity log shows prose only. MCP servers are read from
/// `.gemini/settings.json` in the working directory, which
/// [`crate::prepare_workspace`] writes.
pub struct GeminiDriver {
    locator: Arc<Locator>,
}

impl GeminiDriver {
    pub const ID: &'static str = "gemini";
    pub fn new(locator: Arc<Locator>) -> Self {
        Self { locator }
    }
}

#[async_trait::async_trait]
impl Driver for GeminiDriver {
    fn id(&self) -> &'static str {
        Self::ID
    }
    fn name(&self) -> &'static str {
        "Gemini CLI"
    }
    fn install(&self) -> &'static str {
        "npm i -g @google/gemini-cli"
    }

    async fn detect(&self) -> DriverStatus {
        let mut status = DriverStatus {
            id: self.id().into(),
            name: self.name().into(),
            supports_mcp: true,
            install: self.install().into(),
            ..Default::default()
        };
        let Some(path) = self.locator.which("gemini") else {
            return status;
        };
        status.available = true;
        status.path = Some(path.display().to_string());
        status.detail = Some(
            "MCP servers are read from .gemini/settings.json in the working directory.".into(),
        );
        status.models = Some(vec![]);
        status.efforts = Some(vec![]);
        status
    }

    async fn run(&self, options: RunOptions) -> HarnessResult {
        let mut c = RunCollector::new(options.on_event.clone());
        let mut args = vec!["-p".to_string(), options.combined_prompt(), "--yolo".into()];
        if !options.model.is_empty() {
            args.push("--model".into());
            args.push(options.model.clone());
        }
        c.emit(HarnessEvent::Start {
            driver: self.id().into(),
            command: "gemini -p …".into(),
        });
        let path = self
            .locator
            .which("gemini")
            .unwrap_or_else(|| "gemini".into());
        let result = spawn_lines(
            SpawnOptions {
                command: &path,
                args: &args,
                cwd: options.cwd.as_deref(),
                env: &[],
                stdin: None,
                timeout: options.timeout,
                cancel: options.cancel.as_ref(),
            },
            |stream, line| match stream {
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

/// Escape hatch for any other agent CLI.
///
/// The user supplies a command template; `{prompt}` is replaced with the prompt
/// and `{mcp}` with the MCP config as inline JSON. Nothing is run through a
/// shell, so a stray quote or semicolon in a prompt can't become a command.
pub struct CustomDriver {
    locator: Arc<Locator>,
    template: RwLock<String>,
}

impl CustomDriver {
    pub const ID: &'static str = "custom";
    pub fn new(locator: Arc<Locator>, template: impl Into<String>) -> Self {
        Self {
            locator,
            template: RwLock::new(template.into()),
        }
    }

    pub fn set_template(&self, template: impl Into<String>) {
        *self.template.write().unwrap_or_else(|e| e.into_inner()) = template.into();
    }

    fn template(&self) -> String {
        self.template
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

#[async_trait::async_trait]
impl Driver for CustomDriver {
    fn id(&self) -> &'static str {
        Self::ID
    }
    fn name(&self) -> &'static str {
        "Custom command"
    }
    fn install(&self) -> &'static str {
        "Set a command template in Settings."
    }

    async fn detect(&self) -> DriverStatus {
        let template = self.template();
        let mut status = DriverStatus {
            id: self.id().into(),
            name: self.name().into(),
            supports_mcp: true,
            install: self.install().into(),
            ..Default::default()
        };
        let Some(bin) = tokenize(&template).into_iter().next() else {
            status.detail = Some("No command template configured.".into());
            return status;
        };
        let path = self.locator.which(&bin);
        status.available = path.is_some();
        status.detail = Some(match &path {
            Some(_) => format!("Runs: {template}"),
            None => format!("Command not found on PATH: {bin}"),
        });
        status.path = path.map(|p| p.display().to_string());
        status
    }

    async fn run(&self, options: RunOptions) -> HarnessResult {
        let mut c = RunCollector::new(options.on_event.clone());
        let template = self.template();
        let prompt = options.combined_prompt();
        let mcp_json = serde_json::json!({ "mcpServers": options.mcp_servers }).to_string();
        let tokens = tokenize(&template);
        let Some(bin) = tokens.first().cloned() else {
            c.emit(HarnessEvent::Error {
                message: "No custom command configured.".into(),
            });
            return c.finish(None, Some("no command".into()));
        };
        let mut used_stdin = true;
        let args: Vec<String> = tokens[1..]
            .iter()
            .map(|t| {
                if t.contains("{prompt}") {
                    used_stdin = false;
                    t.replacen("{prompt}", &prompt, 1)
                } else {
                    t.replacen("{mcp}", &mcp_json, 1)
                }
            })
            .collect();
        c.emit(HarnessEvent::Start {
            driver: self.id().into(),
            command: template.clone(),
        });
        let path = self
            .locator
            .which(&bin)
            .unwrap_or_else(|| bin.clone().into());
        let result = spawn_lines(
            SpawnOptions {
                command: &path,
                args: &args,
                cwd: options.cwd.as_deref(),
                env: &[],
                // If the template has no {prompt} placeholder, feed the prompt on stdin.
                stdin: used_stdin.then_some(prompt.as_str()),
                timeout: options.timeout,
                cancel: options.cancel.as_ref(),
            },
            |stream, line| match stream {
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

/// Split a command template on whitespace, honouring single and double quotes.
pub fn tokenize(template: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut has = false;
    for ch in template.trim().chars() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            } else {
                current.push(ch);
            }
            continue;
        }
        if ch == '"' || ch == '\'' {
            quote = Some(ch);
            has = true;
            continue;
        }
        if ch.is_whitespace() {
            if !current.is_empty() || has {
                tokens.push(std::mem::take(&mut current));
            }
            has = false;
            continue;
        }
        current.push(ch);
    }
    if !current.is_empty() || has {
        tokens.push(current);
    }
    tokens
}

#[cfg(test)]
mod tests {
    use super::tokenize;

    #[test]
    fn tokenizes_templates() {
        assert_eq!(
            tokenize(r#"my-agent --flag "a b" '' {prompt}"#),
            ["my-agent", "--flag", "a b", "", "{prompt}"]
        );
        assert!(tokenize("   ").is_empty());
    }
}
