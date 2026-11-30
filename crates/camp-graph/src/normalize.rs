//! Concept names to merge keys.
//!
//! Two names that produce the same key are the same concept: `Oxidizing
//! agents`, `oxidizing-agent` and `the Oxidizing Agent` all become
//! `oxidizing agent`. Anything subtler (synonyms, abbreviations) goes through
//! an alias or the embedding hook in [`crate::ConceptMatcher`].

use unicode_normalization::UnicodeNormalization;

/// Exercise tags that describe the *exercise* rather than a concept
/// (`definitions`, `calculation`). They are skipped during ingestion.
const GENERIC_TAGS: &[&str] = &[
    "application",
    "basic",
    "calculation",
    "concept",
    "definition",
    "example",
    "fundamental",
    "general",
    "introduction",
    "misc",
    "misconception",
    "overview",
    "practice",
    "quiz",
    "recap",
    "review",
    "summary",
    "terminology",
    "vocabulary",
];

/// Words that end in `s` but are not plurals.
const SINGULAR_S: &[&str] = &["series", "species", "news", "gas", "bias", "lens", "chaos", "atlas", "canvas"];

fn singular(word: &str) -> String {
    if word.chars().count() <= 3 || !word.is_ascii() || SINGULAR_S.contains(&word) || word.ends_with("ics") {
        return word.to_string();
    }
    if let Some(stem) = word.strip_suffix("ies") {
        return format!("{stem}y");
    }
    for suffix in ["sses", "xes", "ches", "shes", "zzes"] {
        if word.ends_with(suffix) {
            return word[..word.len() - 2].to_string();
        }
    }
    if word.ends_with('s') && !["ss", "us", "is", "ys", "os"].iter().any(|s| word.ends_with(s)) {
        return word[..word.len() - 1].to_string();
    }
    word.to_string()
}

/// The merge key for a concept name: diacritics stripped, lower case,
/// punctuation to spaces, leading articles dropped, each word singular.
pub fn concept_key(name: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    let mut current = String::new();
    for c in name.nfkd().filter(|c| !('\u{0300}'..='\u{036f}').contains(c)).flat_map(char::to_lowercase) {
        if c.is_alphanumeric() {
            current.push(c);
        } else if c == '\'' || c == '\u{2019}' {
            // "Ohm's law" and "Ohms law" are the same thing.
        } else if !current.is_empty() {
            words.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        words.push(current);
    }
    while words.len() > 1 && matches!(words[0].as_str(), "the" | "a" | "an") {
        words.remove(0);
    }
    words
        .iter()
        .map(|w| match w.as_str() {
            "versus" => "vs".to_string(),
            "and" => "&".to_string(),
            _ => singular(w),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A human-facing name: kebab and snake case tags become spaced words.
pub fn display_name(name: &str) -> String {
    let trimmed = name.trim();
    if trimmed.contains(' ') {
        trimmed.to_string()
    } else {
        trimmed.replace(['-', '_'], " ")
    }
}

/// True for tags like `definitions` that label the exercise, not a concept.
pub fn is_generic_tag(name: &str) -> bool {
    let key = concept_key(name);
    GENERIC_TAGS.contains(&key.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_merge_variants() {
        assert_eq!(concept_key("Oxidizing agents"), "oxidizing agent");
        assert_eq!(concept_key("oxidizing-agent"), "oxidizing agent");
        assert_eq!(concept_key("The Oxidizing Agent"), "oxidizing agent");
        assert_eq!(concept_key("Ohm's Law"), concept_key("ohms law"));
        assert_eq!(concept_key("Batteries"), "battery");
        assert_eq!(concept_key("processes"), "process");
        assert_eq!(concept_key("ion-vs-electron"), concept_key("Ion versus electron"));
        assert_eq!(concept_key("Café"), "cafe");
        assert_eq!(concept_key("physics"), "physics");
        assert_eq!(concept_key("analysis"), "analysis");
        assert_eq!(concept_key("gas"), "gas");
        assert_eq!(concept_key("  !! "), "");
    }

    #[test]
    fn generic_tags() {
        assert!(is_generic_tag("definitions"));
        assert!(is_generic_tag("Misconceptions"));
        assert!(!is_generic_tag("li-ion"));
    }

    #[test]
    fn display() {
        assert_eq!(display_name("redox-without-oxygen"), "redox without oxygen");
        assert_eq!(display_name("Li-ion batteries"), "Li-ion batteries");
    }
}
