//! tools/smoke-data must load and play every exercise type, or the smoke
//! script's per-exercise runs would silently fall back to the home screen.
use camp_core::SessionKind;
use camp_engine::Engine;

#[test]
fn smoke_fixture_plays_every_exercise_type() {
    let dir = tempfile::tempdir().unwrap();
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/smoke-data");
    std::fs::create_dir_all(dir.path().join("courses")).unwrap();
    std::fs::copy(src.join("config.json"), dir.path().join("config.json")).unwrap();
    std::fs::copy(
        src.join("courses/course-smoke.json"),
        dir.path().join("courses/course-smoke.json"),
    )
    .unwrap();
    let engine = Engine::open(dir.path()).unwrap();
    let session = engine
        .start_session("course-smoke", Some("lesson-all"), SessionKind::Lesson, None)
        .unwrap();
    assert_eq!(session.exercises.len(), 10);
}
