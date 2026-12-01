//! Timestamps are stored as JS-style ISO strings (`2026-08-18T04:22:44.941Z`)
//! so files stay byte-compatible with the TS app.

use chrono::{DateTime, Local, SecondsFormat, Utc};

pub type Instant = DateTime<Utc>;

pub fn now() -> Instant {
    Utc::now()
}

pub fn iso(t: Instant) -> String {
    t.to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// Parse a stored timestamp. An unreadable one reads as the epoch, the same
/// way `new Date("garbage").getTime()` makes every comparison fail safe.
pub fn parse(s: &str) -> Instant {
    DateTime::parse_from_rfc3339(s).map(|t| t.with_timezone(&Utc)).unwrap_or_default()
}

pub fn millis(s: &str) -> i64 {
    parse(s).timestamp_millis()
}

pub fn from_millis(ms: i64) -> Instant {
    DateTime::from_timestamp_millis(ms).unwrap_or_default()
}

/// Local calendar day key, `YYYY-MM-DD`. Streaks follow the learner's wall clock.
pub fn day_key(t: Instant) -> String {
    t.with_timezone(&Local).format("%Y-%m-%d").to_string()
}

/// Format a timestamp in the local time zone, as a browser's
/// `toLocaleDateString` does (the TS app shows dates in local time).
pub fn local_format(t: Instant, fmt: &str) -> String {
    t.with_timezone(&Local).format(fmt).to_string()
}
