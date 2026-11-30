//! Keeps `assets/manifest.json`, `assets/sfx/` and the `Cue` enum in step, and
//! checks every shipped clip decodes to what the manifest says it is.

use std::collections::BTreeSet;
use std::io::Cursor;
use std::path::{Path, PathBuf};

use camp_sfx::Cue;
use rodio::{Decoder, Source};
use serde::Deserialize;

#[derive(Deserialize)]
struct Manifest {
    cues: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: String,
    file: String,
    prompt: String,
    duration_s: f64,
    loudness_lufs: f64,
    true_peak_dbtp: f64,
    source: Source_,
    generated_at: String,
    #[serde(default)]
    #[allow(dead_code)]
    note: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
struct Source_ {
    provider: String,
    model: String,
    generation_id: String,
    requested_duration_s: f64,
    prompt_influence: f64,
}

fn assets() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("assets")
}

fn manifest() -> Manifest {
    let text = std::fs::read_to_string(assets().join("manifest.json")).expect("read manifest.json");
    serde_json::from_str(&text).expect("parse manifest.json")
}

#[test]
fn manifest_lists_every_cue_in_enum_order() {
    let ids: Vec<_> = manifest().cues.into_iter().map(|e| e.id).collect();
    let cues: Vec<_> = Cue::ALL.iter().map(|c| c.id().to_string()).collect();
    assert_eq!(ids, cues);
}

#[test]
fn manifest_entries_are_complete_and_point_at_the_embedded_file() {
    for (entry, &cue) in manifest().cues.iter().zip(Cue::ALL) {
        assert_eq!(entry.file, format!("sfx/{}.ogg", entry.id));
        assert!(
            !entry.prompt.trim().is_empty(),
            "{} has no prompt",
            entry.id
        );
        assert!(!entry.generated_at.is_empty(), "{} has no date", entry.id);
        assert_eq!(entry.source.provider, "ElevenLabs");
        assert!(!entry.source.generation_id.is_empty());
        assert!(
            entry.true_peak_dbtp <= -1.0,
            "{} true peak {}",
            entry.id,
            entry.true_peak_dbtp
        );
        assert!(
            (-32.0..=-15.0).contains(&entry.loudness_lufs),
            "{} loudness {}",
            entry.id,
            entry.loudness_lufs
        );
        let on_disk = std::fs::read(assets().join(&entry.file)).expect("clip file");
        assert!(
            on_disk == cue.bytes(),
            "{} on disk differs from the embedded bytes",
            entry.id
        );
    }
}

#[test]
fn no_stray_clips_in_the_assets_folder() {
    let listed: BTreeSet<_> = manifest().cues.into_iter().map(|e| e.file).collect();
    let on_disk: BTreeSet<_> = std::fs::read_dir(assets().join("sfx"))
        .unwrap()
        .map(|e| format!("sfx/{}", e.unwrap().file_name().to_string_lossy()))
        .collect();
    assert_eq!(on_disk, listed);
}

#[test]
fn every_clip_decodes_to_a_short_loud_enough_mono_clip_of_the_listed_length() {
    for (entry, &cue) in manifest().cues.iter().zip(Cue::ALL) {
        let decoder =
            Decoder::new(Cursor::new(cue.bytes())).unwrap_or_else(|e| panic!("{}: {e}", entry.id));
        assert_eq!(decoder.channels().get(), 1, "{} is not mono", entry.id);
        assert_eq!(
            decoder.sample_rate().get(),
            44_100,
            "{} sample rate",
            entry.id
        );
        let samples: Vec<rodio::Sample> = decoder.collect();
        let seconds = samples.len() as f64 / 44_100.0;
        assert!(
            (0.1..=1.5).contains(&seconds),
            "{} is {seconds:.3}s",
            entry.id
        );
        assert!(
            (seconds - entry.duration_s).abs() < 0.03,
            "{} decodes to {seconds:.3}s, manifest says {}",
            entry.id,
            entry.duration_s
        );
        let peak = samples
            .iter()
            .fold(0.0, |m: rodio::Sample, s| m.max(s.abs()));
        // Normalised to about -1 dBTP (0.89); 0.5 is -6 dBFS. Allow for the
        // gap between sample peak and true peak.
        assert!(
            (0.5..=0.95).contains(&peak),
            "{} sample peak {peak}",
            entry.id
        );
    }
}
