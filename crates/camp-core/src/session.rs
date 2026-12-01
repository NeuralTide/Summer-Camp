//! Sessions: the exercises a learner plays, in the form the player gets them.
//!
//! A session hands the client *playable* exercises: correct answers stripped and
//! option order shuffled. Two reasons, and the second is the important one:
//!
//!  1. The answer key never reaches the player.
//!  2. Authoring models have a strong positional bias — the correct option lands
//!     first far more often than chance. Shuffling on our side erases that tell.
//!
//! JSON shapes match the TS `Session` / `PlayableExercise` exactly.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::progress::Progress;
use crate::schema::{CodeBlock, Course, Exercise, ExerciseKind};
use crate::srs::{SrsCard, due_cards};
use crate::time::Instant;

/// The type-specific half of a playable exercise, tagged by `type`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum PlayableKind {
    MultipleChoice {
        choices: Vec<String>,
    },
    MultiSelect {
        choices: Vec<String>,
    },
    TrueFalse,
    FillBlank {
        blank_count: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        word_bank: Option<Vec<String>>,
    },
    MatchPairs {
        lefts: Vec<String>,
        rights: Vec<String>,
    },
    OrderSequence {
        items: Vec<String>,
    },
    Categorize {
        categories: Vec<String>,
        items: Vec<String>,
    },
    ShortAnswer {
        min_words: u32,
    },
    Flashcard {
        back: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayableExercise {
    pub id: String,
    pub prompt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<CodeBlock>,
    pub difficulty: u8,
    #[serde(flatten)]
    pub kind: PlayableKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionKind {
    Lesson,
    Practice,
    Quiz,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Session {
    pub id: String,
    pub kind: SessionKind,
    pub course_id: String,
    pub course_title: String,
    pub course_color: String,
    /// Always serialised (as `null` for practice and quizzes), like the TS app.
    pub lesson_id: Option<String>,
    pub lesson_title: String,
    pub notes: String,
    pub exercises: Vec<PlayableExercise>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QuizMode {
    #[default]
    Standard,
    Adaptive,
}

/// Mulberry32 seeded by a string hash — small, fast, and deterministic so a
/// session re-fetch is stable.
///
/// Bit-exact with the TS `seededRandom`: the seed is hashed over UTF-16 code
/// units (JS `charCodeAt`), with `Math.imul`'s wrapping 32-bit arithmetic.
#[derive(Debug, Clone)]
pub struct SeededRandom {
    a: u32,
}

impl SeededRandom {
    pub fn new(seed: &str) -> Self {
        let units: Vec<u16> = seed.encode_utf16().collect();
        let mut h: u32 = 1_779_033_703 ^ units.len() as u32;
        for unit in units {
            h = (h ^ unit as u32).wrapping_mul(3_432_918_353);
            h = h.rotate_left(13);
        }
        Self { a: h }
    }

    /// Next value in `[0, 1)`.
    pub fn next_f64(&mut self) -> f64 {
        self.a = self.a.wrapping_add(0x6d2b_79f5);
        let a = self.a;
        let mut t = (a ^ (a >> 15)).wrapping_mul(1 | a);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        (t ^ (t >> 14)) as f64 / 4_294_967_296.0
    }
}

/// Fisher–Yates, consuming the generator exactly as the TS `shuffle` does.
pub fn shuffle<T: Clone>(items: &[T], rng: &mut SeededRandom) -> Vec<T> {
    let mut out = items.to_vec();
    for i in (1..out.len()).rev() {
        let j = (rng.next_f64() * (i + 1) as f64).floor() as usize;
        out.swap(i, j);
    }
    out
}

pub fn to_playable(exercise: &Exercise, rng: &mut SeededRandom) -> PlayableExercise {
    let kind = match &exercise.kind {
        ExerciseKind::MultipleChoice { choices, .. } => PlayableKind::MultipleChoice {
            choices: shuffle(choices, rng),
        },
        ExerciseKind::MultiSelect { choices, .. } => PlayableKind::MultiSelect {
            choices: shuffle(choices, rng),
        },
        ExerciseKind::TrueFalse { .. } => PlayableKind::TrueFalse,
        ExerciseKind::FillBlank { blanks, word_bank } => PlayableKind::FillBlank {
            blank_count: blanks.len(),
            word_bank: word_bank.as_ref().map(|bank| shuffle(bank, rng)),
        },
        ExerciseKind::MatchPairs { pairs } => {
            let lefts: Vec<String> = pairs.iter().map(|p| p.left.clone()).collect();
            let rights: Vec<String> = pairs.iter().map(|p| p.right.clone()).collect();
            let lefts = shuffle(&lefts, rng);
            let rights = shuffle(&rights, rng);
            PlayableKind::MatchPairs { lefts, rights }
        }
        ExerciseKind::OrderSequence { items } => PlayableKind::OrderSequence {
            items: shuffle(items, rng),
        },
        ExerciseKind::Categorize { categories, items } => {
            let categories = shuffle(categories, rng);
            let texts: Vec<String> = items.iter().map(|i| i.text.clone()).collect();
            PlayableKind::Categorize {
                categories,
                items: shuffle(&texts, rng),
            }
        }
        ExerciseKind::ShortAnswer { min_words, .. } => PlayableKind::ShortAnswer {
            min_words: *min_words,
        },
        ExerciseKind::Flashcard { back } => PlayableKind::Flashcard { back: back.clone() },
    };
    PlayableExercise {
        id: exercise.base.id.clone(),
        prompt: exercise.base.prompt.clone(),
        hint: exercise.base.hint.clone().filter(|h| !h.is_empty()),
        code: exercise.base.code.clone(),
        difficulty: exercise.base.difficulty,
        kind,
    }
}

pub fn build_lesson_session(course: &Course, lesson_id: &str, session_id: &str) -> Option<Session> {
    let (_, lesson) = course.find_lesson(lesson_id)?;
    if !lesson.authored {
        return None;
    }
    let mut rng = SeededRandom::new(session_id);
    Some(Session {
        id: session_id.into(),
        kind: SessionKind::Lesson,
        course_id: course.id.clone(),
        course_title: course.title.clone(),
        course_color: course.color.clone(),
        lesson_id: Some(lesson_id.into()),
        lesson_title: lesson.title.clone(),
        notes: lesson.notes.clone(),
        // Author order is pedagogical (easy → hard), so it is preserved; only options shuffle.
        exercises: lesson
            .exercises
            .iter()
            .map(|ex| to_playable(ex, &mut rng))
            .collect(),
    })
}

#[derive(Debug, Clone, Default)]
pub struct PracticeOptions {
    /// Defaults to 12.
    pub limit: Option<usize>,
    pub lesson_ids: Option<Vec<String>>,
    pub now: Option<Instant>,
}

/// Authored exercises of a course, first occurrence order, deduplicated by id
/// (a later duplicate replaces the value but keeps the slot, like a JS `Map`).
fn authored_exercises<'a>(course: &'a Course, wanted: Option<&[String]>) -> Vec<&'a Exercise> {
    let mut order: Vec<&Exercise> = Vec::new();
    let mut index: HashMap<&str, usize> = HashMap::new();
    for unit in &course.units {
        for lesson in &unit.lessons {
            if !lesson.authored || wanted.is_some_and(|w| !w.contains(&lesson.id)) {
                continue;
            }
            for ex in &lesson.exercises {
                match index.get(ex.id()) {
                    Some(&i) => order[i] = ex,
                    None => {
                        index.insert(ex.id(), order.len());
                        order.push(ex);
                    }
                }
            }
        }
    }
    order
}

/// Practice pulls whatever is due across the course, hardest-forgotten first, and
/// falls back to a spread of already-seen material when nothing is strictly due —
/// "Practice" should never open to an empty screen.
pub fn build_practice_session(
    course: &Course,
    progress: &Progress,
    session_id: &str,
    opts: PracticeOptions,
) -> Option<Session> {
    let now = opts.now.unwrap_or_else(crate::time::now);
    let limit = opts.limit.unwrap_or(12);
    let mut rng = SeededRandom::new(session_id);

    let exercises = authored_exercises(course, opts.lesson_ids.as_deref());
    if exercises.is_empty() {
        return None;
    }
    let by_id: HashMap<&str, &Exercise> = exercises.iter().map(|e| (e.id(), *e)).collect();

    let course_cards: Vec<&SrsCard> = progress
        .cards
        .values()
        .filter(|c| c.course_id == course.id && by_id.contains_key(c.exercise_id.as_str()))
        .collect();
    let mut selected: Vec<&Exercise> = due_cards(course_cards.iter().copied(), now, limit)
        .into_iter()
        .map(|c| by_id[c.exercise_id.as_str()])
        .collect();

    if selected.len() < limit {
        // Top up with seen-but-not-due, then never-seen, so practice always fills.
        let mut chosen: HashSet<&str> = selected.iter().map(|e| e.id()).collect();
        let mut seen: Vec<&SrsCard> = course_cards
            .iter()
            .copied()
            .filter(|c| !chosen.contains(c.exercise_id.as_str()))
            .collect();
        seen.sort_by(|a, b| a.avg_score.total_cmp(&b.avg_score));
        for card in seen {
            if selected.len() >= limit {
                break;
            }
            let ex = by_id[card.exercise_id.as_str()];
            selected.push(ex);
            chosen.insert(ex.id());
        }
        if selected.len() < limit {
            let unseen: Vec<&Exercise> = exercises
                .iter()
                .copied()
                .filter(|e| !chosen.contains(e.id()))
                .collect();
            let unseen = shuffle(&unseen, &mut rng);
            let room = limit - selected.len();
            selected.extend(unseen.into_iter().take(room));
        }
    }

    let ordered = shuffle(&selected, &mut rng);
    Some(Session {
        id: session_id.into(),
        kind: SessionKind::Practice,
        course_id: course.id.clone(),
        course_title: course.title.clone(),
        course_color: course.color.clone(),
        lesson_id: None,
        lesson_title: "Practice".into(),
        notes: String::new(),
        exercises: ordered
            .into_iter()
            .map(|ex| to_playable(ex, &mut rng))
            .collect(),
    })
}

#[derive(Debug, Clone)]
pub struct QuizOptions {
    pub limit: usize,
    pub lesson_ids: Option<Vec<String>>,
    pub mode: QuizMode,
}

/// Build an assessment from already-authored exercises; no model call required.
pub fn build_quiz_session(
    course: &Course,
    progress: &Progress,
    session_id: &str,
    opts: QuizOptions,
) -> Option<Session> {
    let mut rng = SeededRandom::new(session_id);
    let wanted: Option<HashSet<&str>> = opts
        .lesson_ids
        .as_ref()
        .map(|ids| ids.iter().map(String::as_str).collect());
    let mut candidates: Vec<&Exercise> = Vec::new();
    for unit in &course.units {
        for lesson in &unit.lessons {
            if !lesson.authored
                || wanted
                    .as_ref()
                    .is_some_and(|w| !w.contains(lesson.id.as_str()))
            {
                continue;
            }
            candidates.extend(lesson.exercises.iter());
        }
    }
    if candidates.is_empty() {
        return None;
    }

    let mut selected = match opts.mode {
        QuizMode::Adaptive => {
            // Weak or unseen material first. Difficulty breaks ties so a learner with
            // no history gets a useful ramp rather than an arbitrary authoring order.
            let mut jitter: HashMap<&str, f64> = HashMap::new();
            for ex in &candidates {
                // Later duplicates overwrite, as `new Map(entries)` does.
                jitter.insert(ex.id(), rng.next_f64());
            }
            let strength = |e: &Exercise| progress.cards.get(e.id()).map_or(0.5, |c| c.avg_score);
            let mut sorted = candidates.clone();
            sorted.sort_by(|a, b| {
                strength(a)
                    .total_cmp(&strength(b))
                    .then(a.base.difficulty.cmp(&b.base.difficulty))
                    .then(jitter[a.id()].total_cmp(&jitter[b.id()]))
            });
            sorted
        }
        QuizMode::Standard => shuffle(&candidates, &mut rng),
    };
    selected.truncate(opts.limit.min(candidates.len()));

    Some(Session {
        id: session_id.into(),
        kind: SessionKind::Quiz,
        course_id: course.id.clone(),
        course_title: course.title.clone(),
        course_color: course.color.clone(),
        lesson_id: None,
        lesson_title: if opts.mode == QuizMode::Adaptive {
            "Adaptive quiz"
        } else {
            "Course quiz"
        }
        .into(),
        notes: String::new(),
        exercises: selected
            .into_iter()
            .map(|ex| to_playable(ex, &mut rng))
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reference values from the TS `seededRandom` run under node.
    #[test]
    fn mulberry32_matches_ts() {
        let cases: [(&str, [f64; 4]); 4] = [
            (
                "",
                [
                    0.41696262010373175,
                    0.9287681325804442,
                    0.7078936931211501,
                    0.9262458968441933,
                ],
            ),
            (
                "abc",
                [
                    0.8397557286079973,
                    0.370647334959358,
                    0.20023633493110538,
                    0.12240628199651837,
                ],
            ),
            (
                "ses_12345678",
                [
                    0.9736042828299105,
                    0.9791118944995105,
                    0.20061459229327738,
                    0.8662969432771206,
                ],
            ),
            (
                "héllo wörld 😀",
                [
                    0.974517232272774,
                    0.9605151985306293,
                    0.408873031148687,
                    0.5211202534846961,
                ],
            ),
        ];
        for (seed, expected) in cases {
            let mut rng = SeededRandom::new(seed);
            for want in expected {
                assert_eq!(rng.next_f64(), want, "seed {seed:?}");
            }
        }
    }

    #[test]
    fn shuffle_matches_ts() {
        let mut rng = SeededRandom::new("shuffle");
        assert_eq!(
            shuffle(&[1, 2, 3, 4, 5, 6, 7, 8], &mut rng),
            vec![3, 2, 6, 4, 7, 1, 8, 5]
        );
    }

    #[test]
    fn playable_json_shape() {
        let ex: Exercise = serde_json::from_value(serde_json::json!({
            "id": "e1", "type": "fill_blank", "prompt": "a ___ b", "hint": "",
            "blanks": [{"accepted": ["x"]}], "wordBank": ["x", "y"], "difficulty": 1, "tags": []
        }))
        .unwrap();
        let p = to_playable(&ex, &mut SeededRandom::new("s"));
        let v = serde_json::to_value(&p).unwrap();
        assert_eq!(v["type"], "fill_blank");
        assert_eq!(v["blankCount"], 1);
        assert!(
            v.get("hint").is_none(),
            "empty hint is dropped like the TS truthiness check"
        );
        assert!(v.get("blanks").is_none(), "answers never leave the engine");
        let back: PlayableExercise = serde_json::from_value(v).unwrap();
        assert_eq!(back, p);
        let tf: PlayableExercise = serde_json::from_value(
            serde_json::json!({"id":"t","type":"true_false","prompt":"p","difficulty":2}),
        )
        .unwrap();
        assert_eq!(tf.kind, PlayableKind::TrueFalse);
    }

    fn course() -> Course {
        let mc = |id: &str, d: u8| serde_json::json!({"id": id, "type": "multiple_choice", "prompt": "q", "choices": ["a","b","c"], "answer": "a", "difficulty": d});
        serde_json::from_value(serde_json::json!({
            "id": "crs_1", "slug": "c", "title": "C", "topic": "t", "createdAt": "", "updatedAt": "",
            "units": [{"id": "u1", "title": "U", "lessons": [
                {"id": "l1", "title": "L1", "objective": "o", "authored": true, "exercises": [mc("e1", 3), mc("e2", 1)]},
                {"id": "l2", "title": "L2", "objective": "o", "authored": false, "exercises": [mc("e3", 1)]},
                {"id": "l3", "title": "L3", "objective": "o", "authored": true, "exercises": [mc("e4", 2)]}
            ]}]
        }))
        .unwrap()
    }

    #[test]
    fn sessions() {
        let c = course();
        let p = Progress::default();
        assert!(build_lesson_session(&c, "l2", "s").is_none());
        let s = build_lesson_session(&c, "l1", "s").unwrap();
        assert_eq!(
            s.exercises
                .iter()
                .map(|e| e.id.as_str())
                .collect::<Vec<_>>(),
            ["e1", "e2"]
        );
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(v["kind"], "lesson");

        let practice = build_practice_session(&c, &p, "s", PracticeOptions::default()).unwrap();
        assert_eq!(
            practice.exercises.len(),
            3,
            "unauthored lessons never reach practice"
        );
        assert!(serde_json::to_value(&practice).unwrap()["lessonId"].is_null());

        let quiz = build_quiz_session(
            &c,
            &p,
            "s",
            QuizOptions {
                limit: 10,
                lesson_ids: None,
                mode: QuizMode::Adaptive,
            },
        )
        .unwrap();
        // No history: everything ties on strength, so difficulty ramps.
        let d: Vec<u8> = quiz.exercises.iter().map(|e| e.difficulty).collect();
        assert_eq!(d, [1, 2, 3]);
        let only = build_quiz_session(
            &c,
            &p,
            "s",
            QuizOptions {
                limit: 1,
                lesson_ids: Some(vec!["l3".into()]),
                mode: QuizMode::Standard,
            },
        )
        .unwrap();
        assert_eq!(only.exercises[0].id, "e4");
        assert_eq!(only.lesson_title, "Course quiz");
    }
}
