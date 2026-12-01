//! JSON Schema export, for tool definitions and structured-output modes.
//!
//! The schema checks shape only. Cross-field rules (bindings, references,
//! budgets) are enforced by [`crate::validate_widget`], whose messages are the
//! ones to send back to an agent.

use schemars::{Schema, SchemaGenerator, json_schema};

use crate::lecture::Lecture;
use crate::spec::WidgetSpec;

/// The widget format as a JSON Schema (draft 2020-12).
pub fn widget_json_schema() -> Schema {
    schemars::schema_for!(WidgetSpec)
}

/// The lecture format as a JSON Schema (draft 2020-12).
pub fn lecture_json_schema() -> Schema {
    schemars::schema_for!(Lecture)
}

/// `camp_core::Exercise` has no schema derive of its own; this mirrors its
/// serde shape closely enough for tool definitions.
pub fn exercise_schema(_: &mut SchemaGenerator) -> Schema {
    let s = json_schema!({"type": "string"});
    let strings = json_schema!({"type": "array", "items": {"type": "string"}});
    json_schema!({
        "description": "A camp-core exercise. Answers are literal values, never indices.",
        "type": "object",
        "required": ["type", "prompt"],
        "properties": {
            "type": {"enum": ["multiple_choice", "multi_select", "true_false", "fill_blank", "match_pairs", "order_sequence", "categorize", "short_answer", "flashcard"]},
            "id": s,
            "prompt": s,
            "explanation": s,
            "hint": s,
            "difficulty": {"type": "integer", "minimum": 1, "maximum": 3},
            "tags": strings,
            "choices": strings,
            "answer": {"type": ["string", "boolean"]},
            "answers": strings,
            "blanks": {"type": "array", "items": {"type": "object", "properties": {"accepted": strings}, "required": ["accepted"]}},
            "wordBank": strings,
            "pairs": {"type": "array", "items": {"type": "object", "properties": {"left": s, "right": s}, "required": ["left", "right"]}},
            "items": {"type": "array"},
            "categories": strings,
            "keyPoints": strings,
            "exemplar": s,
            "minWords": {"type": "integer"},
            "back": s
        }
    })
}
