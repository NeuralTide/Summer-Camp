//! Grading, split in two on purpose:
//!
//!  - Everything except `short_answer` grades deterministically and locally,
//!    so the player is instant and works with no model in the loop.
//!  - `short_answer` gets a local key-point heuristic immediately, optionally
//!    upgraded later by a model pass. The heuristic result always comes first
//!    so the UI never blocks on a model.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;

use crate::ids::is_combining_mark;
use crate::schema::{BLANK_MARKER, CategorizedItem, Exercise, ExerciseKind, ExerciseType, Pair};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SelfRating {
    Again,
    Hard,
    Good,
    Easy,
}

/// What the learner submitted. JSON shape matches the TS `Answer` union.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Answer {
    Choice { value: String },
    Choices { values: Vec<String> },
    Boolean { value: bool },
    Blanks { values: Vec<String> },
    Pairs { values: Vec<Pair> },
    Order { values: Vec<String> },
    Categorize { values: Vec<CategorizedItem> },
    Text { value: String },
    SelfRated { value: SelfRating },
    DontKnow,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DetailItem {
    pub label: String,
    pub correct: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GradeResult {
    pub correct: bool,
    /// 0..1. Partial credit drives scheduling even when `correct` is false.
    pub score: f64,
    pub feedback: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub correct_answer: Option<String>,
    /// True when a model pass could still improve this verdict.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub provisional: bool,
    /// Per-item correctness, for exercises the UI marks up in place.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<Vec<DetailItem>>,
}

impl GradeResult {
    fn simple(correct: bool, score: f64, feedback: impl Into<String>, answer: String) -> Self {
        Self { correct, score, feedback: feedback.into(), correct_answer: Some(answer), provisional: false, detail: None }
    }
}

fn quoted_list(items: &[String]) -> String {
    items.iter().map(|i| format!("“{i}”")).collect::<Vec<_>>().join(", ")
}

/// The canonical answer, rendered for the "correct solution" panel.
pub fn correct_answer_for(exercise: &Exercise) -> String {
    match &exercise.kind {
        ExerciseKind::MultipleChoice { answer, .. } => answer.clone(),
        ExerciseKind::MultiSelect { answers, .. } => answers.join(", "),
        ExerciseKind::TrueFalse { answer } => if *answer { "True" } else { "False" }.into(),
        ExerciseKind::FillBlank { blanks, .. } => canonical_blanks(blanks.iter().map(|b| &b.accepted)),
        ExerciseKind::MatchPairs { pairs } => pairs_text(pairs),
        ExerciseKind::OrderSequence { items } => order_text(items),
        ExerciseKind::Categorize { items, .. } => categorize_text(items),
        ExerciseKind::ShortAnswer { exemplar, .. } => exemplar.clone(),
        ExerciseKind::Flashcard { back } => back.clone(),
    }
}

fn canonical_blanks<'a>(accepted: impl Iterator<Item = &'a Vec<String>>) -> String {
    accepted.map(|a| a.first().cloned().unwrap_or_default()).collect::<Vec<_>>().join(" / ")
}
fn pairs_text(pairs: &[Pair]) -> String {
    pairs.iter().map(|p| format!("{} → {}", p.left, p.right)).collect::<Vec<_>>().join("; ")
}
fn order_text(items: &[String]) -> String {
    items.iter().enumerate().map(|(i, s)| format!("{}. {s}", i + 1)).collect::<Vec<_>>().join("  ")
}
fn categorize_text(items: &[CategorizedItem]) -> String {
    items.iter().map(|i| format!("{} → {}", i.text, i.category)).collect::<Vec<_>>().join("; ")
}

/// Normalise free text for comparison: case, accents, punctuation, whitespace.
pub fn normalize_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for c in input.nfkd().filter(|c| !is_combining_mark(*c)).flat_map(char::to_lowercase) {
        let c = match c {
            '‘' | '’' => '\'',
            '“' | '”' => '"',
            c => c,
        };
        if ".,;:!?()[]{}\"'".contains(c) {
            continue;
        }
        out.push(c);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a == b {
        return 0;
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut curr = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            curr[j] = (prev[j] + 1).min(curr[j - 1] + 1).min(prev[j - 1] + cost);
        }
        prev = curr;
    }
    prev[b.len()]
}

/// Accept near-misses on typed answers: a one-character typo in a long word
/// passes, but short words must be exact or "cat"/"cap" would both pass.
pub fn is_typo_match(given: &str, expected: &str) -> bool {
    let g = normalize_text(given);
    let e = normalize_text(expected);
    if g == e {
        return true;
    }
    let len = e.chars().count();
    if len < 5 {
        return false;
    }
    let tolerance = if len >= 10 { 2 } else { 1 };
    edit_distance(&g, &e) <= tolerance
}

/// (hit, exact)
fn matches_any(given: &str, accepted: &[String]) -> (bool, bool) {
    let g = normalize_text(given);
    if accepted.iter().any(|c| normalize_text(c) == g) {
        return (true, true);
    }
    (accepted.iter().any(|c| is_typo_match(given, c)), false)
}

const STOP_WORDS: &[&str] = &[
    "the", "a", "an", "of", "to", "in", "is", "are", "and", "or", "that", "this", "it", "as", "by", "for", "with",
    "on", "at", "be", "can", "will", "its", "from", "when",
];

fn significant_words(s: &str) -> HashSet<String> {
    normalize_text(s)
        .split(' ')
        .filter(|w| w.chars().count() > 2 && !STOP_WORDS.contains(w))
        .map(str::to_string)
        .collect()
}

fn prefix(s: &str, n: usize) -> &str {
    s.char_indices().nth(n).map_or(s, |(i, _)| &s[..i])
}

/// Overlap of significant words: a cheap key-point coverage signal.
fn keyword_coverage(answer: &str, key_point: &str) -> f64 {
    let target = significant_words(key_point);
    if target.is_empty() {
        return 1.0;
    }
    let given = significant_words(answer);
    let hits = target
        .iter()
        .filter(|word| {
            given.contains(*word)
                // Credit stem-ish matches: "magnetization" covers "magnetize".
                || given.iter().any(|g| {
                    g.chars().count() > 4 && (g.starts_with(prefix(word, 5)) || word.starts_with(prefix(g, 5)))
                })
        })
        .count();
    hits as f64 / target.len() as f64
}

pub fn grade_exercise(exercise: &Exercise, answer: &Answer) -> GradeResult {
    if matches!(answer, Answer::DontKnow) {
        return GradeResult::simple(false, 0.0, "You marked this as a knowledge gap.", correct_answer_for(exercise));
    }
    let expected_kind = answer_kind_for(exercise.exercise_type());
    match (&exercise.kind, answer) {
        (ExerciseKind::MultipleChoice { answer: right, .. }, Answer::Choice { value }) => {
            let ok = value == right;
            GradeResult::simple(ok, f64::from(u8::from(ok)), if ok { "Correct!" } else { "Not quite." }, right.clone())
        }

        (ExerciseKind::MultiSelect { choices, answers }, Answer::Choices { values }) => {
            let expected: HashSet<&String> = answers.iter().collect();
            let given: HashSet<&String> = values.iter().collect();
            let hits = given.iter().filter(|v| expected.contains(*v)).count();
            let misses = expected.iter().filter(|v| !given.contains(*v)).count();
            let extras = given.iter().filter(|v| !expected.contains(*v)).count();
            let ok = misses == 0 && extras == 0;
            // Partial credit: reward hits, penalise false positives.
            let score = if ok { 1.0 } else { ((hits as f64 - extras as f64) / expected.len() as f64).max(0.0) };
            let feedback = match (ok, extras > 0, misses > 0) {
                (true, _, _) => "Correct!",
                (_, true, true) => "Some selections are wrong and you missed some.",
                (_, true, false) => "You selected something that doesn't belong.",
                _ => "You missed one.",
            };
            GradeResult {
                detail: Some(choices.iter().map(|c| DetailItem { label: c.clone(), correct: expected.contains(c) }).collect()),
                ..GradeResult::simple(ok, score, feedback, quoted_list(answers))
            }
        }

        (ExerciseKind::TrueFalse { answer: right }, Answer::Boolean { value }) => {
            let ok = value == right;
            let text = if *right { "True" } else { "False" };
            GradeResult::simple(ok, f64::from(u8::from(ok)), if ok { "Correct!" } else { "Not quite." }, text.into())
        }

        (ExerciseKind::FillBlank { blanks, .. }, Answer::Blanks { values }) => {
            let mut hits = 0;
            let mut any_typo = false;
            let mut detail = Vec::with_capacity(blanks.len());
            for (i, blank) in blanks.iter().enumerate() {
                let given = values.get(i).map(String::as_str).unwrap_or("");
                let (hit, exact) = matches_any(given, &blank.accepted);
                if hit {
                    hits += 1;
                    any_typo |= !exact;
                }
                detail.push(DetailItem { label: blank.accepted.first().cloned().unwrap_or_default(), correct: hit });
            }
            let ok = hits == blanks.len();
            let feedback = match (ok, any_typo) {
                (true, true) => "Correct — watch the spelling.",
                (true, false) => "Correct!",
                _ => "Not quite.",
            };
            let answer = canonical_blanks(blanks.iter().map(|b| &b.accepted));
            GradeResult { detail: Some(detail), ..GradeResult::simple(ok, hits as f64 / blanks.len() as f64, feedback, answer) }
        }

        (ExerciseKind::MatchPairs { pairs }, Answer::Pairs { values }) => {
            let expected: HashMap<&str, &str> = pairs.iter().map(|p| (p.left.as_str(), p.right.as_str())).collect();
            let detail: Vec<DetailItem> = values
                .iter()
                .map(|g| DetailItem {
                    label: format!("{} → {}", g.left, g.right),
                    correct: expected.get(g.left.as_str()) == Some(&g.right.as_str()),
                })
                .collect();
            let hits = detail.iter().filter(|d| d.correct).count();
            let ok = hits == pairs.len();
            let feedback = if ok { "All matched!".into() } else { format!("{hits} of {} matched.", pairs.len()) };
            GradeResult {
                detail: Some(detail),
                ..GradeResult::simple(ok, hits as f64 / pairs.len() as f64, feedback, pairs_text(pairs))
            }
        }

        (ExerciseKind::OrderSequence { items }, Answer::Order { values }) => {
            let in_place = items.iter().enumerate().filter(|(i, item)| values.get(*i) == Some(*item)).count();
            let ok = in_place == items.len();
            let feedback =
                if ok { "Perfect order!".into() } else { format!("{in_place} of {} in the right place.", items.len()) };
            let detail = values
                .iter()
                .enumerate()
                .map(|(i, v)| DetailItem { label: v.clone(), correct: items.get(i) == Some(v) })
                .collect();
            GradeResult {
                detail: Some(detail),
                ..GradeResult::simple(ok, in_place as f64 / items.len() as f64, feedback, order_text(items))
            }
        }

        (ExerciseKind::Categorize { items, .. }, Answer::Categorize { values }) => {
            let expected: HashMap<&str, &str> = items.iter().map(|i| (i.text.as_str(), i.category.as_str())).collect();
            let detail: Vec<DetailItem> = values
                .iter()
                .map(|g| DetailItem {
                    label: g.text.clone(),
                    correct: expected.get(g.text.as_str()) == Some(&g.category.as_str()),
                })
                .collect();
            let hits = detail.iter().filter(|d| d.correct).count();
            let ok = hits == items.len();
            let feedback = if ok {
                "All sorted correctly!".into()
            } else {
                format!("{hits} of {} in the right bucket.", items.len())
            };
            GradeResult {
                detail: Some(detail),
                ..GradeResult::simple(ok, hits as f64 / items.len() as f64, feedback, categorize_text(items))
            }
        }

        (ExerciseKind::ShortAnswer { key_points, exemplar, min_words }, Answer::Text { value }) => {
            let text = value.trim();
            if (text.split_whitespace().count() as u32) < *min_words {
                return GradeResult::simple(
                    false,
                    0.0,
                    format!("Give it a bit more — aim for at least {min_words} words."),
                    exemplar.clone(),
                );
            }
            let coverages: Vec<f64> = key_points.iter().map(|kp| keyword_coverage(text, kp)).collect();
            let covered = coverages.iter().filter(|c| **c >= 0.5).count();
            let score = coverages.iter().sum::<f64>() / coverages.len() as f64;
            let ok = covered == key_points.len() || score >= 0.75;
            // The heuristic only sees vocabulary overlap, so never state a hard verdict.
            let feedback = if ok {
                "Looks right — checking the details…".into()
            } else {
                format!("Covered {covered} of {} key ideas — checking…", key_points.len())
            };
            GradeResult {
                provisional: true,
                detail: Some(
                    key_points
                        .iter()
                        .zip(&coverages)
                        .map(|(kp, c)| DetailItem { label: kp.clone(), correct: *c >= 0.5 })
                        .collect(),
                ),
                ..GradeResult::simple(ok, score, feedback, exemplar.clone())
            }
        }

        (ExerciseKind::Flashcard { back }, Answer::SelfRated { value }) => {
            let score = match value {
                SelfRating::Again => 0.0,
                SelfRating::Hard => 0.5,
                SelfRating::Good => 0.85,
                SelfRating::Easy => 1.0,
            };
            let ok = score >= 0.5;
            GradeResult::simple(ok, score, if ok { "Nice." } else { "We'll bring this one back soon." }, back.clone())
        }

        _ => GradeResult {
            correct: false,
            score: 0.0,
            feedback: format!("Internal error: expected an answer of kind \"{expected_kind}\"."),
            correct_answer: None,
            provisional: false,
            detail: None,
        },
    }
}

/// Which `Answer` kind the player must submit for a given exercise type.
pub fn answer_kind_for(t: ExerciseType) -> &'static str {
    match t {
        ExerciseType::MultipleChoice => "choice",
        ExerciseType::MultiSelect => "choices",
        ExerciseType::TrueFalse => "boolean",
        ExerciseType::FillBlank => "blanks",
        ExerciseType::MatchPairs => "pairs",
        ExerciseType::OrderSequence => "order",
        ExerciseType::Categorize => "categorize",
        ExerciseType::ShortAnswer => "text",
        ExerciseType::Flashcard => "selfRated",
    }
}

/// Split a fill-blank prompt into the literal segments around each blank.
pub fn split_blanks(prompt: &str) -> Vec<&str> {
    prompt.split(BLANK_MARKER).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ex(json: serde_json::Value) -> Exercise {
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn normalize() {
        assert_eq!(normalize_text("  Café,  “Olé”!  "), "cafe ole");
    }

    #[test]
    fn typos() {
        assert!(is_typo_match("magnetism", "magnetism"));
        assert!(!is_typo_match("cap", "cat"));
        assert!(is_typo_match("photosynthesys", "photosynthesis"));
    }

    #[test]
    fn multi_select_partial() {
        let e = ex(serde_json::json!({"type":"multi_select","prompt":"p","choices":["a","b","c","d"],"answers":["a","b"]}));
        let r = grade_exercise(&e, &Answer::Choices { values: vec!["a".into(), "c".into()] });
        assert!(!r.correct);
        assert_eq!(r.score, 0.0);
        assert_eq!(r.feedback, "Some selections are wrong and you missed some.");
        let r = grade_exercise(&e, &Answer::Choices { values: vec!["a".into()] });
        assert_eq!((r.score, r.feedback.as_str()), (0.5, "You missed one."));
    }

    #[test]
    fn fill_blank_typo() {
        let e = ex(serde_json::json!({"type":"fill_blank","prompt":"Plants use ___.","blanks":[{"accepted":["photosynthesis"]}]}));
        let r = grade_exercise(&e, &Answer::Blanks { values: vec!["photosynthesys".into()] });
        assert!(r.correct);
        assert_eq!(r.feedback, "Correct — watch the spelling.");
    }

    #[test]
    fn short_answer_stems() {
        let e = ex(serde_json::json!({"type":"short_answer","prompt":"p","keyPoints":["magnetize the fluid"],"exemplar":"x","minWords":2}));
        let r = grade_exercise(&e, &Answer::Text { value: "the magnetization of fluid".into() });
        assert!(r.correct && r.provisional);
    }

    #[test]
    fn wrong_kind() {
        let e = ex(serde_json::json!({"type":"true_false","prompt":"p","answer":true}));
        let r = grade_exercise(&e, &Answer::Choice { value: "x".into() });
        assert_eq!(r.feedback, "Internal error: expected an answer of kind \"boolean\".");
    }
}
