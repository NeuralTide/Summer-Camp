//! Short local ids and slugs, in the same format as the TS app.

use rand::Rng;
use unicode_normalization::UnicodeNormalization;

const ALPHABET: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";

/// Short, URL-safe, collision-resistant-enough id for local content.
pub fn short_id(size: usize) -> String {
    let mut rng = rand::rng();
    (0..size).map(|_| ALPHABET[rng.random_range(0..ALPHABET.len())] as char).collect()
}

/// `prefix_xxxxxxxx`, e.g. `crs_7i4mjjik`.
pub fn prefixed_id(prefix: &str, size: usize) -> String {
    format!("{prefix}_{}", short_id(size))
}

/// Turn a human title into a filesystem- and URL-safe slug.
pub fn slugify(input: &str, max_length: usize) -> String {
    let mut base = String::new();
    let mut pending_dash = false;
    for c in input.nfkd().filter(|c| !is_combining_mark(*c)).flat_map(char::to_lowercase) {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            if pending_dash && !base.is_empty() {
                base.push('-');
            }
            pending_dash = false;
            base.push(c);
        } else {
            pending_dash = true;
        }
    }
    let mut base: String = base.chars().take(max_length).collect();
    while base.ends_with('-') {
        base.pop();
    }
    if base.is_empty() { format!("course-{}", short_id(6)) } else { base }
}

/// The combining diacritical marks block (U+0300..U+036F) left behind by NFKD.
pub(crate) fn is_combining_mark(c: char) -> bool {
    ('\u{0300}'..='\u{036f}').contains(&c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(slugify("Applied Chemistry: Batteries, Combustion & Water", 48), "applied-chemistry-batteries-combustion-water");
        assert_eq!(slugify("  Café Physique  ", 48), "cafe-physique");
        assert_eq!(slugify("a b c", 3), "a-b");
        assert!(slugify("!!!", 48).starts_with("course-"));
    }

    #[test]
    fn ids() {
        let id = prefixed_id("crs", 8);
        assert_eq!(id.len(), 12);
        assert!(id.starts_with("crs_"));
    }
}
