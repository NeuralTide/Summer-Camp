//! Turning agent JSON into typed values, with errors an agent can act on.
//!
//! Serde stops at the first error and silently drops misspelt fields. Here a
//! parse error carries the path it happened at, and any field the parser did
//! not use is reported with the closest real field name, so `"onchange"`
//! comes back as "did you mean onChange" instead of a control that never fires.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use camp_core::validate::{Issue, ValidationError};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

/// Parse JSON into `T`, reporting the failing path, then report unknown fields.
pub fn parse_json<T: DeserializeOwned + Serialize>(json: &str) -> Result<T, ValidationError> {
    let value: Value = serde_json::from_str(json).map_err(|e| {
        one(
            vec![],
            format!(
                "not valid JSON (line {}, column {}): {e}",
                e.line(),
                e.column()
            ),
        )
    })?;
    parse_value(value)
}

/// [`parse_json`] for an already-parsed value.
pub fn parse_value<T: DeserializeOwned + Serialize>(value: Value) -> Result<T, ValidationError> {
    let parsed: T = serde_path_to_error::deserialize(&value).map_err(|e| {
        let path = split_path(&e.path().to_string());
        one(path, e.into_inner().to_string())
    })?;
    let back = serde_json::to_value(&parsed).map_err(|e| one(vec![], e.to_string()))?;
    let mut found = Vec::new();
    unknown_fields(&value, &back, &mut Vec::new(), &mut found);
    if found.is_empty() {
        Ok(parsed)
    } else {
        Err(ValidationError(found))
    }
}

fn one(path: Vec<String>, message: String) -> ValidationError {
    ValidationError(vec![Issue { path, message }])
}

/// `root.children[0].min` → `["root", "children", "0", "min"]`.
fn split_path(p: &str) -> Vec<String> {
    if p == "." || p.is_empty() {
        return vec![];
    }
    p.split(['.', '['])
        .map(|s| s.trim_end_matches(']').to_string())
        .filter(|s| !s.is_empty())
        .collect()
}

/// Every property name the widget and lecture schemas know.
static KNOWN: LazyLock<BTreeSet<String>> = LazyLock::new(|| {
    let mut out = BTreeSet::new();
    for schema in [
        crate::schema::widget_json_schema(),
        crate::schema::lecture_json_schema(),
    ] {
        collect_properties(schema.as_value(), &mut out);
    }
    out
});

fn collect_properties(v: &Value, out: &mut BTreeSet<String>) {
    match v {
        Value::Object(map) => {
            if let Some(Value::Object(props)) = map.get("properties") {
                out.extend(props.keys().cloned());
            }
            map.values().for_each(|c| collect_properties(c, out));
        }
        Value::Array(items) => items.iter().for_each(|c| collect_properties(c, out)),
        _ => {}
    }
}

fn unknown_fields(input: &Value, back: &Value, path: &mut Vec<String>, found: &mut Vec<Issue>) {
    match (input, back) {
        (Value::Object(a), Value::Object(b)) => {
            for (key, value) in a {
                path.push(key.clone());
                match b.get(key) {
                    Some(bv) => unknown_fields(value, bv, path, found),
                    // Omitted on the way back because it was a default: fine.
                    None if value.is_null() || KNOWN.contains(key) => {}
                    None => {
                        let hint = closest(key)
                            .map(|k| format!("; did you mean {k:?}?"))
                            .unwrap_or_default();
                        found.push(Issue {
                            path: path.clone(),
                            message: format!("unknown field {key:?} is not part of the format and would be ignored{hint}"),
                        });
                    }
                }
                path.pop();
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                path.push(i.to_string());
                unknown_fields(x, y, path, found);
                path.pop();
            }
        }
        _ => {}
    }
}

/// The known field name nearest to `key`, if it is plausibly a typo of it.
fn closest(key: &str) -> Option<&'static str> {
    let lower = key.to_lowercase().replace(['_', '-'], "");
    KNOWN
        .iter()
        .map(|k| (edit_distance(&lower, &k.to_lowercase()), k))
        .filter(|(d, k)| *d <= 2.max(k.len() / 4))
        .min_by_key(|(d, _)| *d)
        .map(|(_, k)| k.as_str())
}

pub(crate) fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut cur = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            cur[j + 1] = (prev[j] + usize::from(ca != *cb))
                .min(prev[j + 1] + 1)
                .min(cur[j] + 1);
        }
        prev = cur;
    }
    prev[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_split() {
        assert_eq!(
            split_path("root.children[0].min"),
            ["root", "children", "0", "min"]
        );
        assert!(split_path(".").is_empty());
    }

    #[test]
    fn distance() {
        assert_eq!(edit_distance("onchange", "onchange"), 0);
        assert_eq!(edit_distance("kitten", "sitting"), 3);
    }
}
