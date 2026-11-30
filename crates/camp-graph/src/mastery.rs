//! How evidence becomes mastery.
//!
//! # Model
//!
//! Each concept keeps a Beta posterior over "the learner gets this right",
//! plus a memory interval. It is a Beta-Bernoulli model with exponential
//! forgetting, chosen over BKT and Elo/IRT because:
//!
//! - evidence arrives as *graded* scores (0..1) with very different
//!   reliabilities (a reviewed flashcard vs. a passing remark in chat). A Beta
//!   posterior takes a score `s` with weight `w` as `w·s` successes and
//!   `w·(1−s)` failures, so weights mean "how many exercise answers is this
//!   worth", which is easy to tune and to explain to the learner;
//! - it yields an uncertainty for free (the posterior's standard deviation),
//!   which the tutor uses to tell "weak" from "unknown";
//! - BKT needs per-skill slip/guess/learn parameters we have no data to fit,
//!   and Elo/IRT needs item difficulties we don't have for chat evidence.
//!
//! The prior is Jeffreys, Beta(½, ½): one correct answer gives a mean of 0.75,
//! one wrong answer 0.25.
//!
//! # Forgetting, and agreement with `SrsCard::strength`
//!
//! Memory is modelled by an *interval* `I` (days), the same quantity SM-2
//! schedules. Retention after `t` days is
//!
//! ```text
//! R(t) = max(0.7^(t / I), RETENTION_FLOOR)
//! ```
//!
//! so retention is exactly 0.7 when the review falls due, the same factor
//! `camp_core::SrsCard::strength` applies to an overdue card. Before the due
//! date the graph decays smoothly where the card holds flat; after it, the
//! graph keeps decaying (to a floor) where the card holds at 0.7×. The review
//! date, `last_seen + I`, is therefore the card's `dueAt` whenever the
//! interval came from a card.
//!
//! Reported mastery is `mean · R(now)`. Forgetting also erodes *confidence*:
//! before each new piece of evidence the old pseudo-counts are scaled by
//! `R(gap)`, so the posterior widens and fresh evidence counts for more.
//!
//! The interval follows SM-2's shape but respects spacing: a pass (`s ≥ 0.6`,
//! camp-core's `PASS_THRESHOLD`) after a gap of `g` days sets
//! `I ← max(I·(1 + 0.2·w·s), g·(1 + 1.5·w·s), 1)`. Recalling a perfect answer
//! right at the due date multiplies the interval by 2.5, SM-2's default ease;
//! reviewing early grows it only a little (cramming five times in an
//! afternoon takes one day to about two), and recalling something long
//! overdue grows it more. A miss shrinks the interval by
//! `w·(1−s)` toward SM-2's 0.02-day relearning step. Evidence replayed from
//! an SRS card carries the card's interval and uses it directly.

use camp_core::progress::rules::PASS_THRESHOLD;

pub const PRIOR_ALPHA: f64 = 0.5;
pub const PRIOR_BETA: f64 = 0.5;
/// Retention at the moment a review falls due. Matches `SrsCard::strength`.
pub const DUE_RETENTION: f64 = 0.7;
/// Some of what was learned well stays learned.
pub const RETENTION_FLOOR: f64 = 0.25;
/// SM-2's relearning step, in days.
pub const MIN_INTERVAL_DAYS: f64 = 0.02;
/// SM-2's cap, in days.
pub const MAX_INTERVAL_DAYS: f64 = 365.0;
/// Interval growth per unit of weighted success: one perfect on-time answer ×2.5.
pub const GROWTH: f64 = 1.5;
/// Interval growth from a review before the due date, per unit of weighted success.
pub const EARLY_GROWTH: f64 = 0.2;
/// A concept counts as mastered at or above this (camp-core's lesson pass mark).
pub const MASTERED: f64 = PASS_THRESHOLD;

const DAY_MS: f64 = 86_400_000.0;

/// One observation, as the fold sees it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Observation {
    pub score: f64,
    pub weight: f64,
    pub at_ms: i64,
    /// An SRS card's interval, when the evidence was replayed from one.
    pub interval_hint: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MasteryState {
    pub alpha: f64,
    pub beta: f64,
    pub interval_days: f64,
    pub evidence_count: u32,
    pub last_seen_ms: Option<i64>,
}

impl Default for MasteryState {
    fn default() -> Self {
        Self { alpha: PRIOR_ALPHA, beta: PRIOR_BETA, interval_days: 0.0, evidence_count: 0, last_seen_ms: None }
    }
}

impl MasteryState {
    /// Fold observations, oldest first.
    pub fn fold(observations: impl IntoIterator<Item = Observation>) -> Self {
        let mut s = Self::default();
        for o in observations {
            s.apply(o);
        }
        s
    }

    /// Retention after `days` without practice, given the current interval.
    pub fn retention_after(&self, days: f64) -> f64 {
        if days <= 0.0 {
            return 1.0;
        }
        let interval = self.interval_days.max(MIN_INTERVAL_DAYS);
        DUE_RETENTION.powf(days / interval).max(RETENTION_FLOOR)
    }

    pub fn retention(&self, now_ms: i64) -> f64 {
        match self.last_seen_ms {
            Some(last) => self.retention_after((now_ms - last) as f64 / DAY_MS),
            None => 1.0,
        }
    }

    pub fn apply(&mut self, o: Observation) {
        let score = o.score.clamp(0.0, 1.0);
        let weight = o.weight.max(0.0);
        let gap_days = self.last_seen_ms.map_or(0.0, |last| ((o.at_ms - last) as f64 / DAY_MS).max(0.0));
        if self.last_seen_ms.is_some() {
            let r = self.retention_after(gap_days);
            self.alpha = PRIOR_ALPHA + (self.alpha - PRIOR_ALPHA) * r;
            self.beta = PRIOR_BETA + (self.beta - PRIOR_BETA) * r;
        }
        self.alpha += weight * score;
        self.beta += weight * (1.0 - score);

        self.interval_days = match o.interval_hint {
            Some(hint) => hint,
            None if score >= PASS_THRESHOLD => (self.interval_days * (1.0 + EARLY_GROWTH * weight * score))
                .max(gap_days * (1.0 + GROWTH * weight * score))
                .max(1.0),
            None => self.interval_days * (1.0 - (weight * (1.0 - score)).min(1.0)),
        }
        .clamp(MIN_INTERVAL_DAYS, MAX_INTERVAL_DAYS);

        self.evidence_count += 1;
        self.last_seen_ms = Some(self.last_seen_ms.map_or(o.at_ms, |l| l.max(o.at_ms)));
    }

    /// Posterior mean, ignoring forgetting.
    pub fn mean(&self) -> f64 {
        self.alpha / (self.alpha + self.beta)
    }

    /// Expected chance of a correct answer now. 0 with no evidence.
    pub fn mastery(&self, now_ms: i64) -> f64 {
        if self.evidence_count == 0 {
            return 0.0;
        }
        self.mean() * self.retention(now_ms)
    }

    /// Standard deviation of the posterior after forgetting has eroded it.
    /// 0.5 (the prior's spread is ~0.35; 0.5 marks "never seen") with no evidence.
    pub fn uncertainty(&self, now_ms: i64) -> f64 {
        if self.evidence_count == 0 {
            return 0.5;
        }
        let r = self.retention(now_ms);
        let a = PRIOR_ALPHA + (self.alpha - PRIOR_ALPHA) * r;
        let b = PRIOR_BETA + (self.beta - PRIOR_BETA) * r;
        let n = a + b;
        (a * b / (n * n * (n + 1.0))).sqrt()
    }

    /// When retention falls to [`DUE_RETENTION`].
    pub fn next_review_ms(&self) -> Option<i64> {
        self.last_seen_ms.map(|l| l + (self.interval_days * DAY_MS) as i64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i64 = 86_400_000;

    fn obs(score: f64, weight: f64, day: i64) -> Observation {
        Observation { score, weight, at_ms: day * DAY, interval_hint: None }
    }

    #[test]
    fn one_answer() {
        let right = MasteryState::fold([obs(1.0, 1.0, 0)]);
        assert!((right.mean() - 0.75).abs() < 1e-9);
        assert_eq!(right.interval_days, 1.0);
        let wrong = MasteryState::fold([obs(0.0, 1.0, 0)]);
        assert!((wrong.mean() - 0.25).abs() < 1e-9);
    }

    #[test]
    fn retention_is_due_factor_at_review_date() {
        let s = MasteryState::fold([obs(1.0, 1.0, 0), obs(1.0, 1.0, 1)]);
        let due = s.next_review_ms().unwrap();
        assert!((s.retention(due) - DUE_RETENTION).abs() < 1e-9);
        assert!(s.retention(due + 1000 * DAY) >= RETENTION_FLOOR);
        assert!(s.mastery(due) < s.mastery(s.last_seen_ms.unwrap()));
    }

    #[test]
    fn interval_grows_and_lapses() {
        let s = MasteryState::fold([obs(1.0, 1.0, 0), obs(1.0, 1.0, 1), obs(1.0, 1.0, 4)]);
        // 1 day, then 1 day later ×2.5, then 3 days later ×2.5 of the gap.
        assert!((s.interval_days - 7.5).abs() < 1e-9);
        let crammed = MasteryState::fold((0..5).map(|i| Observation { at_ms: i * 60_000, ..obs(1.0, 1.0, 0) }));
        assert!(crammed.interval_days > 1.0 && crammed.interval_days < 2.5, "{}", crammed.interval_days);
        let lapsed = MasteryState::fold([obs(1.0, 1.0, 0), obs(1.0, 1.0, 1), obs(1.0, 1.0, 4), obs(0.0, 1.0, 10)]);
        assert_eq!(lapsed.interval_days, MIN_INTERVAL_DAYS);
    }

    #[test]
    fn more_evidence_less_uncertainty() {
        let one = MasteryState::fold([obs(1.0, 1.0, 0)]);
        let many = MasteryState::fold((0..10).map(|d| obs(1.0, 1.0, d)));
        let now = 10 * DAY;
        assert!(many.uncertainty(now) < one.uncertainty(now));
        assert!(many.mastery(9 * DAY) > 0.9, "{}", many.mastery(9 * DAY));
        assert!(many.interval_days > 5.0, "daily practice still builds memory: {}", many.interval_days);
    }

    #[test]
    fn forgetting_lets_new_evidence_dominate() {
        // Ten old successes, then a failure a year later: the failure should matter.
        let mut seq: Vec<_> = (0..10).map(|d| obs(1.0, 1.0, d)).collect();
        let fresh = MasteryState::fold(seq.clone());
        seq.push(obs(0.0, 1.0, 400));
        let after = MasteryState::fold(seq);
        assert!(after.mean() < fresh.mean() - 0.2, "{} vs {}", after.mean(), fresh.mean());
    }

    #[test]
    fn hint_sets_interval() {
        let s = MasteryState::fold([Observation { score: 0.9, weight: 3.0, at_ms: 0, interval_hint: Some(9.7) }]);
        assert_eq!(s.interval_days, 9.7);
        assert_eq!(s.next_review_ms(), Some((9.7 * DAY as f64) as i64));
    }
}
