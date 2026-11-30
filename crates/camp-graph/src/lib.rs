//! The learner knowledge graph: what this learner knows, what they are shaky
//! on, what they misunderstand, and what they care about.
//!
//! One SQLite file, `<data dir>/graph.sqlite`, holds:
//!
//! - **concepts** (with aliases, sources and an optional embedding) and
//!   **edges** between them (`prerequisite_of`, `part_of`, `related_to`), built
//!   from courses by [`Graph::ingest_course`];
//! - an **evidence log** (exercise results, lesson scores, things said in
//!   chat, "I don't know", self-reports), filled by [`Graph::ingest_progress`]
//!   and the `record_*` calls;
//! - per-concept **mastery**, derived from the evidence log by the model in
//!   [`mastery`] and rebuilt whenever evidence changes, so deleting evidence
//!   really does undo its effect;
//! - **misconceptions** and **profile facts** (interests, goals, background,
//!   preferences).
//!
//! The learner owns all of it: everything can be listed, edited, deleted and
//! exported ([`Graph::export`]); [`Graph::forget_course`] and
//! [`Graph::forget_all`] remove data for good (`secure_delete` is on, and
//! `forget_all` vacuums). Nothing here touches the network.

pub mod mastery;
pub mod migrate;
mod model;
pub mod normalize;

mod export;
mod ingest;
mod query;
mod record;
mod summary;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use camp_core::time::{self, Instant};
use rusqlite::{Connection, OptionalExtension, params};

pub use mastery::MasteryState;
pub use model::*;
pub use summary::estimate_tokens;

#[derive(Debug, thiserror::Error)]
pub enum GraphError {
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("graph schema version {found} is newer than this build supports ({supported})")]
    TooNew { found: i64, supported: i64 },
    #[error("{0} not found")]
    NotFound(String),
    #[error("invalid input: {0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, GraphError>;

/// Hook for merging concepts by meaning rather than spelling.
///
/// When a name matches no key or alias, the graph embeds it and compares it
/// with every stored concept embedding; the best match at or above
/// [`threshold`](Self::threshold) cosine similarity is taken, and the name is
/// recorded as an alias so the lookup is exact next time. New concepts get
/// their embedding stored as they are created. With no matcher set, merging
/// is by normalised name and alias only.
pub trait ConceptMatcher: Send {
    fn embed(&self, text: &str) -> Option<Vec<f32>>;
    fn threshold(&self) -> f32 {
        0.9
    }
}

pub struct Graph {
    conn: Connection,
    matcher: Option<Box<dyn ConceptMatcher>>,
}

/// File name inside the data directory.
pub const FILE_NAME: &str = "graph.sqlite";

pub fn default_path() -> PathBuf {
    camp_core::store::default_data_dir().join(FILE_NAME)
}

impl Graph {
    /// Open (creating and migrating as needed) the graph at `path`.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        if let Some(parent) = path.as_ref().parent() {
            std::fs::create_dir_all(parent)?;
        }
        Self::init(Connection::open(path)?)
    }

    /// `<data dir>/graph.sqlite`, where the data dir is camp-core's.
    pub fn open_default() -> Result<Self> {
        Self::open(default_path())
    }

    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(mut conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "foreign_keys", true)?;
        // Deleted rows are overwritten on disk, not just unlinked.
        conn.pragma_update(None, "secure_delete", true)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        migrate::migrate(&mut conn)?;
        Ok(Self { conn, matcher: None })
    }

    pub fn schema_version(&self) -> Result<i64> {
        Ok(migrate::schema_version(&self.conn)?)
    }

    pub fn set_matcher(&mut self, matcher: Option<Box<dyn ConceptMatcher>>) {
        self.matcher = matcher;
    }

    /// Run `f` in a transaction, committing on success.
    fn write<R>(&mut self, f: impl FnOnce(&Connection, Option<&dyn ConceptMatcher>) -> Result<R>) -> Result<R> {
        let tx = self.conn.transaction()?;
        let out = f(&tx, self.matcher.as_deref())?;
        tx.commit()?;
        Ok(out)
    }
}

/* ------------------------------------------------------------------ */
/* Shared helpers                                                      */
/* ------------------------------------------------------------------ */

pub(crate) fn ms(t: Instant) -> i64 {
    t.timestamp_millis()
}

pub(crate) fn iso_ms(ms: i64) -> String {
    time::iso(time::from_millis(ms))
}

pub(crate) fn check_unit(name: &str, x: f64) -> Result<f64> {
    if x.is_finite() && (0.0..=1.0).contains(&x) {
        Ok(x)
    } else {
        Err(GraphError::Invalid(format!("{name} must be between 0 and 1, got {x}")))
    }
}

pub(crate) fn check_weight(x: f64) -> Result<f64> {
    if x.is_finite() && x > 0.0 && x <= 100.0 {
        Ok(x)
    } else {
        Err(GraphError::Invalid(format!("weight must be in (0, 100], got {x}")))
    }
}

pub(crate) fn encode_embedding(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

pub(crate) fn decode_embedding(b: &[u8]) -> Vec<f32> {
    b.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect()
}

pub fn cosine(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    let na: f32 = a.iter().map(|x| x * x).sum::<f32>().sqrt();
    let nb: f32 = b.iter().map(|x| x * x).sum::<f32>().sqrt();
    if na == 0.0 || nb == 0.0 { 0.0 } else { dot / (na * nb) }
}

pub(crate) fn lookup_alias(conn: &Connection, key: &str) -> Result<Option<ConceptId>> {
    Ok(conn.query_row("SELECT concept_id FROM concept_alias WHERE alias_key = ?1", [key], |r| r.get(0)).optional()?)
}

pub(crate) fn add_alias_row(conn: &Connection, id: ConceptId, alias: &str) -> Result<bool> {
    let key = normalize::concept_key(alias);
    if key.is_empty() {
        return Ok(false);
    }
    Ok(conn.execute("INSERT OR IGNORE INTO concept_alias (alias_key, concept_id, alias) VALUES (?1, ?2, ?3)", params![key, id, alias.trim()])?
        > 0)
}

/// Find the concept a name refers to, creating it if there is none.
pub(crate) fn resolve(conn: &Connection, matcher: Option<&dyn ConceptMatcher>, name: &str, kind: ConceptKind, now_ms: i64) -> Result<ConceptId> {
    let key = normalize::concept_key(name);
    if key.is_empty() {
        return Err(GraphError::Invalid(format!("concept name {name:?} has no letters or digits")));
    }
    if let Some(id) = lookup_alias(conn, &key)? {
        if kind == ConceptKind::Topic {
            conn.execute("UPDATE concept SET kind = 'topic' WHERE id = ?1", [id])?;
        }
        return Ok(id);
    }
    let embedding = matcher.and_then(|m| m.embed(name));
    if let (Some(m), Some(e)) = (matcher, &embedding) {
        let mut stmt = conn.prepare("SELECT id, embedding FROM concept WHERE embedding IS NOT NULL")?;
        let best = stmt
            .query_map([], |r| Ok((r.get::<_, ConceptId>(0)?, r.get::<_, Vec<u8>>(1)?)))?
            .filter_map(|r| r.ok())
            .map(|(id, blob)| (id, cosine(e, &decode_embedding(&blob))))
            .filter(|(_, sim)| *sim >= m.threshold())
            .max_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((id, _)) = best {
            add_alias_row(conn, id, name)?;
            return Ok(id);
        }
    }
    conn.execute(
        "INSERT INTO concept (key, name, kind, embedding, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
        params![key, normalize::display_name(name), kind.as_str(), embedding.as_deref().map(encode_embedding), now_ms],
    )?;
    let id = conn.last_insert_rowid();
    add_alias_row(conn, id, name)?;
    Ok(id)
}

/// Rebuild `concept_state` for these concepts from their evidence.
pub(crate) fn recompute(conn: &Connection, ids: impl IntoIterator<Item = ConceptId>) -> Result<()> {
    let mut stmt = conn.prepare_cached(
        "SELECT e.score, e.weight, e.at, e.interval_hint FROM evidence e
         JOIN evidence_concept ec ON ec.evidence_id = e.id
         WHERE ec.concept_id = ?1 ORDER BY e.at, e.id",
    )?;
    for id in ids.into_iter().collect::<BTreeSet<_>>() {
        let observations = stmt
            .query_map([id], |r| {
                Ok(mastery::Observation { score: r.get(0)?, weight: r.get(1)?, at_ms: r.get(2)?, interval_hint: r.get(3)? })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let s = MasteryState::fold(observations);
        match (s.last_seen_ms, s.next_review_ms()) {
            (Some(last), Some(next)) if s.evidence_count > 0 => {
                conn.execute(
                    "INSERT INTO concept_state (concept_id, alpha, beta, interval_days, evidence_count, last_seen, next_review)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                     ON CONFLICT(concept_id) DO UPDATE SET alpha = excluded.alpha, beta = excluded.beta,
                       interval_days = excluded.interval_days, evidence_count = excluded.evidence_count,
                       last_seen = excluded.last_seen, next_review = excluded.next_review",
                    params![id, s.alpha, s.beta, s.interval_days, s.evidence_count, last, next],
                )?;
            }
            _ => {
                conn.execute("DELETE FROM concept_state WHERE concept_id = ?1", [id])?;
            }
        }
    }
    Ok(())
}

/// Delete concepts nothing refers to any more: no course source, no
/// evidence, no misconception, and never touched by the learner.
pub(crate) fn collect_garbage(conn: &Connection) -> Result<usize> {
    Ok(conn.execute(
        "DELETE FROM concept WHERE user_edited = 0
           AND id NOT IN (SELECT concept_id FROM concept_source)
           AND id NOT IN (SELECT concept_id FROM evidence_concept)
           AND id NOT IN (SELECT concept_id FROM misconception_concept)",
        [],
    )?)
}

pub(crate) fn concepts_of_evidence(conn: &Connection, evidence_id: EvidenceId) -> Result<Vec<ConceptId>> {
    let mut stmt = conn.prepare_cached("SELECT concept_id FROM evidence_concept WHERE evidence_id = ?1")?;
    Ok(stmt.query_map([evidence_id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
}
