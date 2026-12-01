//! In-memory record of in-flight lesson attempts.
//!
//! The engine keeps this rather than trusting the player because it is what
//! makes the score, heart charges and XP tamper-resistant: the player only ever
//! says "here is my answer to exercise X", and the engine decides what it means.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::{Duration, Instant};

use camp_core::SessionKind;

#[derive(Debug, Clone)]
pub struct ActiveSession {
    pub id: String,
    pub kind: SessionKind,
    pub course_id: String,
    pub lesson_id: Option<String>,
    pub exercise_ids: Vec<String>,
    /// Answered correctly with no prior wrong attempt — the XP basis.
    pub first_try_correct: HashSet<String>,
    pub attempted: HashSet<String>,
    pub wrong_count: u32,
    pub dont_know_count: u32,
    /// Tag → misses, in first-miss order for stable tie-breaking.
    pub missed_tags: BTreeMap<usize, (String, u32)>,
    pub notes: Vec<String>,
    pub started_at: Instant,
    pub completed: bool,
}

impl ActiveSession {
    /// First-try accuracy: retries within a session don't inflate it.
    pub fn score(&self) -> f64 {
        if self.exercise_ids.is_empty() {
            return 0.0;
        }
        self.first_try_correct.len() as f64 / self.exercise_ids.len() as f64
    }

    pub fn miss_tag(&mut self, tag: &str) {
        if let Some((_, n)) = self.missed_tags.values_mut().find(|(t, _)| t == tag) {
            *n += 1;
        } else {
            let at = self.missed_tags.len();
            self.missed_tags.insert(at, (tag.to_string(), 1));
        }
    }

    /// The five most-missed tags, most first.
    pub fn weak_tags(&self) -> Vec<String> {
        let mut tags: Vec<&(String, u32)> = self.missed_tags.values().collect();
        tags.sort_by_key(|a| std::cmp::Reverse(a.1));
        tags.into_iter().take(5).map(|(t, _)| t.clone()).collect()
    }
}

const SESSION_TTL: Duration = Duration::from_secs(6 * 60 * 60);
const MAX_SESSIONS: usize = 200;

#[derive(Default)]
pub struct SessionRegistry {
    sessions: HashMap<String, ActiveSession>,
}

impl SessionRegistry {
    pub fn create(
        &mut self,
        id: String,
        kind: SessionKind,
        course_id: &str,
        lesson_id: Option<String>,
        exercise_ids: Vec<String>,
    ) -> &ActiveSession {
        self.evict_stale();
        let session = ActiveSession {
            id: id.clone(),
            kind,
            course_id: course_id.into(),
            lesson_id,
            exercise_ids,
            first_try_correct: HashSet::new(),
            attempted: HashSet::new(),
            wrong_count: 0,
            dont_know_count: 0,
            missed_tags: BTreeMap::new(),
            notes: Vec::new(),
            started_at: Instant::now(),
            completed: false,
        };
        self.sessions.insert(id.clone(), session);
        &self.sessions[&id]
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut ActiveSession> {
        self.sessions.get_mut(id)
    }

    fn evict_stale(&mut self) {
        self.sessions
            .retain(|_, s| s.started_at.elapsed() < SESSION_TTL);
        // Hard cap as a backstop against unbounded growth from abandoned sessions.
        if self.sessions.len() > MAX_SESSIONS {
            let mut by_age: Vec<(String, Instant)> = self
                .sessions
                .iter()
                .map(|(k, s)| (k.clone(), s.started_at))
                .collect();
            by_age.sort_by_key(|(_, t)| *t);
            let excess = self.sessions.len() - MAX_SESSIONS;
            for (id, _) in by_age.into_iter().take(excess) {
                self.sessions.remove(&id);
            }
        }
    }
}
