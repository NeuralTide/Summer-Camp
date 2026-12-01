//! Model grading for free-text answers.
//!
//! Reuses the authoring driver layer, so the app never needs a model API key
//! of its own. The local heuristic has already returned a provisional verdict
//! by the time this runs, so the learner never waits on a subprocess; the
//! revised verdict arrives as an event.

use camp_core::grading::{DetailItem, GradeResult};

/// Pull the verdict out of a model's reply. Models wrap JSON in prose or code
/// fences often enough that the last balanced object is the reliable target.
pub fn parse_grade(text: &str) -> Option<GradeResult> {
    let candidate = extract_json_object(text)?;
    let parsed: serde_json::Value = serde_json::from_str(&candidate).ok()?;
    let correct = parsed.get("correct")?.as_bool()?;
    let score = match parsed.get("score").and_then(|s| s.as_f64()) {
        Some(s) if s.is_finite() => s.clamp(0.0, 1.0),
        _ => {
            if correct {
                1.0
            } else {
                0.0
            }
        }
    };
    let missed: Vec<String> = parsed
        .get("missed")
        .and_then(|m| m.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|m| m.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let feedback = parsed
        .get("feedback")
        .and_then(|f| f.as_str())
        .map(str::trim)
        .filter(|f| !f.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| {
            if correct {
                "Correct.".into()
            } else {
                "Not quite.".into()
            }
        });
    Some(GradeResult {
        correct,
        score,
        feedback,
        correct_answer: None,
        provisional: false,
        detail: (!missed.is_empty()).then(|| {
            missed
                .into_iter()
                .map(|label| DetailItem {
                    label,
                    correct: false,
                })
                .collect()
        }),
    })
}

/// The last complete `{...}` in a string, ignoring braces inside strings.
fn extract_json_object(text: &str) -> Option<String> {
    let fenced = regex::Regex::new(r"```(?:json)?\s*((?s:.)*?)```").ok()?;
    let haystack = fenced
        .captures(text)
        .and_then(|c| c.get(1))
        .map_or(text, |m| m.as_str());
    let (mut depth, mut start, mut in_string, mut escaped) = (0i32, None, false, false);
    let mut best = None;
    for (i, ch) in haystack.char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '{' => {
                if depth == 0 {
                    start = Some(i);
                }
                depth += 1;
            }
            '}' => {
                depth -= 1;
                if depth == 0
                    && let Some(s) = start
                {
                    best = Some(haystack[s..=i].to_string());
                }
                if depth < 0 {
                    depth = 0;
                }
            }
            _ => {}
        }
    }
    best
}

/// Optional second opinion; the immediate heuristic remains usable offline.
pub fn enqueue(
    config: camp_core::store::AppConfig,
    events: std::sync::Arc<crate::events::EventBus>,
    exercise: &camp_core::Exercise,
    answer: &camp_core::Answer,
) {
    let (
        camp_core::ExerciseKind::ShortAnswer {
            key_points,
            exemplar,
            ..
        },
        camp_core::Answer::Text { value },
    ) = (&exercise.kind, answer)
    else {
        return;
    };
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let prompt = crate::prompts::grade_short_answer_prompt(&crate::prompts::GradePromptInput {
        question: &exercise.base.prompt,
        key_points,
        exemplar,
        answer: value,
    });
    let exercise_id = exercise.base.id.clone();
    runtime.spawn(async move {
        let Ok((driver, _)) = camp_harness::DriverRegistry::new(&config.custom_command)
            .resolve(&config.driver, false)
            .await
        else {
            return;
        };
        let result = driver
            .run(camp_harness::RunOptions {
                prompt,
                model: config.model,
                effort: config.effort,
                timeout: Some(std::time::Duration::from_secs(90)),
                ..Default::default()
            })
            .await;
        if result.ok
            && let Some(grade) = parse_grade(&result.text) {
                events.emit(crate::events::EngineEvent::GradeUpdated {
                    exercise_id,
                    correct: grade.correct,
                    score: grade.score,
                    feedback: grade.feedback,
                });
            }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_wrapped_verdicts() {
        let g = parse_grade("Sure! ```json\n{\"correct\": true, \"score\": 1.4, \"feedback\": \" Nice {x} \", \"missed\": [\"a\", 3]}\n```").unwrap();
        assert!(g.correct);
        assert_eq!(g.score, 1.0);
        assert_eq!(g.feedback, "Nice {x}");
        assert_eq!(g.detail.unwrap()[0].label, "a");
        let g = parse_grade("prose {\"x\":1} then {\"correct\": false}").unwrap();
        assert_eq!(
            (g.correct, g.score, g.feedback.as_str()),
            (false, 0.0, "Not quite.")
        );
        assert!(parse_grade("no json").is_none());
        assert!(parse_grade("{\"correct\": \"yes\"}").is_none());
    }
}
