//! Loads a real TS-app data directory and checks that every file survives a
//! parse and re-serialise unchanged, so the Rust app can share data with the
//! Node app during the migration.
//!
//! Reads `CAMP_COMPAT_DIR`, falling back to `~/.metaharness`. Skips if neither
//! exists. Never writes to the source directory.

use std::fs;
use std::path::PathBuf;

use camp_core::{Course, Progress, Store, Validate, course_progress, time};
use serde_json::Value;

fn source_dir() -> Option<PathBuf> {
    let dir = std::env::var_os("CAMP_COMPAT_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".metaharness")))?;
    dir.join("courses").is_dir().then_some(dir)
}

/// Explain the first place two JSON values differ.
///
/// A key in the file that the schema doesn't know is not a difference: the TS
/// schema strips unknown keys too, so it would drop them on its next write.
/// Likewise a key missing from the file and filled from its default. Both are
/// printed so a field the port forgot to model, or misnamed, still shows up.
fn diff(path: &str, a: &Value, b: &Value) -> Option<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for k in x.keys().chain(y.keys()) {
                if !y.contains_key(k) {
                    eprintln!("note: unknown key dropped, as the TS app would: {path}.{k}");
                    continue;
                }
                if !x.contains_key(k) {
                    eprintln!("note: missing key filled with its default, as the TS app would: {path}.{k}");
                    continue;
                }
                let (va, vb) = (x.get(k).unwrap_or(&Value::Null), y.get(k).unwrap_or(&Value::Null));
                if let Some(d) = diff(&format!("{path}.{k}"), va, vb) {
                    return Some(d);
                }
            }
            None
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            x.iter().zip(y).enumerate().find_map(|(i, (va, vb))| diff(&format!("{path}[{i}]"), va, vb))
        }
        // Integers written as 1 and 1.0 are the same number.
        (Value::Number(x), Value::Number(y)) if x.as_f64() == y.as_f64() => None,
        _ if a == b => None,
        _ => Some(format!("{path}: {a} != {b}")),
    }
}

#[test]
fn real_data_round_trips() {
    let Some(dir) = source_dir() else {
        eprintln!("no TS data directory found; skipping");
        return;
    };

    let mut checked = 0;
    for entry in fs::read_dir(dir.join("courses")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let original: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        let mut course: Course = serde_json::from_value(original.clone())
            .unwrap_or_else(|e| panic!("{} did not parse: {e}", path.display()));
        if let Err(e) = course.check() {
            panic!("{} failed validation:\n{e}", path.display());
        }
        let back = serde_json::to_value(&course).unwrap();
        if let Some(d) = diff("$", &original, &back) {
            panic!("{} changed on round trip: {d}", path.display());
        }
        checked += 1;
    }
    assert!(checked > 0);

    let progress_path = dir.join("progress.json");
    if progress_path.exists() {
        let original: Value = serde_json::from_str(&fs::read_to_string(&progress_path).unwrap()).unwrap();
        let progress: Progress = serde_json::from_value(original.clone()).unwrap();
        if let Some(d) = diff("$", &original, &serde_json::to_value(&progress).unwrap()) {
            panic!("progress.json changed on round trip: {d}");
        }
    }

    // Open a copy through the store and derive every course map.
    let tmp = tempfile::tempdir().unwrap();
    for sub in ["courses", "archives"] {
        fs::create_dir_all(tmp.path().join(sub)).unwrap();
        for entry in fs::read_dir(dir.join(sub)).into_iter().flatten().flatten() {
            fs::copy(entry.path(), tmp.path().join(sub).join(entry.file_name())).unwrap();
        }
    }
    for file in ["progress.json", "config.json"] {
        if dir.join(file).exists() {
            fs::copy(dir.join(file), tmp.path().join(file)).unwrap();
        }
    }
    let store = Store::open(tmp.path()).unwrap();
    assert!(store.skipped.is_empty(), "skipped: {:?}", store.skipped);
    let progress = store.progress(time::now());
    for summary in store.list_courses() {
        let course = store.get_course(&summary.id).unwrap();
        let view = course_progress(&course, &progress, time::now());
        assert_eq!(view.lessons_total, course.total_lessons());
        let _ = store.get_archives(&course.id);
    }
    eprintln!("round-tripped {checked} courses");
}
