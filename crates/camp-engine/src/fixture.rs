//! Developer tools: the provenance fixture and the one-lesson research probe.
//! Ports of `packages/server/src/fixture.ts` and the `/api/dev/*` routes.

use crate::Engine;
use crate::error::{EngineError, Result};
use camp_core::archive::{ArchivedSource, grade_support, provenance_key, prose_blocks};
use camp_core::ids::{prefixed_id, slugify};
use camp_core::{BuildConfig, Course, CourseLevel, CurationMode, time};
use serde_json::json;
use std::sync::Arc;

const SOURCE_URL: &str = "https://example.invalid/how-a-lithium-ion-battery-works";
const SOURCE_TITLE: &str = "How a Lithium-Ion Battery Works";

/// A page as a page; this is what the viewer renders in its frame.
const ARCHIVED_HTML: &str = r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <title>How a Lithium-Ion Battery Works</title>
  <style>
    body { font: 16px/1.65 Georgia, serif; max-width: 44rem; margin: 0 auto; padding: 2.5rem 1.5rem; color: #1c1c1c; }
    h1 { font-size: 1.9rem; line-height: 1.2; }
    h2 { font-size: 1.25rem; margin-top: 2rem; color: #444; }
    nav { font: 13px/1.4 system-ui, sans-serif; color: #777; border-bottom: 1px solid #ddd; padding-bottom: .75rem; }
    figure { margin: 1.5rem 0; padding: 1rem; background: #f4f4f2; border-left: 3px solid #c9c9c4; }
    figcaption { font: 13px system-ui, sans-serif; color: #666; margin-top: .5rem; }
  </style>
</head>
<body>
  <nav>Home › Explained › Energy storage</nav>
  <h1>How a Lithium-Ion Battery Works</h1>
  <p>A lithium-ion cell stores energy by moving lithium ions back and forth between two electrodes.</p>

  <h2>Discharging</h2>
  <p>During discharge, lithium ions travel from the negative electrode, the anode, through the electrolyte to
  the positive electrode, the cathode, while electrons flow through the external circuit and do useful work.</p>

  <figure>
    <p>The cathode is typically a layered metal oxide such as lithium cobalt oxide, and the anode is usually
    graphite. A porous separator sits between the two electrodes and prevents direct electrical contact while
    still allowing ions to pass through.</p>
    <figcaption>Cell construction, simplified.</figcaption>
  </figure>

  <h2>Charging</h2>
  <p>Charging reverses the process. An external voltage drives lithium ions back into the graphite anode,
  where they sit between the carbon layers in a process called <strong>intercalation</strong>.</p>

  <h2>Thermal runaway</h2>
  <p>Overheating a cell can trigger thermal runaway, a self-sustaining reaction in which rising temperature
  accelerates the reactions that generate still more heat.</p>
</body>
</html>"#;

/// What text extraction produces from the markup above.
const ARCHIVED_TEXT: &[&str] = &[
    "Home › Explained › Energy storage",
    "How a Lithium-Ion Battery Works",
    "A lithium-ion cell stores energy by moving lithium ions back and forth between two electrodes.",
    "Discharging",
    "During discharge, lithium ions travel from the negative electrode, the anode, through the electrolyte to the positive electrode, the cathode, while electrons flow through the external circuit and do useful work.",
    "The cathode is typically a layered metal oxide such as lithium cobalt oxide, and the anode is usually graphite. A porous separator sits between the two electrodes and prevents direct electrical contact while still allowing ions to pass through.",
    "Cell construction, simplified.",
    "Charging",
    "Charging reverses the process. An external voltage drives lithium ions back into the graphite anode, where they sit between the carbon layers in a process called intercalation.",
    "Thermal runaway",
    "Overheating a cell can trigger thermal runaway, a self-sustaining reaction in which rising temperature accelerates the reactions that generate still more heat.",
];

/// How a lesson block is vouched for.
enum Basis {
    /// Brings its own claim: (quote, claim text).
    Claim(&'static str, &'static str),
    /// Points at an earlier block's claim, by claim index.
    Cites(usize),
    /// Nobody vouched for it.
    Uncited,
}

/// The four things a reader can be shown, side by side: quoted, restated,
/// asserted (cited but sharing almost no wording) and uncited.
const BLOCKS: &[(&str, Basis)] = &[
    (
        "During discharge, lithium ions travel from the negative electrode, the anode, through the electrolyte to the positive electrode, the cathode, while electrons flow through the external circuit and do useful work.",
        Basis::Claim(
            "During discharge, lithium ions travel from the negative electrode, the anode, through the electrolyte to the positive electrode, the cathode, while electrons flow through the external circuit and do useful work.",
            "On discharge, ions move anode → cathode internally while electrons take the external circuit.",
        ),
    ),
    (
        "Charging runs the whole thing backwards. An external voltage drives the lithium ions back into the graphite anode, where they settle between the carbon layers in a process called intercalation.",
        Basis::Claim(
            "An external voltage drives lithium ions back into the graphite anode, where they sit between the carbon layers in a process called intercalation",
            "Charging drives ions back into the graphite anode, where they intercalate between carbon layers.",
        ),
    ),
    (
        "Think of the whole cell as a see-saw: tip it one way and the charge carriers slide across to power whatever is attached, tip it back and they return to where they started.",
        Basis::Cites(0),
    ),
    (
        "Modern electric-car packs are assembled from thousands of individual cells wired into modules, and a battery management system watches each one so that no single cell is driven outside its safe voltage window.",
        Basis::Uncited,
    ),
];

/// One unit, one lesson, one exercise, one archived source, made instantly
/// with no agent involved.
pub fn provenance_fixture() -> Result<(Course, ArchivedSource)> {
    let now = time::iso(time::now());
    let claims: Vec<_> = BLOCKS
        .iter()
        .filter_map(|(_, basis)| match basis {
            Basis::Claim(quote, text) => Some(json!({
                "id": prefixed_id("clm", 8),
                "text": text,
                "sourceUrl": SOURCE_URL,
                "quote": quote,
            })),
            _ => None,
        })
        .collect();
    let mut next_claim = 0;
    let mut citations = Vec::new();
    for (markdown, basis) in BLOCKS {
        let claim = match basis {
            Basis::Claim(..) => {
                next_claim += 1;
                &claims[next_claim - 1]
            }
            Basis::Cites(i) => &claims[*i],
            Basis::Uncited => continue,
        };
        // Keyed and graded exactly as a real lesson write is, so the fixture
        // shows the states a genuine build would produce.
        for prose in prose_blocks(markdown) {
            let support = grade_support(
                &prose,
                claim["text"].as_str().unwrap_or_default(),
                claim["quote"].as_str().unwrap_or_default(),
            );
            citations.push(json!({
                "block": provenance_key(&prose),
                "claimId": claim["id"],
                "support": support.level,
                "score": support.score,
            }));
        }
    }
    let notes = BLOCKS.iter().map(|(m, _)| *m).collect::<Vec<_>>().join("\n\n");
    let exercise = json!({
        "id": prefixed_id("exr", 8),
        "type": "multiple_choice",
        "prompt": "During discharge, which way do the lithium ions move?",
        "choices": [
            "From the anode to the cathode",
            "From the cathode to the anode",
            "They stay put; only electrons move",
            "They leave the cell entirely"
        ],
        "answer": "From the anode to the cathode",
        "explanation": "Discharge sends ions from the negative electrode (anode) through the electrolyte to the positive electrode (cathode), while the electrons take the external circuit and do the work.",
        "difficulty": 1,
        "tags": ["discharge"]
    });
    let lesson = json!({
        "id": prefixed_id("lsn", 8),
        "title": "Inside a lithium-ion cell",
        "objective": "Describe what moves where when a lithium-ion cell discharges and charges.",
        "kind": "concept",
        "notes": notes,
        "citations": citations,
        "authored": true,
        "exercises": [exercise]
    });
    let unit = json!({
        "id": prefixed_id("unt", 8),
        "title": "Provenance",
        "description": "A single lesson whose paragraphs have known, checkable origins.",
        "lessons": [lesson]
    });
    let course = json!({
        "id": prefixed_id("crs", 8),
        "slug": slugify("Source Check Test", 80),
        "title": "Source Check Test",
        "topic": "A fixture for checking source provenance in the lesson viewer",
        "description": "One lesson, one exercise, one archived source. Two paragraphs are cited and open the page they came from; one is cited by nobody.",
        "level": "beginner",
        "status": "ready",
        "curation": "manual",
        "color": "#769826",
        "buildConfig": {"maxUnits": 1, "maxLessonsPerUnit": 1, "maxSources": 1, "maxExercisesPerLesson": 3, "skipResearch": true},
        "createdAt": now,
        "updatedAt": now,
        "sources": [{"title": SOURCE_TITLE, "url": SOURCE_URL, "note": "Fixture source, archived locally."}],
        "claims": claims,
        "researchNotes": "Fixture course. The archived page is stored locally; nothing is fetched.",
        "units": [unit],
        "lastBuild": {"finishedAt": now, "written": 1, "total": 1, "deferred": 0, "ok": true, "detail": ""}
    });
    let course: Course = serde_json::from_value(course)
        .map_err(|e| EngineError::internal(format!("fixture course: {e}")))?;
    let archive = ArchivedSource {
        id: prefixed_id("src", 8),
        url: SOURCE_URL.into(),
        title: SOURCE_TITLE.into(),
        fetched_at: now,
        text: ARCHIVED_TEXT.join("\n"),
        html: Some(ARCHIVED_HTML.into()),
        ok: true,
        failure: None,
        passages: None,
    };
    Ok((course, archive))
}

impl Engine {
    fn require_dev_mode(&self) -> Result<()> {
        if self.store.config().dev_mode {
            Ok(())
        } else {
            Err(EngineError::invalid("Developer mode is off."))
        }
    }

    /// Save a fresh provenance fixture. Gated on the developer toggle.
    pub fn create_fixture(&self) -> Result<Course> {
        self.require_dev_mode()?;
        let (mut course, archive) = provenance_fixture()?;
        course.slug = self.store.unique_slug(&course.slug);
        let course = self.store.save_course(course)?;
        self.store.save_archives(&course.id, vec![archive])?;
        self.changed(&course);
        Ok(course)
    }

    /// The smallest course that still runs the real pipeline: one unit, one
    /// lesson, research on. The limits are fixed here, not taken from the
    /// caller, because this spends real usage.
    pub fn dev_probe(self: &Arc<Self>, topic: &str) -> Result<Course> {
        self.require_dev_mode()?;
        let topic = topic.trim();
        if !(2..=300).contains(&topic.chars().count()) {
            return Err(EngineError::invalid("Describe a topic in 2–300 characters."));
        }
        let course = self.create_course(
            topic,
            CourseLevel::Beginner,
            BuildConfig {
                max_units: 1,
                max_lessons_per_unit: 1,
                max_sources: 3,
                max_exercises_per_lesson: 3,
                skip_research: false,
            },
            CurationMode::Auto,
        )?;
        self.start_build(&course.id, None, false)?;
        Ok(course)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use camp_core::archive::SupportLevel;

    #[test]
    fn fixture_shows_every_support_state() {
        let (course, archive) = provenance_fixture().unwrap();
        let lesson = &course.units[0].lessons[0];
        assert_eq!(lesson.exercises.len(), 1);
        assert!(archive.ok && archive.text.contains("intercalation"));
        let levels: Vec<_> = lesson.citations.iter().filter_map(|c| c.support).collect();
        assert!(levels.contains(&SupportLevel::Quoted), "{levels:?}");
        // Three of the four blocks are cited; the last is not.
        assert_eq!(lesson.citations.len(), 3);
    }
}
