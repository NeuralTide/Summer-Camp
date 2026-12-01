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

#[test]
fn outline_saves_while_reviewing_and_replaces_sources() {
    use camp_core::{LessonKind, PlanLesson, PlanUnit, Source};
    let dir = tempfile::tempdir().unwrap();
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/smoke-data/courses/course-review.json");
    std::fs::create_dir_all(dir.path().join("courses")).unwrap();
    std::fs::copy(&src, dir.path().join("courses/course-review.json")).unwrap();
    let engine = Engine::open(dir.path()).unwrap();
    let lesson = |t: &str| PlanLesson { title: t.into(), objective: "Do it".into(), kind: LessonKind::Concept, blueprint: None };
    let course = engine
        .save_outline(
            "course-review",
            vec![PlanUnit { title: "Renamed".into(), description: String::new(), lessons: vec![lesson("One"), lesson("Two")] }],
            vec![Source { title: "Only".into(), url: None, note: None }],
        )
        .unwrap();
    assert_eq!(course.status, camp_core::CourseStatus::Reviewing);
    assert_eq!(course.units[0].title, "Renamed");
    assert_eq!(course.sources.len(), 1);
    // Build limits still apply: four lessons in a three-lesson unit is refused or trimmed.
    let many = (0..4).map(|i| lesson(&format!("L{i}"))).collect();
    let r = engine.save_outline("course-review", vec![PlanUnit { title: "U".into(), description: String::new(), lessons: many }], vec![]);
    assert!(r.map(|c| c.units[0].lessons.len() <= 3).unwrap_or(true));
}
