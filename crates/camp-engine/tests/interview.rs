//! The setup interview against a fake agent CLI: the transcript goes in, the
//! control block comes back out parsed and validated.
#![cfg(unix)]
use camp_core::{CourseLevel, CurationMode};
use camp_engine::{
    Engine,
    authoring::RunOverrides,
    prompts::{ChatRole, ChatTurn},
};
use camp_harness::CancellationToken;

#[tokio::test]
async fn interview_turn_returns_suggestions_then_a_ready_setup() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("agent.py");
    std::fs::write(
        &script,
        r#"
import sys
prompt = sys.stdin.read()
if "xyzzy-veteran" in prompt:
    print('Building four units on openings.\n```metaharness\n{"ready": {"topic": "Chess openings", "level": "advanced", "curation": "review", "buildConfig": {"maxUnits": 4, "maxLessonsPerUnit": 5, "maxExercisesPerLesson": 8, "maxSources": 8, "skipResearch": false}}}\n```')
else:
    print('How much chess have you played?\n```metaharness\n{"suggest": ["None", "Some", "I am experienced"]}\n```')
"#,
    )
    .unwrap();
    let engine = Engine::open(dir.path().join("data")).unwrap();
    engine
        .store
        .update_config(|c| {
            c.driver = "custom".into();
            c.custom_command = format!("python3 '{}' {{mcp}}", script.display());
        })
        .unwrap();
    let mut turns = vec![ChatTurn {
        role: ChatRole::User,
        text: "Chess".into(),
    }];
    let first = engine
        .interview(&turns, &RunOverrides::default(), CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(first.text, "How much chess have you played?");
    assert_eq!(first.suggest, ["None", "Some", "I am experienced"]);
    assert!(first.ready.is_none());

    turns.push(ChatTurn {
        role: ChatRole::Assistant,
        text: first.text,
    });
    turns.push(ChatTurn {
        role: ChatRole::User,
        text: "xyzzy-veteran".into(),
    });
    let second = engine
        .interview(&turns, &RunOverrides::default(), CancellationToken::new())
        .await
        .unwrap();
    let ready = second.ready.expect("ready setup");
    assert_eq!(ready.level, CourseLevel::Advanced);
    assert_eq!(ready.curation, CurationMode::Review);
    assert_eq!(ready.build_config.max_units, 4);
    assert_eq!(second.text, "Building four units on openings.");
}
