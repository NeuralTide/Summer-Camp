//! XP, hearts, streaks, crowns and the derived course map.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

use crate::schema::{Course, LessonKind};
use crate::srs::SrsCard;
use crate::time::{self, Instant};

/// Gamification constants, kept together so the feel of the app is tunable in one place.
pub mod rules {
    pub const MAX_HEARTS: u32 = 5;
    /// One heart back every 25 minutes.
    pub const HEART_REGEN_MS: i64 = 25 * 60 * 1000;
    pub const XP_PER_CORRECT: u32 = 10;
    pub const XP_LESSON_COMPLETE: u32 = 20;
    pub const XP_PERFECT_BONUS: u32 = 15;
    pub const XP_PER_REVIEW: u32 = 5;
    pub const DEFAULT_DAILY_GOAL: u32 = 50;
    /// Crowns per lesson: 0 new, 1 learned, 2 practised, 3 mastered.
    pub const MAX_CROWNS: u32 = 3;
    /// A lesson must be answered at least this well to count as complete.
    pub const PASS_THRESHOLD: f64 = 0.6;
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LessonProgress {
    pub lesson_id: String,
    pub course_id: String,
    pub completions: u32,
    pub crowns: u32,
    pub best_score: f64,
    pub last_score: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_completed_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StreakState {
    pub current: u32,
    pub longest: u32,
    /// Local calendar day, `YYYY-MM-DD`.
    pub last_study_day: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseActivity {
    pub started_at: String,
    pub last_studied_at: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Progress {
    pub xp: u32,
    pub hearts: u32,
    pub hearts_updated_at: String,
    pub streak: StreakState,
    pub daily_goal_xp: u32,
    /// XP earned per local calendar day, for the streak calendar.
    pub daily_xp: BTreeMap<String, u32>,
    pub lessons: BTreeMap<String, LessonProgress>,
    pub cards: BTreeMap<String, SrsCard>,
    pub courses: BTreeMap<String, CourseActivity>,
}

impl Default for Progress {
    fn default() -> Self {
        Self::empty(time::now())
    }
}

fn days_between(a: &str, b: &str) -> Option<i64> {
    let a = NaiveDate::parse_from_str(a, "%Y-%m-%d").ok()?;
    let b = NaiveDate::parse_from_str(b, "%Y-%m-%d").ok()?;
    Some((b - a).num_days())
}

impl Progress {
    pub fn empty(now: Instant) -> Self {
        Self {
            xp: 0,
            hearts: rules::MAX_HEARTS,
            hearts_updated_at: time::iso(now),
            streak: StreakState::default(),
            daily_goal_xp: rules::DEFAULT_DAILY_GOAL,
            daily_xp: BTreeMap::new(),
            lessons: BTreeMap::new(),
            cards: BTreeMap::new(),
            courses: BTreeMap::new(),
        }
    }

    /// Hearts regenerate on wall-clock time, so they refill correctly across
    /// restarts. Call before reading `hearts`.
    pub fn settle_hearts(&self, now: Instant) -> Self {
        if self.hearts >= rules::MAX_HEARTS {
            return Self { hearts_updated_at: time::iso(now), ..self.clone() };
        }
        let since = time::millis(&self.hearts_updated_at);
        let regained = (now.timestamp_millis() - since).div_euclid(rules::HEART_REGEN_MS);
        if regained <= 0 {
            return self.clone();
        }
        let hearts = (self.hearts + regained as u32).min(rules::MAX_HEARTS);
        // Keep the remainder so partial progress toward the next heart isn't lost.
        let consumed = i64::from(hearts - self.hearts) * rules::HEART_REGEN_MS;
        Self { hearts, hearts_updated_at: time::iso(time::from_millis(since + consumed)), ..self.clone() }
    }

    /// Milliseconds until the next heart, or `None` when full.
    pub fn ms_to_next_heart(&self, now: Instant) -> Option<i64> {
        if self.hearts >= rules::MAX_HEARTS {
            return None;
        }
        let elapsed = now.timestamp_millis() - time::millis(&self.hearts_updated_at);
        Some((rules::HEART_REGEN_MS - elapsed.rem_euclid(rules::HEART_REGEN_MS)).max(0))
    }

    pub fn award_xp(&mut self, amount: u32, now: Instant) {
        if amount == 0 {
            return;
        }
        *self.daily_xp.entry(time::day_key(now)).or_default() += amount;
        self.xp += amount;
    }

    /// Advance the streak for today. Idempotent within a day; a gap of more
    /// than one day resets to 1, since today's session is day one of the new streak.
    pub fn touch_streak(&mut self, now: Instant) {
        let today = time::day_key(now);
        if self.streak.last_study_day.as_deref() == Some(today.as_str()) {
            return;
        }
        let gap = self.streak.last_study_day.as_deref().and_then(|last| days_between(last, &today));
        let current = if gap == Some(1) { self.streak.current + 1 } else { 1 };
        self.streak = StreakState { current, longest: self.streak.longest.max(current), last_study_day: Some(today) };
    }

    /// A streak survives until the end of the day *after* the last study day.
    pub fn streak_is_alive(&self, now: Instant) -> bool {
        self.streak
            .last_study_day
            .as_deref()
            .and_then(|last| days_between(last, &time::day_key(now)))
            .is_some_and(|d| d <= 1)
    }

    pub fn lose_heart(&self, now: Instant) -> Self {
        let settled = self.settle_hearts(now);
        if settled.hearts == 0 {
            return settled;
        }
        let was_full = settled.hearts == rules::MAX_HEARTS;
        Self {
            hearts: settled.hearts - 1,
            // Start the regen clock from the moment the heart was lost.
            hearts_updated_at: if was_full { time::iso(now) } else { settled.hearts_updated_at.clone() },
            ..settled
        }
    }

    pub fn refill_hearts(&mut self, now: Instant) {
        self.hearts = rules::MAX_HEARTS;
        self.hearts_updated_at = time::iso(now);
    }

    /// Record a finished lesson. Returns `(xp_awarded, crown_earned)`.
    pub fn complete_lesson(&mut self, course_id: &str, lesson_id: &str, outcome: LessonOutcome, now: Instant) -> (u32, bool) {
        let passed = outcome.score >= rules::PASS_THRESHOLD;
        let existing = self.lessons.get(lesson_id);
        let prev_crowns = existing.map_or(0, |l| l.crowns);
        // A crown per pass, capped: repeating a mastered lesson still pays XP but no crown.
        let crown_earned = passed && prev_crowns < rules::MAX_CROWNS;

        let record = LessonProgress {
            lesson_id: lesson_id.into(),
            course_id: course_id.into(),
            completions: existing.map_or(0, |l| l.completions) + u32::from(passed),
            crowns: prev_crowns + u32::from(crown_earned),
            best_score: existing.map_or(0.0, |l| l.best_score).max(outcome.score),
            last_score: outcome.score,
            last_completed_at: if passed { Some(time::iso(now)) } else { existing.and_then(|l| l.last_completed_at.clone()) },
        };
        self.lessons.insert(lesson_id.into(), record);

        let started_at = self.courses.get(course_id).map_or_else(|| time::iso(now), |c| c.started_at.clone());
        self.courses.insert(course_id.into(), CourseActivity { started_at, last_studied_at: time::iso(now) });

        let mut xp = outcome.correct_count * rules::XP_PER_CORRECT;
        if passed {
            xp += rules::XP_LESSON_COMPLETE;
        }
        if outcome.perfect {
            xp += rules::XP_PERFECT_BONUS;
        }
        self.award_xp(xp, now);
        self.touch_streak(now);
        (xp, crown_earned)
    }

    /// Remove every record belonging to a deleted course.
    pub fn forget_course(&mut self, course: &Course) {
        let lesson_ids: HashSet<&str> = course.units.iter().flat_map(|u| &u.lessons).map(|l| l.id.as_str()).collect();
        self.lessons.retain(|k, _| !lesson_ids.contains(k.as_str()));
        self.cards.retain(|_, c| c.course_id != course.id);
        self.courses.remove(&course.id);
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LessonOutcome {
    pub score: f64,
    pub correct_count: u32,
    pub perfect: bool,
}

/* ------------------------------------------------------------------ */
/* Derived views                                                       */
/* ------------------------------------------------------------------ */

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeState {
    Locked,
    Available,
    InProgress,
    Complete,
    Mastered,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LessonNode {
    pub lesson_id: String,
    pub unit_id: String,
    pub title: String,
    pub kind: LessonKind,
    pub authored: bool,
    pub exercise_count: usize,
    pub state: NodeState,
    pub crowns: u32,
    pub best_score: f64,
    pub unit_index: usize,
    pub lesson_index: usize,
    pub global_index: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseProgressView {
    pub course_id: String,
    pub nodes: Vec<LessonNode>,
    pub units_complete: usize,
    pub lessons_complete: usize,
    pub lessons_total: usize,
    pub crowns_earned: u32,
    pub crowns_possible: u32,
    pub percent: u32,
    /// The lesson "Continue" opens.
    pub next_lesson_id: Option<String>,
    pub due_count: usize,
}

/// Lessons unlock strictly in order, gated on the previous written lesson
/// being passed. Unwritten stubs are locked but do not gate what follows them,
/// or one hole would close the rest of a partially built course.
pub fn course_progress(course: &Course, progress: &Progress, now: Instant) -> CourseProgressView {
    let mut nodes = Vec::with_capacity(course.total_lessons());
    let mut previous_passed = true;
    let mut next_lesson_id = None;

    for entry in course.lesson_sequence() {
        let lp = progress.lessons.get(&entry.lesson.id);
        let completions = lp.map_or(0, |l| l.completions);
        let crowns = lp.map_or(0, |l| l.crowns);

        let state = if !entry.lesson.authored || !previous_passed {
            NodeState::Locked
        } else if crowns >= rules::MAX_CROWNS {
            NodeState::Mastered
        } else if completions > 0 {
            NodeState::Complete
        } else {
            NodeState::Available
        };

        if !matches!(state, NodeState::Locked | NodeState::Mastered) && next_lesson_id.is_none() && completions == 0 {
            next_lesson_id = Some(entry.lesson.id.clone());
        }

        nodes.push(LessonNode {
            lesson_id: entry.lesson.id.clone(),
            unit_id: entry.unit.id.clone(),
            title: entry.lesson.title.clone(),
            kind: entry.lesson.kind,
            authored: entry.lesson.authored,
            exercise_count: entry.lesson.exercises.len(),
            state,
            crowns,
            best_score: lp.map_or(0.0, |l| l.best_score),
            unit_index: entry.unit_index,
            lesson_index: entry.lesson_index,
            global_index: entry.global_index,
        });

        if entry.lesson.authored {
            previous_passed = completions > 0;
        }
    }

    // Everything done once? Point "Continue" at the least-mastered lesson instead.
    if next_lesson_id.is_none() {
        next_lesson_id = nodes
            .iter()
            .filter(|n| n.state != NodeState::Locked)
            .min_by(|a, b| a.crowns.cmp(&b.crowns).then(a.best_score.total_cmp(&b.best_score)))
            .map(|n| n.lesson_id.clone());
    }

    let lessons_complete = nodes.iter().filter(|n| matches!(n.state, NodeState::Complete | NodeState::Mastered)).count();
    let crowns_earned = nodes.iter().map(|n| n.crowns).sum();
    let crowns_possible = nodes.len() as u32 * rules::MAX_CROWNS;
    let units_complete = course
        .units
        .iter()
        .filter(|u| u.lessons.iter().all(|l| progress.lessons.get(&l.id).is_some_and(|p| p.completions > 0)))
        .count();
    let due_count = progress.cards.values().filter(|c| c.course_id == course.id && c.is_due(now)).count();

    CourseProgressView {
        course_id: course.id.clone(),
        lessons_total: nodes.len(),
        nodes,
        units_complete,
        lessons_complete,
        crowns_earned,
        crowns_possible,
        percent: if crowns_possible == 0 { 0 } else { (f64::from(crowns_earned) / f64::from(crowns_possible) * 100.0).round() as u32 },
        next_lesson_id,
        due_count,
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WeakArea {
    pub tag: String,
    pub strength: f64,
    pub card_count: usize,
    pub lesson_ids: Vec<String>,
}

/// Concept tags the learner is shakiest on, for targeted practice.
pub fn weak_areas(course: &Course, progress: &Progress, now: Instant, limit: usize) -> Vec<WeakArea> {
    // Insertion order is kept so ties sort the same way every time.
    let mut order: Vec<String> = Vec::new();
    let mut by_tag: HashMap<String, (f64, usize, Vec<String>)> = HashMap::new();
    for unit in &course.units {
        for lesson in &unit.lessons {
            for exercise in &lesson.exercises {
                let Some(card) = progress.cards.get(exercise.id()) else { continue };
                let strength = card.strength(now);
                let fallback = [lesson.title.clone()];
                let tags = if exercise.base.tags.is_empty() { &fallback[..] } else { &exercise.base.tags[..] };
                for tag in tags {
                    let entry = by_tag.entry(tag.clone()).or_insert_with(|| {
                        order.push(tag.clone());
                        (0.0, 0, Vec::new())
                    });
                    entry.0 += strength;
                    entry.1 += 1;
                    if !entry.2.contains(&lesson.id) {
                        entry.2.push(lesson.id.clone());
                    }
                }
            }
        }
    }
    let mut out: Vec<WeakArea> = order
        .into_iter()
        .map(|tag| {
            let (total, count, lesson_ids) = by_tag.remove(&tag).unwrap_or_default();
            WeakArea { tag, strength: (total / count as f64 * 100.0).round() / 100.0, card_count: count, lesson_ids }
        })
        .collect();
    out.sort_by(|a, b| a.strength.total_cmp(&b.strength));
    out.truncate(limit);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> Instant {
        time::parse(s)
    }

    #[test]
    fn hearts_regen_keeps_remainder() {
        let mut p = Progress::empty(at("2026-01-01T00:00:00.000Z"));
        p = p.lose_heart(at("2026-01-01T00:00:00.000Z"));
        p = p.lose_heart(at("2026-01-01T00:00:00.000Z"));
        assert_eq!(p.hearts, 3);
        let s = p.settle_hearts(at("2026-01-01T00:30:00.000Z"));
        assert_eq!(s.hearts, 4);
        assert_eq!(s.hearts_updated_at, "2026-01-01T00:25:00.000Z");
        assert_eq!(s.ms_to_next_heart(at("2026-01-01T00:30:00.000Z")), Some(20 * 60 * 1000));
    }

    #[test]
    fn crowns_cap_and_xp() {
        let mut p = Progress::empty(time::now());
        let good = LessonOutcome { score: 1.0, correct_count: 4, perfect: true };
        for _ in 0..4 {
            p.complete_lesson("c", "l", good, time::now());
        }
        assert_eq!(p.lessons["l"].crowns, 3);
        assert_eq!(p.lessons["l"].completions, 4);
        let (xp, crown) = p.complete_lesson("c", "l", LessonOutcome { score: 0.5, correct_count: 2, perfect: false }, time::now());
        assert_eq!((xp, crown), (20, false));
        assert_eq!(p.streak.current, 1);
    }
}
