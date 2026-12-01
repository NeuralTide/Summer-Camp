//! Tutor replies stream: each piece the agent writes reaches the caller
//! before the full reply returns.
#![cfg(unix)]
use camp_engine::Engine;
use camp_harness::CancellationToken;
use std::sync::{Arc, Mutex};

#[tokio::test]
async fn reply_streams_pieces_as_they_arrive() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("agent.sh");
    std::fs::write(&script, "#!/bin/sh\ncat >/dev/null\necho 'First line.'\necho 'Second line.'\n").unwrap();
    let engine = Engine::open(dir.path().join("data")).unwrap();
    engine
        .store
        .update_config(|c| {
            c.driver = "custom".into();
            c.custom_command = format!("sh '{}' {{mcp}}", script.display());
        })
        .unwrap();
    let seen = Arc::new(Mutex::new(Vec::<String>::new()));
    let sink = seen.clone();
    let text = engine
        .reply_streaming(
            "Explain.".into(),
            None,
            CancellationToken::new(),
            Some(Arc::new(move |piece: &str| sink.lock().unwrap().push(piece.to_owned()))),
        )
        .await
        .unwrap();
    assert!(text.contains("First line.") && text.contains("Second line."), "{text}");
    let pieces = seen.lock().unwrap().join("");
    assert!(pieces.contains("First line.") && pieces.contains("Second line."), "{pieces}");
}
