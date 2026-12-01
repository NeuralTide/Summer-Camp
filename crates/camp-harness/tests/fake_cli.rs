//! Drives each driver against a fake CLI script on a private search path.
#![cfg(unix)]

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use camp_harness::{
    CancellationToken, DriverRegistry, HarnessEvent, Locator, McpServerSpec, ResolveError,
    RunOptions, prepare_workspace,
};

fn script(dir: &Path, name: &str, body: &str) {
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{body}")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

const FAKE_CLAUDE: &str = r#"
case "$1" in
  --version) echo "1.2.3 (Claude Code)"; exit 0;;
  --help) printf '  --model <model>  alias (e.g. %sopus%s or %sclaude-x-9%s)\n  --effort <level>  effort\n' "'" "'" "'" "'"; exit 0;;
esac
# Echo argv to stderr so the test can see what was passed.
for a in "$@"; do echo "ARG:$a" >&2; done
PROMPT=$(cat)
printf '{"type":"assistant","message":{"content":[{"type":"thinking","thinking":"hmm"},{"type":"text","text":"Hello "},{"type":"tool_use","name":"mcp__camp__save","input":{"a":1}}]}}\n'
# A line split across two writes must still arrive whole.
printf '{"type":"user","message":{"content":[{"type":"tool_result","content":"saved ok","is_error":false}]}}'
sleep 0.1
printf '\n{"type":"assistant","message":{"content":[{"type":"text","text":"got: %s"}]}}\n' "$PROMPT"
printf '{"type":"result","subtype":"success","result":"ignored","total_cost_usd":0.5,"usage":{"input_tokens":10,"output_tokens":2}}\n'
"#;

fn opts(prompt: &str) -> RunOptions {
    RunOptions {
        prompt: prompt.into(),
        ..Default::default()
    }
}

#[tokio::test]
async fn claude_streams_events() {
    let dir = tempfile::tempdir().unwrap();
    script(dir.path(), "claude", FAKE_CLAUDE);
    let reg = DriverRegistry::with_locator(Locator::with_path(dir.path()), "");

    let statuses = reg.statuses().await;
    let claude = statuses.iter().find(|s| s.id == "claude").unwrap();
    assert!(claude.available);
    assert_eq!(claude.version.as_deref(), Some("1.2.3 (Claude Code)"));
    assert_eq!(
        claude.models.as_ref().unwrap(),
        &["haiku", "sonnet", "opus", "fable", "claude-x-9"]
    );
    assert_eq!(claude.efforts.as_ref().unwrap().len(), 5);
    assert!(!statuses.iter().find(|s| s.id == "codex").unwrap().available);

    let (driver, _) = reg.resolve("auto", true).await.unwrap();
    assert_eq!(driver.id(), "claude");

    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = seen.clone();
    let mut o = opts("PING");
    o.on_event = Some(Arc::new(move |e: &HarnessEvent| {
        sink.lock().unwrap().push(e.clone())
    }));
    o.model = "opus".into();
    o.mcp_servers = BTreeMap::from([(
        "camp".into(),
        McpServerSpec {
            command: "camp-mcp".into(),
            args: vec![],
            env: None,
        },
    )]);
    o.allowed_tools = vec!["mcp__camp__save".into(), "WebSearch".into()];
    let result = driver.run(o).await;

    assert!(result.ok, "{result:?}");
    assert_eq!(result.text, "Hello got: PING");
    let args: Vec<&str> = result
        .events
        .iter()
        .filter_map(|e| match e {
            HarnessEvent::Stderr { text } => text.strip_prefix("ARG:"),
            _ => None,
        })
        .collect();
    assert!(args.contains(&"--strict-mcp-config"));
    assert!(args.contains(&"mcp__camp__save,WebSearch"));
    // Compared as JSON: key order depends on whether serde_json's
    // `preserve_order` feature is on, which feature unification decides.
    let want: serde_json::Value =
        serde_json::json!({"mcpServers": {"camp": {"args": [], "command": "camp-mcp"}}});
    assert!(
        args.iter()
            .any(|a| serde_json::from_str::<serde_json::Value>(a).ok() == Some(want.clone())),
        "{args:?}"
    );
    assert!(
        result
            .events
            .contains(&HarnessEvent::Reasoning { text: "hmm".into() })
    );
    assert!(result.events.contains(&HarnessEvent::ToolResult {
        name: "tool".into(),
        ok: true,
        summary: Some("saved ok".into())
    }));
    assert!(result.events.contains(&HarnessEvent::Usage {
        input_tokens: Some(10),
        output_tokens: Some(2),
        cost_usd: Some(0.5)
    }));
    assert!(matches!(
        result.events.last(),
        Some(HarnessEvent::Done {
            ok: true,
            exit_code: Some(0)
        })
    ));
    assert_eq!(
        seen.lock().unwrap().len(),
        result.events.len(),
        "the sink saw every event live"
    );
}

#[tokio::test]
async fn timeout_and_cancel_kill_the_child() {
    let dir = tempfile::tempdir().unwrap();
    // Ignores TERM, so only the SIGKILL escalation can stop it.
    script(
        dir.path(),
        "slow",
        "trap '' TERM\necho started\nwhile true; do sleep 0.05; done\n",
    );
    let reg = DriverRegistry::with_locator(Locator::with_path(dir.path()), "slow {prompt}");
    let custom = reg.get("custom").unwrap();

    let mut o = opts("x");
    o.timeout = Some(Duration::from_millis(200));
    let started = std::time::Instant::now();
    let r = custom.run(o).await;
    assert_eq!(r.error.as_deref(), Some("timed out"));
    assert!(started.elapsed() < Duration::from_secs(8));
    assert_eq!(r.text, "started\n");

    script(dir.path(), "slow2", "echo started\nexec sleep 30\n");
    reg.set_custom_command("slow2");
    let token = CancellationToken::new();
    let mut o = opts("x");
    o.cancel = Some(token.clone());
    let t = token.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(150)).await;
        t.cancel();
    });
    let started = std::time::Instant::now();
    let r = custom.run(o).await;
    assert_eq!(r.error.as_deref(), Some("cancelled"));
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "TERM is enough for a well-behaved child"
    );
}

#[tokio::test]
async fn custom_template_and_stdin() {
    let dir = tempfile::tempdir().unwrap();
    script(
        dir.path(),
        "echoer",
        "for a in \"$@\"; do echo \"[$a]\"; done\ncat\nexit 3\n",
    );
    let reg = DriverRegistry::with_locator(Locator::with_path(dir.path()), "echoer --mcp {mcp}");
    let custom = reg.get("custom").unwrap();
    let r = custom
        .run(RunOptions {
            system_prompt: Some("SYS".into()),
            ..opts("body")
        })
        .await;
    assert!(!r.ok);
    assert_eq!(r.error.as_deref(), Some("exited with code 3"));
    // Blank lines are dropped, as in the TS line splitter.
    assert_eq!(r.text, "[--mcp]\n[{\"mcpServers\":{}}]\nSYS\n---\nbody\n");

    let status = custom.detect().await;
    assert!(status.available);
    reg.set_custom_command("does-not-exist {prompt}");
    assert!(!custom.detect().await.available);
    let err = reg.resolve("custom", true).await.err().unwrap();
    assert!(matches!(err, ResolveError::NotInstalled { .. }));
    assert!(matches!(
        reg.resolve("auto", true).await,
        Err(ResolveError::NoneUsable(_))
    ));
}

#[tokio::test]
async fn codex_legacy_and_modern() {
    let dir = tempfile::tempdir().unwrap();
    script(
        dir.path(),
        "codex",
        r#"
if [ "$1" = "exec" ] && [ "$2" = "--help" ]; then echo "Usage: codex exec [--json]"; exit 0; fi
if [ "$1" = "--version" ]; then echo "codex 0.9"; exit 0; fi
cat >/dev/null
echo '{"msg":{"type":"agent_message","message":"done"}}'
echo '{"msg":{"type":"mcp_tool_call_begin","invocation":{"tool":"save_plan","arguments":{"x":1}}}}'
echo '{"msg":{"type":"mcp_tool_call_end","invocation":{"tool":"save_plan"},"result":{"is_error":true}}}'
echo 'not json'
"#,
    );
    let reg = DriverRegistry::with_locator(Locator::with_path(dir.path()), "");
    let codex = reg.get("codex").unwrap();
    let status = codex.detect().await;
    assert!(status.supports_mcp);
    let r = codex.run(opts("p")).await;
    assert!(r.ok);
    assert_eq!(r.text, "done");
    assert!(r.events.contains(&HarnessEvent::ToolResult {
        name: "save_plan".into(),
        ok: false,
        summary: Some("{\"is_error\":true}".into())
    }));
    assert!(r.events.contains(&HarnessEvent::Stderr {
        text: "not json".into()
    }));
}

#[test]
fn workspace_files() {
    let dir = tempfile::tempdir().unwrap();
    let servers = BTreeMap::from([(
        "camp".to_string(),
        McpServerSpec {
            command: "c".into(),
            args: vec!["mcp".into()],
            env: None,
        },
    )]);
    prepare_workspace(dir.path(), "gemini", &servers).unwrap();
    let raw = std::fs::read_to_string(dir.path().join(".gemini/settings.json")).unwrap();
    assert!(raw.contains("\"command\": \"c\""));
    prepare_workspace(dir.path(), "claude", &servers).unwrap();
    assert!(!dir.path().join(".cursor").exists());
}
