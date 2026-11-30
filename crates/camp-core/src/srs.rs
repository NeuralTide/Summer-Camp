//! SM-2 spaced repetition, adapted for graded (0..1) rather than 0..5 answers.
//!
//! One card per exercise. Cards are created lazily the first time an exercise
//! is answered, so planning a course costs nothing until the learner studies.

use serde::{Deserialize, Serialize};

use crate::time::{self, Instant};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SrsCard {
    pub exercise_id: String,
    pub course_id: String,
    pub lesson_id: String,
    /// Ease factor. Higher means longer gaps. Floored at [`MIN_EASE`].
    pub ease: f64,
    /// Days until the next review.
    pub interval_days: f64,
    /// Consecutive successful reviews. Resets to 0 on a lapse.
    pub streak: u32,
    pub reps: u32,
    pub lapses: u32,
    pub due_at: String,
    pub last_reviewed_at: String,
    /// Rolling average score, used for weak-area reporting.
    pub avg_score: f64,
}

pub const MIN_EASE: f64 = 1.3;
const DAY_MS: f64 = 86_400_000.0;

fn round_to(x: f64, places: i32) -> f64 {
    let f = 10f64.powi(places);
    (x * f).round() / f
}

impl SrsCard {
    pub fn new(exercise_id: &str, course_id: &str, lesson_id: &str, now: Instant) -> Self {
        Self {
            exercise_id: exercise_id.into(),
            course_id: course_id.into(),
            lesson_id: lesson_id.into(),
            ease: 2.5,
            interval_days: 0.0,
            streak: 0,
            reps: 0,
            lapses: 0,
            due_at: time::iso(now),
            last_reviewed_at: time::iso(now),
            avg_score: 0.0,
        }
    }

    pub fn review(&self, score: f64, now: Instant) -> Self {
        let q = quality(score);
        let passed = q >= 3;
        let (mut interval, mut streak, mut lapses) = (self.interval_days, self.streak, self.lapses);

        // Standard SM-2 ease update; a perfect answer nudges ease up, a poor one down.
        let miss = f64::from(5 - q);
        let ease = (self.ease + (0.1 - miss * (0.08 + miss * 0.02))).max(MIN_EASE);

        if !passed {
            lapses += 1;
            streak = 0;
            // Lapsed cards come back within the same session-ish window, not tomorrow.
            interval = if q == 0 { 0.0 } else { 0.02 };
        } else {
            streak += 1;
            interval = match streak {
                1 => 1.0,
                2 => 3.0,
                _ => round_to(interval * ease, 1).min(365.0),
            };
            if q == 5 && streak > 2 {
                interval = round_to(interval * 1.15, 1).min(365.0);
            }
        }

        let reps = self.reps + 1;
        let due_ms = now.timestamp_millis() + (interval * DAY_MS) as i64;
        Self {
            ease: round_to(ease, 3),
            interval_days: interval,
            streak,
            reps,
            lapses,
            due_at: time::iso(time::from_millis(due_ms)),
            last_reviewed_at: time::iso(now),
            avg_score: round_to((self.avg_score * f64::from(self.reps) + score) / f64::from(reps), 3),
            ..self.clone()
        }
    }

    pub fn is_due(&self, now: Instant) -> bool {
        time::millis(&self.due_at) <= now.timestamp_millis()
    }

    /// Mastery, 0..1, blending recall interval with accuracy.
    pub fn strength(&self, now: Instant) -> f64 {
        if self.reps == 0 {
            return 0.0;
        }
        let interval_score = (self.interval_days / 21.0).min(1.0);
        let decay = if self.is_due(now) { 0.7 } else { 1.0 };
        round_to(((interval_score * 0.6 + self.avg_score * 0.4) * decay).min(1.0), 2)
    }
}

/// Map a 0..1 grade onto SM-2's 0..5 quality scale.
fn quality(score: f64) -> u8 {
    match score {
        s if s >= 0.99 => 5,
        s if s >= 0.85 => 4,
        s if s >= 0.6 => 3,
        s if s >= 0.35 => 2,
        s if s > 0.0 => 1,
        _ => 0,
    }
}

/// Cards worth reviewing now, worst-remembered first, so a short session
/// covers the shakiest material.
pub fn due_cards<'a>(cards: impl IntoIterator<Item = &'a SrsCard>, now: Instant, limit: usize) -> Vec<&'a SrsCard> {
    let now_ms = now.timestamp_millis();
    let weight = |c: &SrsCard| (now_ms - time::millis(&c.due_at)) as f64 * (1.3 - c.avg_score);
    let mut due: Vec<&SrsCard> = cards.into_iter().filter(|c| c.is_due(now)).collect();
    due.sort_by(|a, b| weight(b).total_cmp(&weight(a)));
    due.truncate(limit);
    due
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t0() -> Instant {
        time::parse("2026-01-01T00:00:00.000Z")
    }

    #[test]
    fn ladder_and_lapse() {
        let c = SrsCard::new("e", "c", "l", t0());
        let c1 = c.review(1.0, t0());
        assert_eq!((c1.interval_days, c1.streak, c1.reps), (1.0, 1, 1));
        assert_eq!(c1.ease, 2.6);
        assert_eq!(c1.due_at, "2026-01-02T00:00:00.000Z");
        let c2 = c1.review(1.0, t0());
        assert_eq!(c2.interval_days, 3.0);
        let c3 = c2.review(1.0, t0());
        // 3 * 2.8 = 8.4, then the perfect-answer bonus: 8.4 * 1.15 = 9.66 -> 9.7
        assert_eq!(c3.interval_days, 9.7);
        let lapsed = c3.review(0.2, t0());
        assert_eq!((lapsed.streak, lapsed.lapses, lapsed.interval_days), (0, 1, 0.02));
        assert!(lapsed.ease < c3.ease);
        assert_eq!(lapsed.avg_score, 0.8);
    }

    #[test]
    fn ease_floor() {
        let mut c = SrsCard::new("e", "c", "l", t0());
        for _ in 0..20 {
            c = c.review(0.0, t0());
        }
        assert_eq!(c.ease, MIN_EASE);
    }
}
