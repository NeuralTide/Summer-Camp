//! Validation that reports every problem at once, each as `path: message`.
//!
//! Agents fix what they can read, so validation never stops at the first
//! failure and every message names the field it is about. Text fields are
//! trimmed in place on the way through, matching the TS schema's `.trim()`.

use std::fmt;

/// One validation failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    pub path: Vec<String>,
    pub message: String,
}

/// All the failures found in one value.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ValidationError(pub Vec<Issue>);

impl fmt::Display for ValidationError {
    /// A flat list of `- path: message` lines an LLM can act on.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, issue) in self.0.iter().enumerate() {
            if i > 0 {
                writeln!(f)?;
            }
            let path = if issue.path.is_empty() { "(root)".to_string() } else { issue.path.join(".") };
            write!(f, "- {path}: {}", issue.message)?;
        }
        Ok(())
    }
}

impl std::error::Error for ValidationError {}

/// Collects issues while walking a value.
#[derive(Debug, Default)]
pub struct Issues {
    path: Vec<String>,
    found: Vec<Issue>,
}

pub trait Validate {
    fn validate(&mut self, v: &mut Issues);

    /// Trim, check, and return every issue found.
    fn check(&mut self) -> Result<(), ValidationError> {
        let mut v = Issues::default();
        self.validate(&mut v);
        v.finish()
    }
}

impl Issues {
    pub fn finish(self) -> Result<(), ValidationError> {
        if self.found.is_empty() { Ok(()) } else { Err(ValidationError(self.found)) }
    }

    pub fn issue(&mut self, field: impl ToString, message: impl Into<String>) {
        let mut path = self.path.clone();
        path.push(field.to_string());
        self.found.push(Issue { path, message: message.into() });
    }

    /// Run `f` with `segment` appended to the current path.
    pub fn at<R>(&mut self, segment: impl ToString, f: impl FnOnce(&mut Self) -> R) -> R {
        self.path.push(segment.to_string());
        let out = f(self);
        self.path.pop();
        out
    }

    pub fn each<T: Validate>(&mut self, field: &str, items: &mut [T]) {
        for (i, item) in items.iter_mut().enumerate() {
            self.at(field, |v| v.at(i, |v| item.validate(v)));
        }
    }

    /// Required, trimmed, non-empty text of at most `max` characters.
    pub fn text(&mut self, field: &str, label: &str, value: &mut String, max: usize) {
        trim_in_place(value);
        if value.is_empty() {
            self.issue(field, format!("{label} must not be empty"));
        }
        self.max_chars(field, value, max);
    }

    /// Optional (may be empty) trimmed text of at most `max` characters.
    pub fn text_max(&mut self, field: &str, value: &mut String, max: usize) {
        trim_in_place(value);
        self.max_chars(field, value, max);
    }

    pub fn opt_text_max(&mut self, field: &str, value: &mut Option<String>, max: usize) {
        if let Some(s) = value {
            self.text_max(field, s, max);
        }
    }

    /// Every entry of a list is required, trimmed text.
    pub fn texts(&mut self, field: &str, label: &str, values: &mut [String], max: usize) {
        for (i, value) in values.iter_mut().enumerate() {
            self.at(field, |v| v.text(&i.to_string(), label, value, max));
        }
    }

    pub fn max_chars(&mut self, field: &str, value: &str, max: usize) {
        if value.chars().count() > max {
            self.issue(field, format!("String must contain at most {max} character(s)"));
        }
    }

    pub fn len(&mut self, field: &str, len: usize, min: usize, max: usize) {
        if len < min {
            self.issue(field, format!("Array must contain at least {min} element(s)"));
        }
        if len > max {
            self.issue(field, format!("Array must contain at most {max} element(s)"));
        }
    }

    pub fn range(&mut self, field: &str, n: i64, min: i64, max: i64) {
        if n < min {
            self.issue(field, format!("Number must be greater than or equal to {min}"));
        }
        if n > max {
            self.issue(field, format!("Number must be less than or equal to {max}"));
        }
    }

    pub fn range_f(&mut self, field: &str, n: f64, min: f64, max: f64) {
        if n < min {
            self.issue(field, format!("Number must be greater than or equal to {min}"));
        }
        if n > max {
            self.issue(field, format!("Number must be less than or equal to {max}"));
        }
    }
}

fn trim_in_place(s: &mut String) {
    let trimmed = s.trim();
    if trimmed.len() != s.len() {
        *s = trimmed.to_string();
    }
}
