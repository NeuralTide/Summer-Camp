//! Reading rows back out, and the full export the learner can take away.

use std::collections::HashMap;

use camp_core::time::{self, Instant};
use rusqlite::{Connection, Row};

use crate::{
    Concept, ConceptId, ConceptKind, ConceptSource, ConceptView, Edge, EdgeKind, Evidence, EvidenceKind, Export, ExportedConcept, FactKind,
    Graph, MasteryState, Misconception, ProfileFact, Result, SourceRole, decode_embedding, iso_ms, ms,
};

fn kind_err(what: &str, s: &str) -> rusqlite::Error {
    rusqlite::Error::InvalidColumnType(0, format!("unknown {what} {s:?}"), rusqlite::types::Type::Text)
}

fn parse<T>(what: &str, s: String, f: impl Fn(&str) -> Option<T>) -> rusqlite::Result<T> {
    f(&s).ok_or_else(|| kind_err(what, &s))
}

pub(crate) fn load_states(conn: &Connection) -> Result<HashMap<ConceptId, MasteryState>> {
    let mut stmt = conn.prepare("SELECT concept_id, alpha, beta, interval_days, evidence_count, last_seen FROM concept_state")?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, ConceptId>(0)?,
            MasteryState {
                alpha: r.get(1)?,
                beta: r.get(2)?,
                interval_days: r.get(3)?,
                evidence_count: r.get(4)?,
                last_seen_ms: Some(r.get(5)?),
            },
        ))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn view(id: ConceptId, name: &str, kind: ConceptKind, state: Option<&MasteryState>, now_ms: i64) -> ConceptView {
    let s = state.copied().unwrap_or_default();
    ConceptView {
        id,
        name: name.to_string(),
        kind,
        mastery: s.mastery(now_ms),
        mean: if s.evidence_count == 0 { 0.0 } else { s.mean() },
        uncertainty: s.uncertainty(now_ms),
        evidence_count: s.evidence_count,
        interval_days: s.interval_days,
        last_seen: s.last_seen_ms.map(iso_ms),
        next_review: s.next_review_ms().map(iso_ms),
    }
}

/// Bare concept rows (id, name, kind), for the query engine.
pub(crate) fn load_nodes(conn: &Connection) -> Result<Vec<(ConceptId, String, ConceptKind)>> {
    let mut stmt = conn.prepare("SELECT id, name, kind FROM concept ORDER BY id")?;
    let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, parse("concept kind", r.get(2)?, ConceptKind::parse)?)))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn load_concepts(conn: &Connection, only: Option<ConceptId>) -> Result<Vec<Concept>> {
    let mut aliases: HashMap<ConceptId, Vec<String>> = HashMap::new();
    let mut stmt = conn.prepare("SELECT concept_id, alias FROM concept_alias ORDER BY alias")?;
    for row in stmt.query_map([], |r| Ok((r.get::<_, ConceptId>(0)?, r.get::<_, String>(1)?)))? {
        let (id, a) = row?;
        aliases.entry(id).or_default().push(a);
    }
    let mut sources: HashMap<ConceptId, Vec<ConceptSource>> = HashMap::new();
    let mut stmt = conn.prepare("SELECT concept_id, course_id, lesson_id, exercise_id, role FROM concept_source ORDER BY course_id, lesson_id, exercise_id")?;
    for row in stmt.query_map([], |r| {
        Ok((
            r.get::<_, ConceptId>(0)?,
            ConceptSource {
                course_id: r.get(1)?,
                lesson_id: r.get(2)?,
                exercise_id: r.get(3)?,
                role: parse("source role", r.get(4)?, SourceRole::parse)?,
            },
        ))
    })? {
        let (id, s) = row?;
        sources.entry(id).or_default().push(s);
    }
    let mut stmt = conn.prepare(
        "SELECT id, key, name, kind, description, user_edited, embedding IS NOT NULL, created_at FROM concept
         WHERE ?1 IS NULL OR id = ?1 ORDER BY id",
    )?;
    let rows = stmt.query_map([only], |r| {
        let id: ConceptId = r.get(0)?;
        Ok(Concept {
            id,
            key: r.get(1)?,
            name: r.get(2)?,
            kind: parse("concept kind", r.get(3)?, ConceptKind::parse)?,
            description: r.get(4)?,
            aliases: aliases.remove(&id).unwrap_or_default(),
            sources: sources.remove(&id).unwrap_or_default(),
            user_edited: r.get(5)?,
            has_embedding: r.get(6)?,
            created_at: iso_ms(r.get(7)?),
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

fn edge_row(r: &Row<'_>) -> rusqlite::Result<Edge> {
    Ok(Edge {
        src: r.get(0)?,
        dst: r.get(1)?,
        kind: parse("edge kind", r.get(2)?, EdgeKind::parse)?,
        weight: r.get(3)?,
        provenance: r.get(4)?,
        course_id: r.get(5)?,
    })
}

pub(crate) fn load_edges(conn: &Connection) -> Result<Vec<Edge>> {
    let mut stmt = conn.prepare("SELECT src, dst, kind, weight, provenance, course_id FROM edge ORDER BY src, dst, kind, provenance")?;
    Ok(stmt.query_map([], edge_row)?.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn load_evidence(conn: &Connection, concept: Option<ConceptId>) -> Result<Vec<Evidence>> {
    let mut links: HashMap<i64, Vec<ConceptId>> = HashMap::new();
    let mut stmt = conn.prepare("SELECT evidence_id, concept_id FROM evidence_concept ORDER BY concept_id")?;
    for row in stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, ConceptId>(1)?)))? {
        let (e, c) = row?;
        links.entry(e).or_default().push(c);
    }
    let mut stmt = conn.prepare(
        "SELECT id, kind, score, weight, at, source, course_id, note, interval_hint, misconception_id FROM evidence
         WHERE ?1 IS NULL OR id IN (SELECT evidence_id FROM evidence_concept WHERE concept_id = ?1)
         ORDER BY at DESC, id DESC",
    )?;
    let rows = stmt.query_map([concept], |r| {
        let id: i64 = r.get(0)?;
        Ok(Evidence {
            id,
            kind: parse("evidence kind", r.get(1)?, EvidenceKind::parse)?,
            concepts: links.get(&id).cloned().unwrap_or_default(),
            score: r.get(2)?,
            weight: r.get(3)?,
            at: iso_ms(r.get(4)?),
            source: r.get(5)?,
            course_id: r.get(6)?,
            note: r.get(7)?,
            interval_hint: r.get(8)?,
            misconception_id: r.get(9)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn load_misconceptions(conn: &Connection) -> Result<Vec<Misconception>> {
    let mut links: HashMap<i64, Vec<ConceptId>> = HashMap::new();
    let mut stmt = conn.prepare("SELECT misconception_id, concept_id FROM misconception_concept ORDER BY concept_id")?;
    for row in stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, ConceptId>(1)?)))? {
        let (m, c) = row?;
        links.entry(m).or_default().push(c);
    }
    let mut stmt = conn.prepare(
        "SELECT id, text, source, course_id, confidence, evidence_count, first_seen, last_seen, resolved, resolved_at, user_edited
         FROM misconception ORDER BY resolved, last_seen DESC, id",
    )?;
    let rows = stmt.query_map([], |r| {
        let id: i64 = r.get(0)?;
        Ok(Misconception {
            id,
            text: r.get(1)?,
            concepts: links.get(&id).cloned().unwrap_or_default(),
            source: r.get(2)?,
            course_id: r.get(3)?,
            confidence: r.get(4)?,
            evidence_count: r.get(5)?,
            first_seen: iso_ms(r.get(6)?),
            last_seen: iso_ms(r.get(7)?),
            resolved: r.get(8)?,
            resolved_at: r.get::<_, Option<i64>>(9)?.map(iso_ms),
            user_edited: r.get(10)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn load_profile(conn: &Connection) -> Result<Vec<ProfileFact>> {
    let mut stmt = conn.prepare(
        "SELECT id, kind, text, confidence, source, created_at, updated_at, user_edited FROM profile_fact
         ORDER BY kind, confidence DESC, updated_at DESC, id",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(ProfileFact {
            id: r.get(0)?,
            kind: parse("fact kind", r.get(1)?, FactKind::parse)?,
            text: r.get(2)?,
            confidence: r.get(3)?,
            source: r.get(4)?,
            created_at: iso_ms(r.get(5)?),
            updated_at: iso_ms(r.get(6)?),
            user_edited: r.get(7)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

impl Graph {
    pub fn concepts(&self) -> Result<Vec<Concept>> {
        load_concepts(&self.conn, None)
    }

    pub fn concept(&self, id: ConceptId) -> Result<Option<Concept>> {
        Ok(load_concepts(&self.conn, Some(id))?.pop())
    }

    pub fn edges(&self) -> Result<Vec<Edge>> {
        load_edges(&self.conn)
    }

    /// Open ones first, then most recently seen.
    pub fn misconceptions(&self) -> Result<Vec<Misconception>> {
        load_misconceptions(&self.conn)
    }

    pub fn profile_facts(&self) -> Result<Vec<ProfileFact>> {
        load_profile(&self.conn)
    }

    /// Everything the graph holds about the learner.
    pub fn export(&self, now: Instant) -> Result<Export> {
        let states = load_states(&self.conn)?;
        let mut embeddings: HashMap<ConceptId, Vec<f32>> = HashMap::new();
        let mut stmt = self.conn.prepare("SELECT id, embedding FROM concept WHERE embedding IS NOT NULL")?;
        for row in stmt.query_map([], |r| Ok((r.get::<_, ConceptId>(0)?, r.get::<_, Vec<u8>>(1)?)))? {
            let (id, blob) = row?;
            embeddings.insert(id, decode_embedding(&blob));
        }
        let now_ms = ms(now);
        let concepts = self
            .concepts()?
            .into_iter()
            .map(|c| ExportedConcept {
                state: view(c.id, &c.name, c.kind, states.get(&c.id), now_ms),
                embedding: embeddings.remove(&c.id),
                concept: c,
            })
            .collect();
        Ok(Export {
            schema_version: self.schema_version()?,
            exported_at: time::iso(now),
            concepts,
            edges: self.edges()?,
            evidence: self.evidence(None)?,
            misconceptions: self.misconceptions()?,
            profile: self.profile_facts()?,
        })
    }

    pub fn export_json(&self, now: Instant) -> Result<String> {
        Ok(serde_json::to_string_pretty(&self.export(now)?)?)
    }
}
