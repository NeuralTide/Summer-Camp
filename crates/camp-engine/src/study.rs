use crate::{
    Engine,
    error::{EngineError, Result},
    events::EngineEvent,
};
use camp_core::progress::{CourseActivity, LessonOutcome, rules};
use camp_core::session::{PracticeOptions, QuizMode, QuizOptions};
use camp_core::{Answer, ExerciseKind, GradeResult, Session, SessionKind, time};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnswerResult {
    pub result: GradeResult,
    pub hearts: u32,
    pub out_of_hearts: bool,
    pub explanation: Option<String>,
    pub retryable: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Completion {
    pub score: f64,
    pub perfect: bool,
    pub xp_awarded: u32,
    pub crown_earned: bool,
    pub correct_count: usize,
    pub total: usize,
    pub passed: bool,
    pub kind: SessionKind,
    pub dont_know_count: u32,
    pub weak_tags: Vec<String>,
    pub reflection_notes: Vec<String>,
}
impl Engine {
    pub fn start_session(
        &self,
        course_id: &str,
        lesson_id: Option<&str>,
        kind: SessionKind,
        quiz: Option<QuizOptions>,
    ) -> Result<Session> {
        let course = self.course(course_id)?;
        let id = camp_core::ids::prefixed_id("ses", 12);
        let progress = self.store.progress(time::now());
        if kind != SessionKind::Quiz
            && progress.hearts == 0
            && !self.store.config().unlimited_hearts
        {
            return Err(EngineError::conflict(
                "You are out of hearts. Refill them or enable unlimited hearts in Settings.",
            ));
        }
        let session = match kind {
            SessionKind::Lesson => camp_core::build_lesson_session(
                &course,
                lesson_id.ok_or_else(|| EngineError::invalid("Select a lesson"))?,
                &id,
            ),
            SessionKind::Practice => camp_core::build_practice_session(
                &course,
                &progress,
                &id,
                PracticeOptions::default(),
            ),
            SessionKind::Quiz => camp_core::build_quiz_session(
                &course,
                &progress,
                &id,
                quiz.unwrap_or(QuizOptions {
                    limit: 10,
                    lesson_ids: None,
                    mode: QuizMode::Standard,
                }),
            ),
        }
        .ok_or_else(|| {
            EngineError::invalid("No authored exercises available in this selection.")
        })?;
        self.sessions.lock().unwrap().create(
            id,
            session.kind,
            &course.id,
            session.lesson_id.clone(),
            session.exercises.iter().map(|e| e.id.clone()).collect(),
        );
        Ok(session)
    }
    pub fn answer(
        &self,
        session_id: &str,
        exercise_id: &str,
        answer: Answer,
        note: Option<String>,
    ) -> Result<AnswerResult> {
        let mut sessions = self.sessions.lock().unwrap();
        let active = sessions
            .get_mut(session_id)
            .ok_or_else(|| EngineError::not_found("Session expired."))?;
        if active.completed {
            return Err(EngineError::conflict("This session is complete."));
        }
        if !active.exercise_ids.iter().any(|id| id == exercise_id) {
            return Err(EngineError::invalid("Exercise is not in this session."));
        }
        if active.attempted.contains(exercise_id) {
            return Err(EngineError::conflict("This exercise was already answered."));
        }
        let course = self.course(&active.course_id)?;
        let (lesson, exercise) = course
            .units
            .iter()
            .flat_map(|u| &u.lessons)
            .find_map(|l| {
                l.exercises
                    .iter()
                    .find(|e| e.base.id == exercise_id)
                    .map(|e| (l, e))
            })
            .ok_or_else(|| EngineError::not_found("Exercise was removed."))?;
        let result = camp_core::grade_exercise(exercise, &answer);
        let retryable = match (&exercise.kind, &answer) {
            (ExerciseKind::ShortAnswer { min_words, .. }, Answer::Text { value }) => {
                value.split_whitespace().count() < *min_words as usize
            }
            (ExerciseKind::MatchPairs { pairs }, Answer::Pairs { values }) => {
                values.len() != pairs.len()
                    || values
                        .iter()
                        .map(|p| &p.left)
                        .collect::<std::collections::HashSet<_>>()
                        .len()
                        != pairs.len()
                    || values
                        .iter()
                        .map(|p| &p.right)
                        .collect::<std::collections::HashSet<_>>()
                        .len()
                        != pairs.len()
            }
            _ => false,
        };
        let config = self.store.config();
        let before = self.store.progress(time::now());
        if active.kind != SessionKind::Quiz && before.hearts == 0 && !config.unlimited_hearts {
            return Err(EngineError::conflict("Out of hearts."));
        }
        let mut hearts = before.hearts;
        if !retryable {
            self.store.update_progress(|p| {
                let now = time::now();
                let card = p.cards.get(exercise_id).cloned().unwrap_or_else(|| {
                    camp_core::SrsCard::new(exercise_id, &course.id, &lesson.id, now)
                });
                p.cards
                    .insert(exercise_id.into(), card.review(result.score, now));
                if active.kind != SessionKind::Quiz
                    && !result.correct
                    && !config.unlimited_hearts
                    && !matches!(exercise.kind, ExerciseKind::Flashcard { .. })
                {
                    *p = p.lose_heart(now);
                }
                hearts = p.hearts;
            })?;
            active.attempted.insert(exercise_id.into());
            if result.correct {
                active.first_try_correct.insert(exercise_id.into());
            } else {
                active.wrong_count += 1;
                for tag in &exercise.base.tags {
                    active.miss_tag(tag);
                }
            }
            if matches!(answer, Answer::DontKnow) {
                active.dont_know_count += 1;
            }
            if let Some(note) = note.filter(|s| !s.trim().is_empty()) {
                active.notes.push(note.chars().take(1000).collect());
            }
            self.events.emit(EngineEvent::ProgressUpdated);
        }
        if !retryable && config.llm_grading {
            crate::grader::enqueue(config.clone(), self.events.clone(), exercise, &answer);
        }
        Ok(AnswerResult {
            result,
            hearts,
            out_of_hearts: hearts == 0
                && !config.unlimited_hearts
                && active.kind != SessionKind::Quiz,
            explanation: (!retryable)
                .then(|| exercise.base.explanation.clone())
                .flatten(),
            retryable,
        })
    }
    pub fn complete(&self, session_id: &str) -> Result<Completion> {
        let mut sessions = self.sessions.lock().unwrap();
        let active = sessions
            .get_mut(session_id)
            .ok_or_else(|| EngineError::not_found("Session expired."))?;
        if active.completed {
            return Err(EngineError::conflict("Session already completed."));
        }
        if active.attempted.len() != active.exercise_ids.len() {
            return Err(EngineError::conflict(
                "Answer every exercise before finishing.",
            ));
        }
        let score = active.score();
        let perfect = active.wrong_count == 0;
        let (xp_awarded, crown_earned) = self.store.update_progress(|p| {
            let now = time::now();
            if active.kind == SessionKind::Lesson {
                p.complete_lesson(
                    &active.course_id,
                    active.lesson_id.as_deref().unwrap(),
                    LessonOutcome {
                        score,
                        correct_count: active.first_try_correct.len() as u32,
                        perfect,
                    },
                    now,
                )
            } else if active.kind == SessionKind::Practice {
                let xp = active.first_try_correct.len() as u32 * rules::XP_PER_REVIEW;
                p.award_xp(xp, now);
                p.touch_streak(now);
                let started_at = p
                    .courses
                    .get(&active.course_id)
                    .map(|c| c.started_at.clone())
                    .unwrap_or_else(|| time::iso(now));
                p.courses.insert(
                    active.course_id.clone(),
                    CourseActivity {
                        started_at,
                        last_studied_at: time::iso(now),
                    },
                );
                (xp, false)
            } else {
                (0, false)
            }
        })?;
        active.completed = true;
        self.events.emit(EngineEvent::ProgressUpdated);
        let completion = Completion {
            score,
            perfect,
            xp_awarded,
            crown_earned,
            correct_count: active.first_try_correct.len(),
            total: active.exercise_ids.len(),
            passed: score >= rules::PASS_THRESHOLD,
            kind: active.kind,
            dont_know_count: active.dont_know_count,
            weak_tags: active.weak_tags(),
            reflection_notes: active.notes.clone(),
        };
        drop(sessions);
        if let Err(error)=self.sync_graph(){eprintln!("Knowledge graph sync: {error}");}
        Ok(completion)
    }
}
