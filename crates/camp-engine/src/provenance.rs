//! Where each paragraph of a lesson came from. Port of the TS route
//! `GET /api/courses/:id/lessons/:lessonId/provenance`.
//!
//! Declared citations win. Only when a lesson has none (written before
//! citations existed, or edited by hand) are its paragraphs matched against the
//! archived sources after the fact, and those matches are marked unverified.

use crate::Engine;
use crate::error::{EngineError, Result};
use camp_core::archive::{CitationKind, grade_support, locate_prose, locate_quote, provenance_key, prose_blocks};
use camp_core::SupportLevel;
use std::collections::{BTreeMap, HashMap, HashSet};

/// One paragraph's source.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockSource {
    /// `provenance_key` of the paragraph.
    pub key: String,
    /// Declared by the author (true) or matched afterwards (false).
    pub verified: bool,
    pub support: SupportLevel,
    pub score: f64,
    pub source_id: String,
    pub source_title: String,
    pub source_url: String,
    /// Byte range in the archive's text to highlight, when it can be found.
    pub highlight: Option<(usize, usize)>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct LessonProvenance {
    /// Best source per paragraph key.
    pub blocks: BTreeMap<String, BlockSource>,
    /// Whether these came from declared citations.
    pub verified: bool,
    /// Paragraphs long enough to need a citation, plus any short cited ones.
    pub prose_count: usize,
}

impl Engine {
    pub fn lesson_provenance(&self, course_id: &str, lesson_id: &str) -> Result<LessonProvenance> {
        let course = self.course(course_id)?;
        let (_, lesson) = course
            .find_lesson(lesson_id)
            .ok_or_else(|| EngineError::not_found("No such lesson in this course."))?;
        let archives = self.store.get_archives(course_id);
        let by_url: HashMap<&str, _> = archives.iter().map(|a| (a.url.as_str(), a)).collect();
        let claims: HashMap<&str, _> = course.claims.iter().map(|c| (c.id.as_str(), c)).collect();
        let prose = prose_blocks(&lesson.notes);
        let prose_by_key: HashMap<String, &String> = prose.iter().map(|p| (provenance_key(p), p)).collect();

        let mut cited: Vec<BlockSource> = lesson
            .citations
            .iter()
            .filter_map(|citation| {
                let claim = claims.get(citation.claim_id.as_str())?;
                let archive = by_url.get(claim.source_url.as_str())?;
                let (support, score) = match (citation.support, citation.score) {
                    (Some(s), Some(score)) => (s, score),
                    _ => match prose_by_key.get(&citation.block) {
                        Some(p) => {
                            let g = grade_support(p, &claim.text, &claim.quote);
                            (g.level, g.score)
                        }
                        None => (SupportLevel::Asserted, 0.0),
                    },
                };
                Some(BlockSource {
                    key: citation.block.clone(),
                    verified: true,
                    support,
                    score,
                    source_id: archive.id.clone(),
                    source_title: archive.title.clone(),
                    source_url: archive.url.clone(),
                    highlight: locate_quote(&archive.text, &claim.quote, None).map(|l| (l.start, l.end)),
                })
            })
            .collect();
        let verified = !cited.is_empty();
        if cited.is_empty() {
            cited = locate_prose(&lesson.notes, &archives)
                .into_iter()
                .map(|hit| BlockSource {
                    key: hit.key,
                    verified: false,
                    support: if hit.kind == CitationKind::Verbatim {
                        SupportLevel::Quoted
                    } else {
                        SupportLevel::Restated
                    },
                    score: hit.score,
                    source_id: hit.source_id,
                    source_title: hit.source_title,
                    source_url: hit.source_url,
                    highlight: Some((hit.start, hit.end)),
                })
                .collect();
        }
        let mut blocks: BTreeMap<String, BlockSource> = BTreeMap::new();
        for block in cited {
            let better = blocks.get(&block.key).is_none_or(|b| block.score > b.score);
            if better {
                blocks.insert(block.key.clone(), block);
            }
        }
        let keys: HashSet<&String> = blocks.keys().collect();
        let prose_count = prose
            .iter()
            .filter(|p| p.chars().count() >= 40 || keys.contains(&provenance_key(p)))
            .count();
        Ok(LessonProvenance { blocks, verified, prose_count })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture_paragraphs_resolve_to_their_states() {
        let dir = tempfile::tempdir().unwrap();
        let engine = Engine::open(dir.path()).unwrap();
        engine.store.update_config(|c| c.dev_mode = true).unwrap();
        let course = engine.create_fixture().unwrap();
        let lesson = &course.units[0].lessons[0];
        let p = engine.lesson_provenance(&course.id, &lesson.id).unwrap();
        assert!(p.verified);
        // Four paragraphs, three cited; the uncited one has no entry.
        assert_eq!(p.prose_count, 4);
        assert_eq!(p.blocks.len(), 3);
        let quoted = p.blocks.values().find(|b| b.support == SupportLevel::Quoted).unwrap();
        assert!(quoted.highlight.is_some(), "the quote is found in the archive");
    }
}
