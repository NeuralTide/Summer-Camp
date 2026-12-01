//! Child processes, a line at a time.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::types::{EventSink, HarnessEvent, HarnessResult};

/// Where binaries are looked up. Defaults to `$PATH`; tests point it at a
/// directory of fake CLIs instead of mutating the process environment.
#[derive(Debug, Clone, Default)]
pub struct Locator {
    pub search_path: Option<OsString>,
}

impl Locator {
    pub fn with_path(path: impl Into<OsString>) -> Self {
        Self {
            search_path: Some(path.into()),
        }
    }

    /// Resolve a binary on the search path without shelling out. An absolute
    /// or relative path containing a separator is checked as-is.
    pub fn which(&self, bin: &str) -> Option<PathBuf> {
        if bin.is_empty() {
            return None;
        }
        let direct = Path::new(bin);
        if direct.components().count() > 1 {
            return is_executable(direct).then(|| direct.to_path_buf());
        }
        let paths = self
            .search_path
            .clone()
            .or_else(|| std::env::var_os("PATH"))?;
        let exts: Vec<String> = if cfg!(windows) {
            std::env::var("PATHEXT")
                .unwrap_or_else(|_| ".EXE;.CMD;.BAT".into())
                .split(';')
                .map(str::to_string)
                .collect()
        } else {
            vec![String::new()]
        };
        for dir in std::env::split_paths(&paths) {
            for ext in &exts {
                let candidate = dir.join(format!("{bin}{ext}"));
                if is_executable(&candidate) {
                    return Some(candidate);
                }
            }
        }
        None
    }
}

fn is_executable(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

pub struct SpawnOptions<'a> {
    pub command: &'a Path,
    pub args: &'a [String],
    pub cwd: Option<&'a Path>,
    pub env: &'a [(String, String)],
    /// Written to stdin, then closed. Avoids argv length limits on long prompts.
    pub stdin: Option<&'a str>,
    pub timeout: Option<Duration>,
    pub cancel: Option<&'a CancellationToken>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stream {
    Stdout,
    Stderr,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SpawnResult {
    pub exit_code: Option<i32>,
    pub timed_out: bool,
    pub aborted: bool,
    pub error: Option<String>,
}

/// How long a child gets between SIGTERM and SIGKILL. Some CLIs trap TERM to
/// clean up, and some ignore it.
const KILL_GRACE: Duration = Duration::from_secs(3);

/// Run a child process, delivering stdout/stderr a line at a time. Agent CLIs
/// emit newline-delimited JSON and a read can end mid-line, so partial lines
/// are buffered until the newline arrives. Blank lines are dropped.
pub async fn spawn_lines(
    opts: SpawnOptions<'_>,
    mut on_line: impl FnMut(Stream, String),
) -> SpawnResult {
    let mut cmd = Command::new(opts.command);
    cmd.args(opts.args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(cwd) = opts.cwd {
        cmd.current_dir(cwd);
    }
    for (k, v) in opts.env {
        cmd.env(k, v);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            return SpawnResult {
                error: Some(e.to_string()),
                ..Default::default()
            };
        }
    };

    let (tx, mut rx) = mpsc::unbounded_channel::<(Stream, String)>();
    let mut readers = Vec::new();
    if let Some(out) = child.stdout.take() {
        readers.push(tokio::spawn(read_lines(out, Stream::Stdout, tx.clone())));
    }
    if let Some(err) = child.stderr.take() {
        readers.push(tokio::spawn(read_lines(err, Stream::Stderr, tx.clone())));
    }
    drop(tx);

    if let Some(mut stdin) = child.stdin.take() {
        let input = opts.stdin.unwrap_or("").to_owned();
        // The child may exit before reading stdin; not fatal.
        tokio::spawn(async move {
            let _ = stdin.write_all(input.as_bytes()).await;
            let _ = stdin.shutdown().await;
        });
    }

    let mut result = SpawnResult::default();
    let deadline = opts.timeout.map(|t| tokio::time::Instant::now() + t);
    let never = CancellationToken::new();
    let cancel = opts.cancel.unwrap_or(&never);
    let mut kill_at: Option<tokio::time::Instant> = None;
    let mut exited = false;
    let mut lines_open = true;

    while !(exited && !lines_open) {
        tokio::select! {
            line = rx.recv(), if lines_open => match line {
                Some((stream, text)) => on_line(stream, text),
                None => lines_open = false,
            },
            status = child.wait(), if !exited => {
                exited = true;
                match status {
                    Ok(s) => result.exit_code = s.code(),
                    Err(e) => result.error = Some(e.to_string()),
                }
                // A grandchild holding the pipes open must not hang the run.
                let drain = tokio::time::sleep(Duration::from_secs(2));
                tokio::pin!(drain);
                while lines_open {
                    tokio::select! {
                        line = rx.recv() => match line {
                            Some((stream, text)) => on_line(stream, text),
                            None => lines_open = false,
                        },
                        _ = &mut drain => break,
                    }
                }
                lines_open = false;
            },
            _ = sleep_until(deadline), if !exited && kill_at.is_none() && !result.aborted => {
                result.timed_out = true;
                terminate(&mut child);
                kill_at = Some(tokio::time::Instant::now() + KILL_GRACE);
            },
            _ = cancel.cancelled(), if !exited && kill_at.is_none() && !result.timed_out => {
                result.aborted = true;
                terminate(&mut child);
                kill_at = Some(tokio::time::Instant::now() + KILL_GRACE);
            },
            _ = sleep_until(kill_at), if !exited && kill_at.is_some() => {
                let _ = child.start_kill();
                kill_at = None;
            },
        }
    }
    for r in readers {
        r.abort();
    }
    result
}

async fn sleep_until(at: Option<tokio::time::Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

fn terminate(child: &mut tokio::process::Child) {
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        // SAFETY: plain kill(2) on a pid we spawned and have not reaped.
        unsafe {
            libc::kill(pid as libc::pid_t, libc::SIGTERM);
        }
        return;
    }
    let _ = child.start_kill();
}

async fn read_lines(
    stream: impl AsyncRead + Unpin,
    which: Stream,
    tx: mpsc::UnboundedSender<(Stream, String)>,
) {
    let mut reader = BufReader::new(stream);
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                let line = String::from_utf8_lossy(&buf);
                let line = line.trim_end_matches(['\n', '\r']);
                if !line.trim().is_empty() && tx.send((which, line.to_string())).is_err() {
                    break;
                }
            }
        }
    }
}

/// Collects events and assistant text so each driver doesn't repeat the bookkeeping.
pub struct RunCollector {
    pub events: Vec<HarnessEvent>,
    texts: Vec<String>,
    started: Instant,
    sink: Option<EventSink>,
}

impl RunCollector {
    pub fn new(sink: Option<EventSink>) -> Self {
        Self {
            events: Vec::new(),
            texts: Vec::new(),
            started: Instant::now(),
            sink,
        }
    }

    pub fn emit(&mut self, event: HarnessEvent) {
        if let HarnessEvent::Text { text } = &event
            && !text.is_empty()
        {
            self.texts.push(text.clone());
        }
        if let Some(sink) = &self.sink {
            // A misbehaving listener must not abort the run.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| sink(&event)));
        }
        self.events.push(event);
    }

    pub fn text(&self) -> String {
        self.texts.concat()
    }

    pub fn has_text(&self) -> bool {
        !self.texts.is_empty()
    }

    pub fn finish(mut self, exit_code: Option<i32>, failure: Option<String>) -> HarnessResult {
        let ok = failure.is_none() && exit_code == Some(0);
        self.emit(HarnessEvent::Done { ok, exit_code });
        HarnessResult {
            ok,
            text: self.text(),
            exit_code,
            duration_ms: self.started.elapsed().as_millis() as u64,
            events: self.events,
            error: failure,
        }
    }

    /// Map a spawn outcome onto the run's result.
    pub fn finish_spawn(mut self, result: SpawnResult) -> HarnessResult {
        if result.aborted {
            return self.finish(result.exit_code, Some("cancelled".into()));
        }
        if result.timed_out {
            return self.finish(result.exit_code, Some("timed out".into()));
        }
        if let Some(err) = result.error {
            self.emit(HarnessEvent::Error {
                message: err.clone(),
            });
            return self.finish(result.exit_code, Some(err));
        }
        if result.exit_code != Some(0) {
            let code = result
                .exit_code
                .map_or("null".to_string(), |c| c.to_string());
            return self.finish(result.exit_code, Some(format!("exited with code {code}")));
        }
        self.finish(result.exit_code, None)
    }
}

pub fn safe_json_parse(line: &str) -> Option<serde_json::Value> {
    let trimmed = line.trim();
    if !trimmed.starts_with('{') && !trimmed.starts_with('[') {
        return None;
    }
    serde_json::from_str(trimmed).ok()
}

/// Trim a value to a short one-line summary for the activity log.
pub fn summarize_value(value: &serde_json::Value, max: usize) -> String {
    let s = match value {
        serde_json::Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    summarize_str(&s, max)
}

pub fn summarize_str(s: &str, max: usize) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() > max {
        let cut: String = s.chars().take(max - 1).collect();
        format!("{cut}…")
    } else {
        s
    }
}

/// Run `path args…` and collect stdout, or None on failure. Used for
/// `--version` / `--help` probes.
pub async fn read_output(
    path: &Path,
    args: &[&str],
    include_stderr: bool,
) -> Option<(Option<i32>, String)> {
    let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let mut out = String::new();
    let res = spawn_lines(
        SpawnOptions {
            command: path,
            args: &args,
            cwd: None,
            env: &[],
            stdin: None,
            timeout: Some(Duration::from_secs(15)),
            cancel: None,
        },
        |stream, line| {
            if stream == Stream::Stdout || include_stderr {
                out.push_str(&line);
                out.push('\n');
            }
        },
    )
    .await;
    res.error.is_none().then_some((res.exit_code, out))
}

/// First line of `--version`, if the binary answers.
pub async fn read_version(path: &Path) -> Option<String> {
    let (code, out) = read_output(path, &["--version"], false).await?;
    if code != Some(0) {
        return None;
    }
    let joined = out.lines().collect::<Vec<_>>().join(" ");
    let v = joined.trim().to_string();
    (!v.is_empty()).then_some(v)
}
