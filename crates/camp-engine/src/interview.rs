//! The setup interview's side channel: the trailing ```metaharness block.
//!
//! Port of `parseControlBlock` in `packages/server/src/builder.ts`. Tolerant on
//! purpose: the block is the agent's side of a contract it was told about in
//! prose, so it will sometimes be missing, fenced with the wrong tag, or
//! followed by a stray sentence. A malformed block costs the learner one turn's
//! tappable replies; failing would end the conversation over a formatting slip.

use camp_core::validate::Validate;
use camp_core::{BuildConfig, CourseLevel, CurationMode};
use serde::Deserialize;
use serde_json::Value;

/// What the interview settled on building.
#[derive(Debug, Clone, PartialEq)]
pub struct Ready {
    pub topic: String,
    pub title: String,
    pub level: CourseLevel,
    pub focus: Option<String>,
    pub curation: CurationMode,
    pub build_config: BuildConfig,
}

/// One parsed interviewer reply.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct InterviewReply {
    /// The agent's prose with every control block removed.
    pub text: String,
    /// Tappable replies for the question just asked (at most four).
    pub suggest: Vec<String>,
    /// Present once the interview has settled on something to build.
    pub ready: Option<Ready>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawReady {
    topic: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    level: Option<CourseLevel>,
    #[serde(default)]
    focus: Option<String>,
    #[serde(default)]
    curation: Option<CurationMode>,
    #[serde(default)]
    build_config: Option<BuildConfig>,
}

/// Every fenced block: ```` ``` ````, optional `metaharness`/`json` tag,
/// whitespace, a `{…}` body, whitespace, closing fence. Returns
/// `(start, end, body)` byte ranges in `raw`.
fn fences(raw: &str) -> Vec<(usize, usize, &str)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(open) = raw[from..].find("```").map(|i| i + from) {
        let mut cursor = open + 3;
        for tag in ["metaharness", "json"] {
            if raw[cursor..].starts_with(tag) {
                cursor += tag.len();
                break;
            }
        }
        let after_tag = raw[cursor..].trim_start();
        cursor = raw.len() - after_tag.len();
        if !after_tag.starts_with('{') {
            from = open + 3;
            continue;
        }
        // Lazy like the TS regex: the first `}` followed only by whitespace
        // and then a closing fence ends the body.
        let mut found = None;
        let mut search = cursor;
        while let Some(brace) = raw[search..].find('}').map(|i| i + search) {
            let rest = raw[brace + 1..].trim_start();
            if rest.starts_with("```") {
                let close = raw.len() - rest.len();
                found = Some((brace + 1, close + 3));
                break;
            }
            search = brace + 1;
        }
        match found {
            Some((body_end, end)) => {
                out.push((open, end, &raw[cursor..body_end]));
                from = end;
            }
            None => from = open + 3,
        }
    }
    out
}

pub fn parse_control_block(raw: &str) -> InterviewReply {
    let mut payload: Option<serde_json::Map<String, Value>> = None;
    let mut stripped = String::with_capacity(raw.len());
    let mut last = 0;
    for (start, end, body) in fences(raw) {
        if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(body) {
            // Last valid block wins: if the agent narrated an example before
            // its real one, the real one is the one it finished on.
            if map.contains_key("suggest") || map.contains_key("ready") {
                payload = Some(map);
            }
        }
        stripped.push_str(&raw[last..start]);
        last = end;
    }
    stripped.push_str(&raw[last..]);

    let mut reply = InterviewReply {
        text: stripped.trim().to_owned(),
        ..Default::default()
    };
    let Some(payload) = payload else {
        return reply;
    };
    if let Some(Value::Array(items)) = payload.get("suggest") {
        reply.suggest = items
            .iter()
            .filter_map(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .take(4)
            .map(str::to_owned)
            .collect();
    }
    reply.ready = payload.get("ready").and_then(ready);
    reply
}

/// Re-validated rather than trusted: these numbers become hard build limits,
/// and the agent produced them as free-form JSON.
fn ready(value: &Value) -> Option<Ready> {
    let raw: RawReady = serde_json::from_value(value.clone()).ok()?;
    let topic = raw.topic.trim().to_owned();
    if !(2..=300).contains(&topic.chars().count()) {
        return None;
    }
    let title = match raw.title.map(|t| t.trim().to_owned()) {
        Some(t) if (2..=140).contains(&t.chars().count()) => t,
        Some(_) => return None,
        None => topic.clone(),
    };
    let focus = match raw.focus.map(|f| f.trim().to_owned()) {
        Some(f) if f.chars().count() > 500 => return None,
        Some(f) if f.is_empty() => None,
        other => other,
    };
    let mut build_config = raw.build_config.unwrap_or_default();
    build_config.check().ok()?;
    Some(Ready {
        topic,
        title,
        level: raw.level.unwrap_or_default(),
        focus,
        curation: raw.curation.unwrap_or_default(),
        build_config,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_block_and_reads_suggestions() {
        let r = parse_control_block(
            "How much do you know?\n```metaharness\n{\"suggest\": [\"None\", \" \", \"Some\", \"Lots\", \"All\", \"More\"]}\n```",
        );
        assert_eq!(r.text, "How much do you know?");
        assert_eq!(r.suggest, ["None", "Some", "Lots", "All"]);
        assert!(r.ready.is_none());
    }

    #[test]
    fn last_valid_block_wins_and_all_blocks_are_stripped() {
        let r = parse_control_block(
            "Like ```json\n{\"suggest\":[\"a\"]}\n``` this.\n```metaharness\n{\"suggest\":[\"b\"]}\n```\nthanks",
        );
        assert_eq!(r.suggest, ["b"]);
        assert_eq!(r.text, "Like  this.\n\nthanks");
    }

    #[test]
    fn malformed_block_costs_only_the_suggestions() {
        let r = parse_control_block("Hi\n```metaharness\n{suggest: nope}\n```");
        assert_eq!(r.text, "Hi");
        assert!(r.suggest.is_empty());
    }

    #[test]
    fn ready_is_validated() {
        let ok = parse_control_block(
            "Building.\n```metaharness\n{\"ready\": {\"topic\": \"Chess openings\", \"level\": \"intermediate\", \"focus\": \"ideas\", \"curation\": \"review\", \"buildConfig\": {\"maxUnits\": 4, \"maxLessonsPerUnit\": 5, \"maxExercisesPerLesson\": 8, \"maxSources\": 8, \"skipResearch\": true}}}\n```",
        );
        let ready = ok.ready.expect("ready");
        assert_eq!(ready.title, "Chess openings");
        assert_eq!(ready.level, CourseLevel::Intermediate);
        assert_eq!(ready.curation, CurationMode::Review);
        assert_eq!(ready.focus.as_deref(), Some("ideas"));
        assert_eq!(ready.build_config.max_units, 4);
        assert!(ready.build_config.skip_research);

        let too_big = parse_control_block(
            "```metaharness\n{\"ready\": {\"topic\": \"Chess\", \"buildConfig\": {\"maxUnits\": 40}}}\n```",
        );
        assert!(too_big.ready.is_none());
        let defaults =
            parse_control_block("```metaharness\n{\"ready\": {\"topic\": \"Chess\"}}\n```");
        assert_eq!(
            defaults.ready.unwrap().build_config,
            BuildConfig::default()
        );
    }
}
