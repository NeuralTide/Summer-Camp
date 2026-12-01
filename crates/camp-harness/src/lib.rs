//! Runs whatever agent CLI the user already has installed — Claude Code, Codex,
//! Cursor, Gemini, or a custom command — headlessly, with MCP servers attached,
//! and streams what it does as [`HarnessEvent`]s.

pub mod drivers;
pub mod process;
pub mod types;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub use drivers::{
    ClaudeDriver, CodexDriver, CursorAgentDriver, CustomDriver, GeminiDriver, tokenize,
};
pub use process::Locator;
pub use tokio_util::sync::CancellationToken;
pub use types::{
    Driver, DriverStatus, EventSink, HarnessEvent, HarnessResult, McpServerSpec, RunOptions,
};

#[derive(Debug, thiserror::Error)]
pub enum ResolveError {
    #[error("Unknown harness driver \"{0}\".")]
    Unknown(String),
    #[error("{name} is not installed or not on PATH. Install it with: {install}")]
    NotInstalled { name: String, install: String },
    #[error("{name} cannot author courses: {detail}")]
    NoMcp { name: String, detail: String },
    #[error(
        "No usable agent CLI found. Install one of: claude, codex, cursor-agent, gemini — or set a custom command in Settings.{0}"
    )]
    NoneUsable(String),
}

/// Preference order for `auto`.
const AUTO_ORDER: [&str; 5] = ["claude", "codex", "cursor-agent", "gemini", "custom"];

pub struct DriverRegistry {
    drivers: Vec<Arc<dyn Driver>>,
    custom: Arc<CustomDriver>,
}

impl DriverRegistry {
    pub fn new(custom_command: &str) -> Self {
        Self::with_locator(Locator::default(), custom_command)
    }

    pub fn with_locator(locator: Locator, custom_command: &str) -> Self {
        let locator = Arc::new(locator);
        let custom = Arc::new(CustomDriver::new(locator.clone(), custom_command));
        let drivers: Vec<Arc<dyn Driver>> = vec![
            Arc::new(ClaudeDriver::new(locator.clone())),
            Arc::new(CodexDriver::new(locator.clone())),
            Arc::new(CursorAgentDriver::new(locator.clone())),
            Arc::new(GeminiDriver::new(locator)),
            custom.clone(),
        ];
        Self { drivers, custom }
    }

    pub fn set_custom_command(&self, template: &str) {
        self.custom.set_template(template);
    }

    pub fn get(&self, id: &str) -> Option<Arc<dyn Driver>> {
        self.drivers.iter().find(|d| d.id() == id).cloned()
    }

    pub fn list(&self) -> &[Arc<dyn Driver>] {
        &self.drivers
    }

    pub async fn statuses(&self) -> Vec<DriverStatus> {
        let mut set = tokio::task::JoinSet::new();
        for (i, d) in self.drivers.iter().enumerate() {
            let d = d.clone();
            set.spawn(async move { (i, d.detect().await) });
        }
        let mut out: Vec<(usize, DriverStatus)> = set.join_all().await;
        out.sort_by_key(|(i, _)| *i);
        out.into_iter().map(|(_, s)| s).collect()
    }

    /// Resolve the driver to use. `auto` (or empty) picks the first installed
    /// driver that can speak MCP, in preference order — so a fresh install
    /// works with whatever the user already has, without configuration.
    pub async fn resolve(
        &self,
        preferred: &str,
        require_mcp: bool,
    ) -> Result<(Arc<dyn Driver>, DriverStatus), ResolveError> {
        if !preferred.is_empty() && preferred != "auto" {
            let driver = self
                .get(preferred)
                .ok_or_else(|| ResolveError::Unknown(preferred.into()))?;
            let status = driver.detect().await;
            if !status.available {
                return Err(ResolveError::NotInstalled {
                    name: driver.name().into(),
                    install: driver.install().into(),
                });
            }
            if require_mcp && !status.supports_mcp {
                return Err(ResolveError::NoMcp {
                    name: driver.name().into(),
                    detail: status
                        .detail
                        .clone()
                        .unwrap_or_else(|| "no MCP support".into()),
                });
            }
            return Ok((driver, status));
        }

        let mut problems = Vec::new();
        for id in AUTO_ORDER {
            let Some(driver) = self.get(id) else { continue };
            let status = driver.detect().await;
            if !status.available {
                continue;
            }
            if require_mcp && !status.supports_mcp {
                problems.push(format!(
                    "{}: {}",
                    driver.name(),
                    status.detail.as_deref().unwrap_or("no MCP support")
                ));
                continue;
            }
            return Ok((driver, status));
        }
        let detail = if problems.is_empty() {
            String::new()
        } else {
            format!(" Found but unusable — {}.", problems.join("; "))
        };
        Err(ResolveError::NoneUsable(detail))
    }
}

/// Some CLIs take MCP servers as a flag; others only read a file in the working
/// directory. This writes the file-based configs so every driver sees the same
/// servers, and returns the directory to run in.
pub fn prepare_workspace(
    base_dir: &Path,
    driver_id: &str,
    mcp_servers: &BTreeMap<String, McpServerSpec>,
) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(base_dir)?;
    let file = match driver_id {
        "cursor-agent" => Some((".cursor", "mcp.json")),
        "gemini" => Some((".gemini", "settings.json")),
        _ => None,
    };
    if let Some((dir, name)) = file {
        let dir = base_dir.join(dir);
        std::fs::create_dir_all(&dir)?;
        let body = serde_json::to_string_pretty(&serde_json::json!({ "mcpServers": mcp_servers }))?;
        std::fs::write(dir.join(name), body)?;
    }
    Ok(base_dir.to_path_buf())
}
