//! Turning plans into stored outlines, under the build's hard limits.

use camp_core::ids::prefixed_id;
use camp_core::{Blueprint, BuildConfig, CoursePlan, Lesson, PlanUnit, Unit};

use crate::error::{EngineError, Result};

/// Plan units → stored units/lessons with fresh ids. Shared by every path that
/// writes an outline (agent plan, manual creation, outline edits). Ids are
/// always regenerated: nothing references a lesson id until it is authored, so
/// there is no stability to honour.
pub fn to_stored_units(units: &[PlanUnit]) -> Vec<Unit> {
    units
        .iter()
        .map(|unit| Unit {
            id: prefixed_id("unt", 6),
            title: unit.title.clone(),
            description: unit.description.clone(),
            lessons: unit
                .lessons
                .iter()
                .map(|lesson| Lesson {
                    id: prefixed_id("lsn", 6),
                    title: lesson.title.clone(),
                    objective: lesson.objective.clone(),
                    kind: lesson.kind,
                    blueprint: lesson.blueprint.clone().unwrap_or_else(|| Blueprint {
                        summary: lesson.objective.clone(),
                        key_points: vec![lesson.objective.clone()],
                        prerequisites: vec![],
                    }),
                    notes: String::new(),
                    exercises: vec![],
                    citations: vec![],
                    authored: false,
                })
                .collect(),
        })
        .collect()
}

/// Hard limits, not prompt suggestions: a plan that overshoots comes back as a
/// specific, fixable error rather than a bigger and more expensive course than
/// was asked for. `max_sources` is soft — sources are trimmed, not rejected.
pub fn enforce_build_config(mut plan: CoursePlan, config: &BuildConfig) -> Result<CoursePlan> {
    if plan.units.len() > config.max_units as usize {
        return Err(EngineError::invalid(format!(
            "Plan has {} units, which is more than the configured limit of {}. Trim it down.",
            plan.units.len(),
            config.max_units
        )));
    }
    for unit in &plan.units {
        if unit.lessons.len() > config.max_lessons_per_unit as usize {
            return Err(EngineError::invalid(format!(
                "Unit \"{}\" has {} lessons, which is more than the configured limit of {} lessons per unit. Trim it down.",
                unit.title,
                unit.lessons.len(),
                config.max_lessons_per_unit
            )));
        }
    }
    plan.sources.truncate(config.max_sources as usize);
    Ok(plan)
}
