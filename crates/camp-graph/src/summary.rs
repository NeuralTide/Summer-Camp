//! A compact, token-budgeted portrait of the learner for prompts.
//!
//! Output looks like:
//!
//! ```text
//! Goals: pass the chem final
//! Prefers: visual explanations
//! Misconceptions: electrons flow through the electrolyte [li-ion]
//! Weak: oxidation number 31%; afr ~40%
//! Review: li-ion; redox
//! Next: solid state
//! Strong: electron transfer 92%
//! ```
//!
//! Percentages are mastery now; `~` marks an uncertain estimate. Sections
//! are filled round-robin in the order above, one item each per round, so a
//! small budget still covers every section before any one gets long, and an
//! item that doesn't fit is dropped whole, never cut mid-word.

use camp_core::time::Instant;

use crate::{ConceptView, FactKind, Graph, Result};

/// Conservative token estimate: about 3 characters per token. English prose
/// averages nearer 4, so a summary within budget by this measure is within
/// budget for real tokenizers.
pub fn estimate_tokens(text: &str) -> usize {
    text.chars().count().div_ceil(3)
}

/// Above this posterior spread a mastery figure is marked `~`.
const UNCERTAIN: f64 = 0.2;
const PER_SECTION: usize = 6;
const MAX_ITEM_CHARS: usize = 90;

fn clip(s: &str, max: usize) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() <= max {
        return s;
    }
    let mut out: String = s.chars().take(max - 1).collect();
    if let Some(i) = out.rfind(' ').filter(|i| *i > max / 2) {
        out.truncate(i);
    }
    out.push('…');
    out
}

fn with_mastery(v: &ConceptView) -> String {
    let tilde = if v.uncertainty > UNCERTAIN { "~" } else { "" };
    format!("{} {tilde}{:.0}%", clip(&v.name, 50), v.mastery * 100.0)
}

fn name(v: &ConceptView) -> String {
    clip(&v.name, 50)
}

impl Graph {
    /// The learner in at most `budget_tokens` (by [`estimate_tokens`]).
    /// Empty when the graph knows nothing yet.
    pub fn learner_summary(&self, budget_tokens: usize, now: Instant) -> Result<String> {
        let facts = self.profile_facts()?;
        let fact_items = |kind: FactKind| -> Vec<String> {
            let mut fs: Vec<_> = facts.iter().filter(|f| f.kind == kind).collect();
            fs.sort_by(|a, b| b.user_edited.cmp(&a.user_edited).then(b.confidence.total_cmp(&a.confidence)));
            fs.iter().map(|f| format!("{}{}", clip(&f.text, MAX_ITEM_CHARS), if f.confidence < 0.5 { "?" } else { "" })).collect()
        };
        let concepts = self.concepts()?;
        let concept_name = |id: i64| concepts.iter().find(|c| c.id == id).map(|c| clip(&c.name, 30));
        let misconceptions: Vec<String> = self
            .misconceptions()?
            .iter()
            .filter(|m| !m.resolved)
            .map(|m| {
                let names: Vec<String> = m.concepts.iter().filter_map(|c| concept_name(*c)).take(2).collect();
                let tag = if names.is_empty() { String::new() } else { format!(" [{}]", names.join(", ")) };
                format!("{}{tag}", clip(&m.text, MAX_ITEM_CHARS))
            })
            .collect();

        let sections: Vec<(&str, Vec<String>)> = vec![
            ("Goals", fact_items(FactKind::Goal)),
            ("Prefers", fact_items(FactKind::Preference)),
            ("Background", fact_items(FactKind::Background)),
            ("Interests", fact_items(FactKind::Interest)),
            ("Misconceptions", misconceptions),
            ("Weak", self.weakest_concepts(now, PER_SECTION)?.iter().map(with_mastery).collect()),
            ("Review", self.review_due(now, PER_SECTION)?.iter().map(name).collect()),
            ("Next", self.ready_to_learn(now, PER_SECTION)?.iter().map(name).collect()),
            ("Strong", self.strongest_concepts(now, PER_SECTION)?.iter().map(with_mastery).collect()),
            ("Notes", fact_items(FactKind::Other)),
        ];

        let max_chars = budget_tokens * 3;
        let mut taken: Vec<Vec<&str>> = vec![Vec::new(); sections.len()];
        let mut used = 0usize;
        for round in 0..PER_SECTION {
            let mut added = false;
            for (i, (label, items)) in sections.iter().enumerate() {
                let Some(item) = items.get(round) else { continue };
                if taken[i].len() != round {
                    continue; // an earlier item in this section didn't fit; keep order
                }
                let item_chars = item.chars().count();
                // "Label: item\n" for the first item, "; item" after.
                let cost = if round == 0 { label.len() + 2 + item_chars + 1 } else { 2 + item_chars };
                if used + cost <= max_chars {
                    used += cost;
                    taken[i].push(item);
                    added = true;
                }
            }
            if !added {
                break;
            }
        }

        let mut out = String::with_capacity(used);
        for ((label, _), items) in sections.iter().zip(&taken) {
            if !items.is_empty() {
                out.push_str(label);
                out.push_str(": ");
                out.push_str(&items.join("; "));
                out.push('\n');
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipping() {
        assert_eq!(clip("short", 10), "short");
        assert_eq!(clip("one two three four five six", 15), "one two three…");
        assert!(clip("a".repeat(100).as_str(), 10).chars().count() <= 10);
    }
}
