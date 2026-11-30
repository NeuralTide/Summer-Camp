//! Writing to the graph from conversation, and the learner's controls over
//! everything in it: view, edit, delete, forget.

use std::collections::BTreeSet;

use camp_core::time::Instant;
use rusqlite::{Connection, OptionalExtension, params};

use crate::ingest::add_edge;
use crate::normalize::concept_key;
use crate::{
    ConceptId, ConceptKind, EdgeKind, EvidenceId, EvidenceKind, FactId, FactKind, Graph, GraphError, MisconceptionId, NewEvidence, Result,
    add_alias_row, check_unit, check_weight, collect_garbage, concepts_of_evidence, ms, recompute, resolve,
};

fn resolve_all(conn: &Connection, matcher: Option<&dyn crate::ConceptMatcher>, names: &[&str], now_ms: i64) -> Result<Vec<ConceptId>> {
    let mut ids = Vec::new();
    for name in names {
        let id = resolve(conn, matcher, name, ConceptKind::Concept, now_ms)?;
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    if ids.is_empty() {
        return Err(GraphError::Invalid("evidence must name at least one concept".into()));
    }
    Ok(ids)
}

fn insert_evidence(conn: &Connection, ev: &NewEvidence<'_>, ids: &[ConceptId], misconception: Option<MisconceptionId>) -> Result<EvidenceId> {
    let score = check_unit("score", ev.score)?;
    let weight = check_weight(ev.weight.unwrap_or_else(|| ev.kind.default_weight()))?;
    conn.execute(
        "INSERT INTO evidence (kind, score, weight, at, source, course_id, note, misconception_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![ev.kind.as_str(), score, weight, ms(ev.at), ev.source, ev.course_id, ev.note, misconception],
    )?;
    let id = conn.last_insert_rowid();
    for c in ids {
        conn.execute("INSERT OR IGNORE INTO evidence_concept (evidence_id, concept_id) VALUES (?1, ?2)", params![id, c])?;
    }
    recompute(conn, ids.iter().copied())?;
    Ok(id)
}

fn require(found: usize, what: impl FnOnce() -> String) -> Result<()> {
    if found == 0 { Err(GraphError::NotFound(what())) } else { Ok(()) }
}

/// Noisy-OR: two independent sightings at 0.6 make 0.84.
fn combine(a: f64, b: f64) -> f64 {
    1.0 - (1.0 - a) * (1.0 - b)
}

impl Graph {
    /* ----------------------------- evidence ----------------------------- */

    /// Record any kind of evidence. Unknown concept names become new concepts.
    pub fn record_evidence(&mut self, ev: NewEvidence<'_>) -> Result<EvidenceId> {
        let now_ms = ms(ev.at);
        self.write(|conn, m| {
            let ids = resolve_all(conn, m, ev.concepts, now_ms)?;
            insert_evidence(conn, &ev, &ids, None)
        })
    }

    /// Something the learner said that shows how well they understand
    /// `concepts`: `score` 1 for a correct, confident explanation, 0 for a
    /// wrong one. Weight 0.5 (half an exercise answer).
    pub fn record_statement(&mut self, concepts: &[&str], score: f64, note: &str, source: &str, now: Instant) -> Result<EvidenceId> {
        self.record_evidence(NewEvidence { kind: EvidenceKind::Statement, concepts, score, weight: None, at: now, source, course_id: None, note })
    }

    /// "I don't know": counts as one wrong answer.
    pub fn record_gap(&mut self, concepts: &[&str], note: &str, source: &str, now: Instant) -> Result<EvidenceId> {
        self.record_evidence(NewEvidence { kind: EvidenceKind::Gap, concepts, score: 0.0, weight: None, at: now, source, course_id: None, note })
    }

    /// The learner's own rating, 0..1, of how well they know `concepts`.
    /// Weight 0.3: people are poor judges of their own knowledge.
    pub fn record_self_report(&mut self, concepts: &[&str], confidence: f64, note: &str, source: &str, now: Instant) -> Result<EvidenceId> {
        self.record_evidence(NewEvidence {
            kind: EvidenceKind::SelfReport,
            concepts,
            score: confidence,
            weight: None,
            at: now,
            source,
            course_id: None,
            note,
        })
    }

    /// Every piece of evidence, newest first, optionally for one concept.
    pub fn evidence(&self, concept: Option<ConceptId>) -> Result<Vec<crate::Evidence>> {
        crate::export::load_evidence(&self.conn, concept)
    }

    /// Correct a piece of evidence. Mastery is rebuilt from the log.
    pub fn edit_evidence(&mut self, id: EvidenceId, score: Option<f64>, weight: Option<f64>, note: Option<&str>) -> Result<()> {
        self.write(|conn, _| {
            let found: i64 = conn.query_row("SELECT COUNT(*) FROM evidence WHERE id = ?1", [id], |r| r.get(0))?;
            let found = found as usize;
            require(found, || format!("evidence {id}"))?;
            if let Some(s) = score {
                conn.execute("UPDATE evidence SET score = ?2 WHERE id = ?1", params![id, check_unit("score", s)?])?;
            }
            if let Some(w) = weight {
                conn.execute("UPDATE evidence SET weight = ?2 WHERE id = ?1", params![id, check_weight(w)?])?;
            }
            if let Some(n) = note {
                conn.execute("UPDATE evidence SET note = ?2 WHERE id = ?1", params![id, n])?;
            }
            recompute(conn, concepts_of_evidence(conn, id)?)
        })
    }

    /// Delete a piece of evidence and undo its effect on mastery. Evidence
    /// derived from progress stays deleted across re-syncs.
    pub fn delete_evidence(&mut self, id: EvidenceId) -> Result<()> {
        self.write(|conn, _| {
            let row: Option<(Option<String>, Option<String>)> =
                conn.query_row("SELECT external_key, course_id FROM evidence WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
            let Some((key, course)) = row else { return Err(GraphError::NotFound(format!("evidence {id}"))) };
            if let Some(key) = key {
                conn.execute("INSERT OR IGNORE INTO tombstone (external_key, course_id) VALUES (?1, ?2)", params![key, course])?;
            }
            let concepts = concepts_of_evidence(conn, id)?;
            conn.execute("DELETE FROM evidence WHERE id = ?1", [id])?;
            recompute(conn, concepts)?;
            collect_garbage(conn)?;
            Ok(())
        })
    }

    /* -------------------------- misconceptions -------------------------- */

    /// Note a misconception, e.g. "thinks electrons flow through the
    /// electrolyte". Seeing the same text again (after normalisation) raises
    /// its confidence and reopens it if it was resolved. Also records a
    /// wrong-answer piece of evidence (weight 0.5) against `concepts`.
    pub fn record_misconception(&mut self, text: &str, concepts: &[&str], confidence: f64, source: &str, now: Instant) -> Result<MisconceptionId> {
        let confidence = check_unit("confidence", confidence)?;
        let key = concept_key(text);
        if key.is_empty() {
            return Err(GraphError::Invalid("misconception text is empty".into()));
        }
        let now_ms = ms(now);
        self.write(|conn, m| {
            let existing: Option<(i64, f64)> =
                conn.query_row("SELECT id, confidence FROM misconception WHERE key = ?1", [&key], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
            let id = match existing {
                Some((id, old)) => {
                    conn.execute(
                        "UPDATE misconception SET confidence = ?2, evidence_count = evidence_count + 1, last_seen = ?3,
                           resolved = 0, resolved_at = NULL, source = ?4 WHERE id = ?1",
                        params![id, combine(old, confidence), now_ms, source],
                    )?;
                    id
                }
                None => {
                    conn.execute(
                        "INSERT INTO misconception (key, text, source, confidence, first_seen, last_seen) VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
                        params![key, text.trim(), source, confidence, now_ms],
                    )?;
                    conn.last_insert_rowid()
                }
            };
            if !concepts.is_empty() {
                let ids = resolve_all(conn, m, concepts, now_ms)?;
                for c in &ids {
                    conn.execute("INSERT OR IGNORE INTO misconception_concept (misconception_id, concept_id) VALUES (?1, ?2)", params![id, c])?;
                }
                let ev = NewEvidence {
                    kind: EvidenceKind::Misconception,
                    concepts,
                    score: 0.0,
                    weight: Some(EvidenceKind::Misconception.default_weight() * confidence.max(0.1)),
                    at: now,
                    source,
                    course_id: None,
                    note: text,
                };
                insert_evidence(conn, &ev, &ids, Some(id))?;
            }
            Ok(id)
        })
    }

    pub fn resolve_misconception(&mut self, id: MisconceptionId, now: Instant) -> Result<()> {
        let n = self.conn.execute("UPDATE misconception SET resolved = 1, resolved_at = ?2 WHERE id = ?1", params![id, ms(now)])?;
        require(n, || format!("misconception {id}"))
    }

    /// The learner's correction of the wording. The tutor's later sightings
    /// still raise its confidence but no longer change the text.
    pub fn edit_misconception(&mut self, id: MisconceptionId, text: &str) -> Result<()> {
        let n = self.conn.execute("UPDATE misconception SET text = ?2, user_edited = 1 WHERE id = ?1", params![id, text.trim()])?;
        require(n, || format!("misconception {id}"))
    }

    /// Delete a misconception and the evidence it produced.
    pub fn delete_misconception(&mut self, id: MisconceptionId) -> Result<()> {
        self.write(|conn, _| {
            let mut stmt = conn.prepare(
                "SELECT ec.concept_id FROM evidence_concept ec JOIN evidence e ON e.id = ec.evidence_id WHERE e.misconception_id = ?1",
            )?;
            let concepts: Vec<ConceptId> = stmt.query_map([id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
            // evidence rows cascade from the misconception
            require(conn.execute("DELETE FROM misconception WHERE id = ?1", [id])?, || format!("misconception {id}"))?;
            recompute(conn, concepts)?;
            collect_garbage(conn)?;
            Ok(())
        })
    }

    /* ----------------------------- profile ------------------------------ */

    /// Learn something about the learner. The same fact (same kind, same
    /// text after normalisation) seen again raises its confidence. A fact the
    /// learner has edited is theirs: the tutor does not overwrite it.
    pub fn set_profile_fact(&mut self, kind: FactKind, text: &str, confidence: f64, source: &str, now: Instant) -> Result<FactId> {
        let confidence = check_unit("confidence", confidence)?;
        let key = concept_key(text);
        if key.is_empty() {
            return Err(GraphError::Invalid("profile fact text is empty".into()));
        }
        let now_ms = ms(now);
        self.write(|conn, _| {
            let existing: Option<(i64, f64, bool)> = conn
                .query_row("SELECT id, confidence, user_edited FROM profile_fact WHERE kind = ?1 AND key = ?2", params![kind.as_str(), key], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                })
                .optional()?;
            match existing {
                Some((id, _, true)) => Ok(id),
                Some((id, old, false)) => {
                    conn.execute(
                        "UPDATE profile_fact SET confidence = ?2, source = ?3, updated_at = ?4 WHERE id = ?1",
                        params![id, combine(old, confidence), source, now_ms],
                    )?;
                    Ok(id)
                }
                None => {
                    conn.execute(
                        "INSERT INTO profile_fact (kind, key, text, confidence, source, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
                        params![kind.as_str(), key, text.trim(), confidence, source, now_ms],
                    )?;
                    Ok(conn.last_insert_rowid())
                }
            }
        })
    }

    /// The learner's own edit. Marks the fact as theirs.
    pub fn edit_profile_fact(&mut self, id: FactId, text: Option<&str>, confidence: Option<f64>, now: Instant) -> Result<()> {
        let now_ms = ms(now);
        self.write(|conn, _| {
            let n = conn.execute("UPDATE profile_fact SET user_edited = 1, updated_at = ?2 WHERE id = ?1", params![id, now_ms])?;
            require(n, || format!("profile fact {id}"))?;
            if let Some(text) = text {
                let key = concept_key(text);
                if key.is_empty() {
                    return Err(GraphError::Invalid("profile fact text is empty".into()));
                }
                conn.execute("UPDATE profile_fact SET text = ?2, key = ?3 WHERE id = ?1", params![id, text.trim(), key])?;
            }
            if let Some(c) = confidence {
                conn.execute("UPDATE profile_fact SET confidence = ?2 WHERE id = ?1", params![id, check_unit("confidence", c)?])?;
            }
            Ok(())
        })
    }

    pub fn delete_profile_fact(&mut self, id: FactId) -> Result<()> {
        let n = self.conn.execute("DELETE FROM profile_fact WHERE id = ?1", [id])?;
        require(n, || format!("profile fact {id}"))
    }

    /* ----------------------------- concepts ----------------------------- */

    /// The concept a name refers to, by normalised name or alias.
    pub fn find_concept(&self, name: &str) -> Result<Option<ConceptId>> {
        crate::lookup_alias(&self.conn, &concept_key(name))
    }

    /// Rename for display; the old name keeps working as an alias.
    pub fn rename_concept(&mut self, id: ConceptId, name: &str, now: Instant) -> Result<()> {
        self.write(|conn, _| {
            let n = conn.execute(
                "UPDATE concept SET name = ?2, user_edited = 1, updated_at = ?3 WHERE id = ?1",
                params![id, name.trim(), ms(now)],
            )?;
            require(n, || format!("concept {id}"))?;
            add_alias_row(conn, id, name)?;
            Ok(())
        })
    }

    pub fn set_description(&mut self, id: ConceptId, description: &str, now: Instant) -> Result<()> {
        let n = self.conn.execute(
            "UPDATE concept SET description = ?2, user_edited = 1, updated_at = ?3 WHERE id = ?1",
            params![id, description.trim(), ms(now)],
        )?;
        require(n, || format!("concept {id}"))
    }

    /// Make `alias` resolve to `id`. Fails if the alias already names another concept.
    pub fn add_alias(&mut self, id: ConceptId, alias: &str) -> Result<()> {
        if let Some(other) = self.find_concept(alias)? {
            return if other == id { Ok(()) } else { Err(GraphError::Invalid(format!("{alias:?} already names concept {other}"))) };
        }
        if !add_alias_row(&self.conn, id, alias)? {
            return Err(GraphError::Invalid(format!("alias {alias:?} is empty")));
        }
        Ok(())
    }

    /// Store an embedding for later merging (see [`crate::ConceptMatcher`]).
    pub fn set_embedding(&mut self, id: ConceptId, embedding: &[f32]) -> Result<()> {
        let n = self.conn.execute("UPDATE concept SET embedding = ?2 WHERE id = ?1", params![id, crate::encode_embedding(embedding)])?;
        require(n, || format!("concept {id}"))
    }

    pub fn embedding(&self, id: ConceptId) -> Result<Option<Vec<f32>>> {
        let blob: Option<Option<Vec<u8>>> = self.conn.query_row("SELECT embedding FROM concept WHERE id = ?1", [id], |r| r.get(0)).optional()?;
        Ok(blob.flatten().map(|b| crate::decode_embedding(&b)))
    }

    /// Add an edge by hand (`provenance` e.g. `tutor` or `user`).
    pub fn add_edge(&mut self, src: ConceptId, dst: ConceptId, kind: EdgeKind, weight: f64, provenance: &str, now: Instant) -> Result<()> {
        check_weight(weight)?;
        let edge = crate::Edge { src, dst, kind, weight, provenance: provenance.to_string(), course_id: None };
        if !add_edge(&self.conn, &edge, ms(now))? {
            return Err(GraphError::Invalid("an edge needs two different concepts".into()));
        }
        Ok(())
    }

    pub fn delete_edge(&mut self, src: ConceptId, dst: ConceptId, kind: EdgeKind) -> Result<usize> {
        let (src, dst) = if kind == EdgeKind::RelatedTo { (src.min(dst), src.max(dst)) } else { (src, dst) };
        Ok(self.conn.execute("DELETE FROM edge WHERE src = ?1 AND dst = ?2 AND kind = ?3", params![src, dst, kind.as_str()])?)
    }

    /// Fold `absorb` into `keep`: aliases, sources, edges, evidence and
    /// misconceptions move over, and mastery is rebuilt from the combined log.
    pub fn merge_concepts(&mut self, keep: ConceptId, absorb: ConceptId, now: Instant) -> Result<()> {
        if keep == absorb {
            return Ok(());
        }
        self.write(|conn, _| {
            for id in [keep, absorb] {
                let exists: bool = conn.query_row("SELECT EXISTS (SELECT 1 FROM concept WHERE id = ?1)", [id], |r| r.get(0))?;
                if !exists {
                    return Err(GraphError::NotFound(format!("concept {id}")));
                }
            }
            for (table, col) in [("concept_alias", "concept_id"), ("concept_source", "concept_id"), ("evidence_concept", "concept_id"), ("misconception_concept", "concept_id")] {
                conn.execute(&format!("UPDATE OR IGNORE {table} SET {col} = ?1 WHERE {col} = ?2"), params![keep, absorb])?;
            }
            conn.execute(
                "INSERT OR IGNORE INTO edge (src, dst, kind, weight, provenance, course_id, created_at)
                 SELECT CASE WHEN src = ?2 THEN ?1 ELSE src END, CASE WHEN dst = ?2 THEN ?1 ELSE dst END,
                        kind, weight, provenance, course_id, created_at
                 FROM edge WHERE (src = ?2 OR dst = ?2)
                   AND (CASE WHEN src = ?2 THEN ?1 ELSE src END) <> (CASE WHEN dst = ?2 THEN ?1 ELSE dst END)",
                params![keep, absorb],
            )?;
            conn.execute(
                "UPDATE concept SET
                   kind = CASE WHEN kind = 'topic' OR (SELECT kind FROM concept WHERE id = ?2) = 'topic' THEN 'topic' ELSE 'concept' END,
                   description = CASE WHEN description = '' THEN (SELECT description FROM concept WHERE id = ?2) ELSE description END,
                   user_edited = 1, updated_at = ?3
                 WHERE id = ?1",
                params![keep, absorb, ms(now)],
            )?;
            conn.execute("DELETE FROM concept WHERE id = ?1", [absorb])?;
            recompute(conn, [keep])
        })
    }

    /// Delete a concept with everything about it. Evidence that was only
    /// about this concept goes too; evidence shared with others is unlinked.
    pub fn delete_concept(&mut self, id: ConceptId) -> Result<()> {
        self.write(|conn, _| {
            conn.execute(
                "DELETE FROM evidence WHERE id IN (SELECT evidence_id FROM evidence_concept WHERE concept_id = ?1)
                   AND id NOT IN (SELECT evidence_id FROM evidence_concept WHERE concept_id <> ?1)",
                [id],
            )?;
            require(conn.execute("DELETE FROM concept WHERE id = ?1", [id])?, || format!("concept {id}"))?;
            Ok(())
        })
    }

    /* ------------------------------ forget ------------------------------ */

    /// Remove everything a course contributed: its concepts (unless other
    /// courses or conversations also use them), edges, evidence and
    /// misconceptions. Call alongside `Progress::forget_course`.
    pub fn forget_course(&mut self, course_id: &str) -> Result<()> {
        self.write(|conn, _| {
            let mut stmt = conn.prepare(
                "SELECT DISTINCT ec.concept_id FROM evidence_concept ec JOIN evidence e ON e.id = ec.evidence_id WHERE e.course_id = ?1",
            )?;
            let touched: BTreeSet<ConceptId> = stmt.query_map([course_id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
            conn.execute("DELETE FROM evidence WHERE course_id = ?1", [course_id])?;
            conn.execute("DELETE FROM misconception WHERE course_id = ?1", [course_id])?;
            conn.execute("DELETE FROM concept_source WHERE course_id = ?1", [course_id])?;
            conn.execute("DELETE FROM edge WHERE course_id = ?1", [course_id])?;
            conn.execute("DELETE FROM tombstone WHERE course_id = ?1", [course_id])?;
            collect_garbage(conn)?;
            let remaining: Vec<ConceptId> = touched
                .into_iter()
                .filter(|id| conn.query_row("SELECT EXISTS (SELECT 1 FROM concept WHERE id = ?1)", [id], |r| r.get(0)).unwrap_or(false))
                .collect();
            recompute(conn, remaining)
        })
    }

    /// Delete everything, then compact the file so nothing lingers on disk.
    pub fn forget_all(&mut self) -> Result<()> {
        self.write(|conn, _| {
            conn.execute_batch(
                "DELETE FROM evidence; DELETE FROM misconception; DELETE FROM profile_fact; DELETE FROM edge;
                 DELETE FROM concept_source; DELETE FROM concept_alias; DELETE FROM concept_state; DELETE FROM concept;
                 DELETE FROM tombstone;",
            )?;
            Ok(())
        })?;
        self.conn.execute_batch("VACUUM")?;
        Ok(())
    }
}
