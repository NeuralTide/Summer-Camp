//! Versioned schema migrations, tracked in `PRAGMA user_version`.
//!
//! Append to [`MIGRATIONS`]; never edit a shipped entry. Each runs in its own
//! transaction together with the version bump, so a crash mid-migration
//! leaves the previous version intact.

use rusqlite::Connection;

use crate::GraphError;

pub const MIGRATIONS: &[&str] = &[
    // 1: initial schema. Times are Unix milliseconds.
    r#"
    CREATE TABLE concept (
        id          INTEGER PRIMARY KEY,
        key         TEXT NOT NULL UNIQUE,
        name        TEXT NOT NULL,
        kind        TEXT NOT NULL DEFAULT 'concept',
        description TEXT NOT NULL DEFAULT '',
        -- little-endian f32s, for embedding-based merging
        embedding   BLOB,
        user_edited INTEGER NOT NULL DEFAULT 0,
        created_at  INTEGER NOT NULL,
        updated_at  INTEGER NOT NULL
    );
    CREATE TABLE concept_alias (
        alias_key  TEXT PRIMARY KEY,
        concept_id INTEGER NOT NULL REFERENCES concept(id) ON DELETE CASCADE,
        alias      TEXT NOT NULL
    );
    CREATE INDEX concept_alias_concept ON concept_alias(concept_id);
    CREATE TABLE concept_source (
        concept_id  INTEGER NOT NULL REFERENCES concept(id) ON DELETE CASCADE,
        course_id   TEXT NOT NULL,
        lesson_id   TEXT NOT NULL DEFAULT '',
        exercise_id TEXT NOT NULL DEFAULT '',
        role        TEXT NOT NULL,
        PRIMARY KEY (concept_id, course_id, lesson_id, exercise_id, role)
    );
    CREATE INDEX concept_source_course ON concept_source(course_id);
    CREATE TABLE edge (
        src        INTEGER NOT NULL REFERENCES concept(id) ON DELETE CASCADE,
        dst        INTEGER NOT NULL REFERENCES concept(id) ON DELETE CASCADE,
        kind       TEXT NOT NULL,
        weight     REAL NOT NULL,
        provenance TEXT NOT NULL,
        course_id  TEXT,
        created_at INTEGER NOT NULL,
        PRIMARY KEY (src, dst, kind, provenance),
        CHECK (src <> dst)
    );
    CREATE INDEX edge_dst ON edge(dst);
    CREATE INDEX edge_course ON edge(course_id);
    CREATE TABLE misconception (
        id             INTEGER PRIMARY KEY,
        key            TEXT NOT NULL UNIQUE,
        text           TEXT NOT NULL,
        source         TEXT NOT NULL,
        course_id      TEXT,
        confidence     REAL NOT NULL,
        evidence_count INTEGER NOT NULL DEFAULT 1,
        first_seen     INTEGER NOT NULL,
        last_seen      INTEGER NOT NULL,
        resolved       INTEGER NOT NULL DEFAULT 0,
        resolved_at    INTEGER,
        user_edited    INTEGER NOT NULL DEFAULT 0
    );
    CREATE TABLE misconception_concept (
        misconception_id INTEGER NOT NULL REFERENCES misconception(id) ON DELETE CASCADE,
        concept_id       INTEGER NOT NULL REFERENCES concept(id) ON DELETE CASCADE,
        PRIMARY KEY (misconception_id, concept_id)
    );
    CREATE TABLE evidence (
        id               INTEGER PRIMARY KEY,
        kind             TEXT NOT NULL,
        score            REAL NOT NULL,
        weight           REAL NOT NULL,
        at               INTEGER NOT NULL,
        source           TEXT NOT NULL,
        course_id        TEXT,
        note             TEXT NOT NULL DEFAULT '',
        interval_hint    REAL,
        -- set for evidence derived from a file (an SRS card, a lesson), so a re-sync updates it in place
        external_key     TEXT UNIQUE,
        misconception_id INTEGER REFERENCES misconception(id) ON DELETE CASCADE
    );
    CREATE INDEX evidence_course ON evidence(course_id);
    CREATE TABLE evidence_concept (
        evidence_id INTEGER NOT NULL REFERENCES evidence(id) ON DELETE CASCADE,
        concept_id  INTEGER NOT NULL REFERENCES concept(id) ON DELETE CASCADE,
        PRIMARY KEY (evidence_id, concept_id)
    );
    CREATE INDEX evidence_concept_concept ON evidence_concept(concept_id);
    -- derived from evidence by camp_graph::mastery; rebuilt whenever evidence changes
    CREATE TABLE concept_state (
        concept_id     INTEGER PRIMARY KEY REFERENCES concept(id) ON DELETE CASCADE,
        alpha          REAL NOT NULL,
        beta           REAL NOT NULL,
        interval_days  REAL NOT NULL,
        evidence_count INTEGER NOT NULL,
        last_seen      INTEGER NOT NULL,
        next_review    INTEGER NOT NULL
    );
    CREATE TABLE profile_fact (
        id          INTEGER PRIMARY KEY,
        kind        TEXT NOT NULL,
        key         TEXT NOT NULL,
        text        TEXT NOT NULL,
        confidence  REAL NOT NULL,
        source      TEXT NOT NULL,
        created_at  INTEGER NOT NULL,
        updated_at  INTEGER NOT NULL,
        user_edited INTEGER NOT NULL DEFAULT 0,
        UNIQUE (kind, key)
    );
    -- derived evidence the learner deleted; a re-sync must not bring it back
    CREATE TABLE tombstone (
        external_key TEXT PRIMARY KEY,
        course_id    TEXT
    );
    "#,
];

pub fn schema_version(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row("PRAGMA user_version", [], |r| r.get(0))
}

pub const LATEST: i64 = MIGRATIONS.len() as i64;

/// Bring the database up to [`LATEST`]. A no-op when already there.
pub fn migrate(conn: &mut Connection) -> Result<(), GraphError> {
    let found = schema_version(conn)?;
    if found > LATEST {
        return Err(GraphError::TooNew { found, supported: LATEST });
    }
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(found as usize) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", (i + 1) as i64)?;
        tx.commit()?;
    }
    Ok(())
}
