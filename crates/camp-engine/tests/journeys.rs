use camp_core::{Answer, BuildConfig, CourseLevel, CurationMode, SessionKind};
use camp_engine::Engine;
use serde_json::json;
fn setup() -> (tempfile::TempDir, std::sync::Arc<Engine>, String, String) {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::open(dir.path()).unwrap();
    let course = engine
        .create_course(
            "Testing",
            CourseLevel::Beginner,
            BuildConfig::default(),
            CurationMode::Manual,
        )
        .unwrap();
    let course=engine.plan(&course.id,serde_json::from_value(json!({"title":"Testing","units":[{"title":"Basics","lessons":[{"title":"First steps","objective":"Recognize a fact"}]}]})).unwrap()).unwrap();
    let lesson = course.units[0].lessons[0].id.clone();
    engine.write_lesson(&course.id,&lesson,serde_json::from_value(json!({"blocks":[{"markdown":"Two plus two is four."}],"exercises":(0..3).map(|i|json!({"type":"true_false","prompt":format!("Two plus two is four. Check {i}"),"answer":true,"explanation":"Add two pairs.","tags":["arithmetic"]})).collect::<Vec<_>>()})).unwrap()).unwrap();
    (dir, engine, course.id, lesson)
}
#[test]
fn lesson_persists_once_and_rejects_replay() {
    let (dir, engine, id, lesson) = setup();
    let session = engine
        .start_session(&id, Some(&lesson), SessionKind::Lesson, None)
        .unwrap();
    assert!(engine.complete(&session.id).is_err());
    assert!(
        engine
            .answer(
                &session.id,
                "foreign",
                Answer::Boolean { value: true },
                None
            )
            .is_err()
    );
    let result = engine
        .answer(
            &session.id,
            &session.exercises[0].id,
            Answer::Boolean { value: true },
            None,
        )
        .unwrap();
    assert!(result.result.correct);
    assert!(
        engine
            .answer(
                &session.id,
                &session.exercises[0].id,
                Answer::Boolean { value: true },
                None
            )
            .is_err()
    );
    for ex in session.exercises.iter().skip(1) {
        engine
            .answer(&session.id, &ex.id, Answer::Boolean { value: true }, None)
            .unwrap();
    }
    let complete = engine.complete(&session.id).unwrap();
    assert!(complete.passed);
    assert!(complete.xp_awarded > 0);
    assert!(engine.complete(&session.id).is_err());
    let xp = engine.store.progress(camp_core::time::now()).xp;
    drop(engine);
    let reopened = Engine::open(dir.path()).unwrap();
    assert_eq!(reopened.store.progress(camp_core::time::now()).xp, xp);
}
#[test]
fn quiz_does_not_charge_hearts_or_award_xp() {
    let (_dir, engine, id, _) = setup();
    let before = engine.store.progress(camp_core::time::now());
    let session = engine
        .start_session(&id, None, SessionKind::Quiz, None)
        .unwrap();
    engine
        .answer(
            &session.id,
            &session.exercises[0].id,
            Answer::DontKnow,
            Some("Review this".into()),
        )
        .unwrap();
    for ex in session.exercises.iter().skip(1) {
        engine
            .answer(&session.id, &ex.id, Answer::Boolean { value: true }, None)
            .unwrap();
    }
    let result = engine.complete(&session.id).unwrap();
    assert_eq!(result.xp_awarded, 0);
    assert_eq!(result.dont_know_count, 1);
    assert_eq!(result.reflection_notes, ["Review this"]);
    let after = engine.store.progress(camp_core::time::now());
    assert_eq!(before.hearts, after.hearts);
    assert_eq!(before.xp, after.xp);
    assert_eq!(after.cards.len(), 3);
    assert!(after.lessons.is_empty());
}
#[test]
fn portable_import_regenerates_identifiers_and_keeps_content() {
    let (_dir, engine, id, lesson) = setup();
    let bundle = engine.export_course(&id).unwrap();
    let imported = engine.import_course(bundle).unwrap();
    assert_ne!(imported.id, id);
    assert_ne!(imported.units[0].lessons[0].id, lesson);
    assert_eq!(imported.authored_lessons(), 1);
    let original = engine.course(&id).unwrap();
    assert_ne!(
        original.units[0].lessons[0].exercises[0].base.id,
        imported.units[0].lessons[0].exercises[0].base.id
    );
    let bundle = engine.export_lesson(&id, &lesson).unwrap();
    let updated = engine
        .import_lesson(&imported.id, &imported.units[0].id, bundle)
        .unwrap();
    assert_eq!(updated.total_lessons(), 2);
}
