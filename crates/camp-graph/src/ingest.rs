//! Building the graph from courses, and mastery from progress.
//!
//! Both are idempotent: re-ingesting a course replaces what it contributed,
//! and re-ingesting progress updates each card's evidence in place (keyed by
//! `card:<exercise id>` and `lesson:<lesson id>`), so the app can simply call
//! them again after every lesson.

use std::collections::{BTreeSet, HashMap};

use camp_core::schema::{Course, Exercise, Lesson};
use camp_core::time::{self, Instant};
use camp_core::Progress;
use rusqlite::{Connection, OptionalExtension, params};

use crate::normalize::is_generic_tag;
use crate::{ConceptId, ConceptKind, Edge, EdgeKind, EvidenceKind, Graph, IngestReport, Result, SourceRole, ms, recompute, resolve};

/// Key points longer than this are sentences, not concept names; they go into
/// the lesson's description instead of becoming nodes.
const MAX_KEY_POINT_WORDS: usize = 6;
/// Cap on how many exercise answers one card's history counts as.
const MAX_CARD_WEIGHT: f64 = 8.0;

/// The concept names an exercise exercises: its non-generic tags, or the
/// lesson title when it has none.
pub fn exercise_concepts(lesson: &Lesson, exercise: &Exercise) -> Vec<String> {
    let tags: Vec<String> = exercise.base.tags.iter().filter(|t| !is_generic_tag(t)).cloned().collect();
    if tags.is_empty() { vec![lesson.title.clone()] } else { tags }
}

fn add_source(conn: &Connection, id: ConceptId, course_id: &str, lesson_id: &str, exercise_id: &str, role: SourceRole) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO concept_source (concept_id, course_id, lesson_id, exercise_id, role) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, course_id, lesson_id, exercise_id, role.as_str()],
    )?;
    Ok(())
}

/// Insert an edge, keeping the larger weight if it exists. False for a self-loop.
pub(crate) fn add_edge(conn: &Connection, e: &Edge, now_ms: i64) -> Result<bool> {
    let Edge { src, dst, kind, weight, ref provenance, ref course_id } = *e;
    if src == dst {
        return Ok(false);
    }
    let (src, dst) = if kind == EdgeKind::RelatedTo { (src.min(dst), src.max(dst)) } else { (src, dst) };
    conn.execute(
        "INSERT INTO edge (src, dst, kind, weight, provenance, course_id, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(src, dst, kind, provenance) DO UPDATE SET weight = max(weight, excluded.weight)",
        params![src, dst, kind.as_str(), weight, provenance, course_id, now_ms],
    )?;
    Ok(true)
}

fn fill_description(conn: &Connection, id: ConceptId, text: &str) -> Result<()> {
    let text = text.trim();
    if !text.is_empty() {
        conn.execute("UPDATE concept SET description = ?2 WHERE id = ?1 AND description = '' AND user_edited = 0", params![id, text])?;
    }
    Ok(())
}

struct Upsert<'a> {
    key: String,
    kind: EvidenceKind,
    score: f64,
    weight: f64,
    at_ms: i64,
    course_id: &'a str,
    note: String,
    interval_hint: Option<f64>,
    concepts: Vec<ConceptId>,
}

/// Insert or update derived evidence by external key. Returns the concepts
/// whose state needs rebuilding, or `None` if the learner deleted it before.
fn upsert_evidence(conn: &Connection, u: Upsert<'_>) -> Result<Option<Vec<ConceptId>>> {
    let tombstoned: bool =
        conn.query_row("SELECT EXISTS (SELECT 1 FROM tombstone WHERE external_key = ?1)", [&u.key], |r| r.get(0))?;
    if tombstoned {
        return Ok(None);
    }
    let existing: Option<i64> = conn.query_row("SELECT id FROM evidence WHERE external_key = ?1", [&u.key], |r| r.get(0)).optional()?;
    let mut touched = Vec::new();
    let id = match existing {
        Some(id) => {
            touched.extend(crate::concepts_of_evidence(conn, id)?);
            conn.execute(
                "UPDATE evidence SET kind = ?2, score = ?3, weight = ?4, at = ?5, course_id = ?6, note = ?7, interval_hint = ?8 WHERE id = ?1",
                params![id, u.kind.as_str(), u.score, u.weight, u.at_ms, u.course_id, u.note, u.interval_hint],
            )?;
            conn.execute("DELETE FROM evidence_concept WHERE evidence_id = ?1", [id])?;
            id
        }
        None => {
            conn.execute(
                "INSERT INTO evidence (kind, score, weight, at, source, course_id, note, interval_hint, external_key)
                 VALUES (?1, ?2, ?3, ?4, 'progress', ?5, ?6, ?7, ?8)",
                params![u.kind.as_str(), u.score, u.weight, u.at_ms, u.course_id, u.note, u.interval_hint, u.key],
            )?;
            conn.last_insert_rowid()
        }
    };
    for c in &u.concepts {
        conn.execute("INSERT OR IGNORE INTO evidence_concept (evidence_id, concept_id) VALUES (?1, ?2)", params![id, c])?;
    }
    touched.extend(u.concepts);
    Ok(Some(touched))
}

impl Graph {
    /// Add a course's concepts and edges, replacing whatever an earlier
    /// ingest of the same course contributed.
    ///
    /// - course, unit and lesson titles become `topic` nodes, linked
    ///   lesson `part_of` unit `part_of` course;
    /// - exercise tags (minus generic ones like `definitions`) become concepts
    ///   `part_of` their lesson, and tags on the same exercise are `related_to`;
    /// - short blueprint key points become concepts `part_of` the lesson;
    ///   long ones fill the lesson's description;
    /// - blueprint prerequisites become concepts `prerequisite_of` the lesson
    ///   (weight 1), and each lesson is `prerequisite_of` the next (weight 0.5).
    pub fn ingest_course(&mut self, course: &Course, now: Instant) -> Result<IngestReport> {
        let now_ms = ms(now);
        self.write(|conn, matcher| {
            let cid = course.id.as_str();
            conn.execute("DELETE FROM concept_source WHERE course_id = ?1", [cid])?;
            conn.execute("DELETE FROM edge WHERE course_id = ?1", [cid])?;
            let mut concepts = BTreeSet::new();
            let mut edges = 0;
            let structure = format!("course:{cid}:structure");
            let order = format!("course:{cid}:order");
            let blueprint = format!("course:{cid}:blueprint");
            let co_tag = format!("course:{cid}:co-tag");
            let mut edge = |src, dst, kind, weight, prov: &str| -> Result<()> {
                let e = Edge { src, dst, kind, weight, provenance: prov.to_string(), course_id: Some(cid.to_string()) };
                edges += usize::from(add_edge(conn, &e, now_ms)?);
                Ok(())
            };

            let course_node = resolve(conn, matcher, &course.title, ConceptKind::Topic, now_ms)?;
            add_source(conn, course_node, cid, "", "", SourceRole::Course)?;
            fill_description(conn, course_node, &course.description)?;
            concepts.insert(course_node);

            let mut previous_lesson: Option<ConceptId> = None;
            for unit in &course.units {
                let unit_node = resolve(conn, matcher, &unit.title, ConceptKind::Topic, now_ms)?;
                add_source(conn, unit_node, cid, "", "", SourceRole::Unit)?;
                fill_description(conn, unit_node, &unit.description)?;
                edge(unit_node, course_node, EdgeKind::PartOf, 1.0, &structure)?;
                concepts.insert(unit_node);

                for lesson in &unit.lessons {
                    let lesson_node = resolve(conn, matcher, &lesson.title, ConceptKind::Topic, now_ms)?;
                    add_source(conn, lesson_node, cid, &lesson.id, "", SourceRole::Lesson)?;
                    concepts.insert(lesson_node);
                    edge(lesson_node, unit_node, EdgeKind::PartOf, 1.0, &structure)?;
                    if let Some(prev) = previous_lesson {
                        edge(prev, lesson_node, EdgeKind::PrerequisiteOf, 0.5, &order)?;
                    }
                    previous_lesson = Some(lesson_node);

                    let mut description = if lesson.blueprint.summary.trim().is_empty() {
                        lesson.objective.clone()
                    } else {
                        lesson.blueprint.summary.clone()
                    };
                    for kp in &lesson.blueprint.key_points {
                        if kp.split_whitespace().count() <= MAX_KEY_POINT_WORDS {
                            let Ok(id) = resolve(conn, matcher, kp, ConceptKind::Concept, now_ms) else { continue };
                            add_source(conn, id, cid, &lesson.id, "", SourceRole::KeyPoint)?;
                            edge(id, lesson_node, EdgeKind::PartOf, 1.0, &structure)?;
                            concepts.insert(id);
                        } else {
                            description.push_str("\n- ");
                            description.push_str(kp.trim());
                        }
                    }
                    fill_description(conn, lesson_node, &description)?;

                    for prereq in &lesson.blueprint.prerequisites {
                        let Ok(id) = resolve(conn, matcher, prereq, ConceptKind::Concept, now_ms) else { continue };
                        add_source(conn, id, cid, &lesson.id, "", SourceRole::Prerequisite)?;
                        edge(id, lesson_node, EdgeKind::PrerequisiteOf, 1.0, &blueprint)?;
                        concepts.insert(id);
                    }

                    for exercise in &lesson.exercises {
                        let mut on_exercise = Vec::new();
                        for tag in exercise.base.tags.iter().filter(|t| !is_generic_tag(t)) {
                            let Ok(id) = resolve(conn, matcher, tag, ConceptKind::Concept, now_ms) else { continue };
                            add_source(conn, id, cid, &lesson.id, exercise.id(), SourceRole::Tag)?;
                            edge(id, lesson_node, EdgeKind::PartOf, 1.0, &structure)?;
                            concepts.insert(id);
                            on_exercise.push(id);
                        }
                        for (i, a) in on_exercise.iter().enumerate() {
                            for b in &on_exercise[i + 1..] {
                                edge(*a, *b, EdgeKind::RelatedTo, 0.5, &co_tag)?;
                            }
                        }
                    }
                }
            }
            crate::collect_garbage(conn)?;
            Ok(IngestReport { concepts: concepts.len(), edges, evidence: 0, skipped: 0 })
        })
    }

    /// Replay progress into evidence: one piece per SRS card (score = the
    /// card's average, weight = its reviews up to 8, interval = the card's, so
    /// the concept falls due when the card does) and one per lesson attempt
    /// with a completion time. Cards whose course is not in `courses` are
    /// counted as skipped. Ingest the courses first.
    pub fn ingest_progress(&mut self, progress: &Progress, courses: &[Course], now: Instant) -> Result<IngestReport> {
        let by_id: HashMap<&str, &Course> = courses.iter().map(|c| (c.id.as_str(), c)).collect();
        self.write(|conn, matcher| {
            let mut report = IngestReport::default();
            let mut touched = BTreeSet::new();
            let now_ms = ms(now);

            for card in progress.cards.values() {
                let found = by_id.get(card.course_id.as_str()).and_then(|course| {
                    let (_, lesson) = course.find_lesson(&card.lesson_id)?;
                    let exercise = lesson.exercises.iter().find(|e| e.id() == card.exercise_id)?;
                    Some((lesson, exercise))
                });
                let Some((lesson, exercise)) = found else {
                    report.skipped += 1;
                    continue;
                };
                if card.reps == 0 {
                    continue;
                }
                let mut ids = vec![resolve(conn, matcher, &lesson.title, ConceptKind::Topic, now_ms)?];
                for name in exercise_concepts(lesson, exercise) {
                    let id = resolve(conn, matcher, &name, ConceptKind::Concept, now_ms)?;
                    if !ids.contains(&id) {
                        ids.push(id);
                    }
                }
                if let Some(t) = upsert_evidence(
                    conn,
                    Upsert {
                        key: format!("card:{}", card.exercise_id),
                        kind: EvidenceKind::Exercise,
                        score: card.avg_score.clamp(0.0, 1.0),
                        weight: f64::from(card.reps).min(MAX_CARD_WEIGHT),
                        at_ms: time::millis(&card.last_reviewed_at),
                        course_id: &card.course_id,
                        note: format!("{} reviews, {} lapses", card.reps, card.lapses),
                        interval_hint: Some(card.interval_days),
                        concepts: ids,
                    },
                )? {
                    touched.extend(t);
                    report.evidence += 1;
                }
            }

            for lp in progress.lessons.values() {
                let Some(lesson) = by_id.get(lp.course_id.as_str()).and_then(|c| c.find_lesson(&lp.lesson_id)).map(|(_, l)| l) else {
                    report.skipped += 1;
                    continue;
                };
                let Some(at) = &lp.last_completed_at else { continue };
                let id = resolve(conn, matcher, &lesson.title, ConceptKind::Topic, now_ms)?;
                if let Some(t) = upsert_evidence(
                    conn,
                    Upsert {
                        key: format!("lesson:{}", lp.lesson_id),
                        kind: EvidenceKind::LessonResult,
                        score: lp.last_score.clamp(0.0, 1.0),
                        weight: EvidenceKind::LessonResult.default_weight() * f64::from(lp.completions.clamp(1, 3)),
                        at_ms: time::millis(at),
                        course_id: &lp.course_id,
                        note: format!("{} completions, best {:.0}%", lp.completions, lp.best_score * 100.0),
                        interval_hint: None,
                        concepts: vec![id],
                    },
                )? {
                    touched.extend(t);
                    report.evidence += 1;
                }
            }

            report.concepts = touched.len();
            recompute(conn, touched)?;
            Ok(report)
        })
    }
}
