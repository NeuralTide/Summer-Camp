//! The content schema: the contract between the authoring agent and the player.
//!
//! Field names and JSON shapes match the TypeScript `@metaharness/core` schema
//! exactly, so course files written by the Node app load here unchanged and
//! files written here load there.
//!
//! Two design rules keep agent-authored content reliable:
//!
//!  1. Answers are referenced by *literal value*, never by index or id. An LLM
//!     repeating the correct option verbatim is far more reliable than an LLM
//!     counting to the right 0-based index.
//!  2. Every cross-field invariant is checked by [`Validate`], and each failure
//!     names the offending values, so a bad write goes back to the agent as a
//!     specific, fixable error instead of silently producing an ungradable
//!     exercise.

use serde::{Deserialize, Serialize};

use crate::validate::{Issues, Validate};

pub const BLANK_MARKER: &str = "___";
pub const DEFAULT_COLOR: &str = "#769826";

fn default_difficulty() -> u8 {
    2
}
fn default_min_words() -> u32 {
    5
}
fn default_color() -> String {
    DEFAULT_COLOR.to_string()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CodeBlock {
    /// Highlight.js-style language id, e.g. `python`.
    pub language: String,
    pub source: String,
}

/// Fields every exercise carries, whatever its type.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExerciseBase {
    #[serde(default)]
    pub id: String,
    pub prompt: String,
    /// Shown after answering. Explains *why*.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explanation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    #[serde(default = "default_difficulty")]
    pub difficulty: u8,
    /// Concept tags, used for weak-area analysis.
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<CodeBlock>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Blank {
    /// All acceptable spellings. The first is the canonical one.
    pub accepted: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pair {
    pub left: String,
    pub right: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CategorizedItem {
    pub text: String,
    pub category: String,
}

/// The type-specific half of an exercise.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum ExerciseKind {
    /// Choose exactly one correct option.
    MultipleChoice { choices: Vec<String>, answer: String },
    /// Choose every correct option; partial selections are wrong.
    MultiSelect { choices: Vec<String>, answers: Vec<String> },
    TrueFalse { answer: bool },
    /// Prompt contains one `___` per blank.
    FillBlank {
        blanks: Vec<Blank>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        word_bank: Option<Vec<String>>,
    },
    MatchPairs { pairs: Vec<Pair> },
    /// Items listed in the CORRECT order; the player shuffles them.
    OrderSequence { items: Vec<String> },
    Categorize { categories: Vec<String>, items: Vec<CategorizedItem> },
    /// Free text, graded by key-point coverage and optionally a model.
    ShortAnswer {
        key_points: Vec<String>,
        exemplar: String,
        #[serde(default = "default_min_words")]
        min_words: u32,
    },
    /// Self-graded recall card.
    Flashcard { back: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Exercise {
    #[serde(flatten)]
    pub base: ExerciseBase,
    #[serde(flatten)]
    pub kind: ExerciseKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExerciseType {
    MultipleChoice,
    MultiSelect,
    TrueFalse,
    FillBlank,
    MatchPairs,
    OrderSequence,
    Categorize,
    ShortAnswer,
    Flashcard,
}

impl ExerciseType {
    pub const ALL: [ExerciseType; 9] = [
        Self::MultipleChoice,
        Self::MultiSelect,
        Self::TrueFalse,
        Self::FillBlank,
        Self::MatchPairs,
        Self::OrderSequence,
        Self::Categorize,
        Self::ShortAnswer,
        Self::Flashcard,
    ];
}

impl Exercise {
    pub fn id(&self) -> &str {
        &self.base.id
    }

    pub fn exercise_type(&self) -> ExerciseType {
        match self.kind {
            ExerciseKind::MultipleChoice { .. } => ExerciseType::MultipleChoice,
            ExerciseKind::MultiSelect { .. } => ExerciseType::MultiSelect,
            ExerciseKind::TrueFalse { .. } => ExerciseType::TrueFalse,
            ExerciseKind::FillBlank { .. } => ExerciseType::FillBlank,
            ExerciseKind::MatchPairs { .. } => ExerciseType::MatchPairs,
            ExerciseKind::OrderSequence { .. } => ExerciseType::OrderSequence,
            ExerciseKind::Categorize { .. } => ExerciseType::Categorize,
            ExerciseKind::ShortAnswer { .. } => ExerciseType::ShortAnswer,
            ExerciseKind::Flashcard { .. } => ExerciseType::Flashcard,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LessonKind {
    #[default]
    Concept,
    Practice,
    Checkpoint,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SupportLevel {
    Quoted,
    Restated,
    Asserted,
}

/// Which claim backs which block of a lesson's notes.
///
/// The grade fields are optional rather than defaulted on purpose: absent
/// means *nobody measured this*, which is not the same as measuring it and
/// finding nothing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockCitation {
    /// provenanceKey of the block, derived by the app, never sent by an agent.
    pub block: String,
    pub claim_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub support: Option<SupportLevel>,
    /// Fraction of the block's significant words found in the cited material.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score: Option<f64>,
}

/// Planning-pass guidance for the later, isolated lesson-authoring pass.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Blueprint {
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub key_points: Vec<String>,
    #[serde(default)]
    pub prerequisites: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Lesson {
    #[serde(default)]
    pub id: String,
    pub title: String,
    /// One sentence: what the learner can do afterwards.
    pub objective: String,
    #[serde(default)]
    pub kind: LessonKind,
    #[serde(default)]
    pub blueprint: Blueprint,
    /// Markdown taught before the exercises. Supports `$math$` and code fences.
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub exercises: Vec<Exercise>,
    #[serde(default)]
    pub citations: Vec<BlockCitation>,
    /// False while the lesson is still a planned stub.
    #[serde(default)]
    pub authored: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Unit {
    #[serde(default)]
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub lessons: Vec<Lesson>,
}

/// One fact, tied to the exact words in a source that support it.
///
/// `text` is the agent's own phrasing; `quote` is the span from the archived
/// page it is answerable to. The quote is checked against the archive before
/// the claim is accepted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Claim {
    #[serde(default)]
    pub id: String,
    pub text: String,
    pub source_url: String,
    pub quote: String,
    /// The archive passage containing the quote, when available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passage_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Source {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CourseStatus {
    #[default]
    Planning,
    /// Full skeleton, nothing authored, waiting on the learner to approve the outline.
    Reviewing,
    Authoring,
    Ready,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CourseLevel {
    #[default]
    Beginner,
    Intermediate,
    Advanced,
}

/// How much of the build the agent does unsupervised.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CurationMode {
    #[default]
    Auto,
    Review,
    Manual,
}

/// Hard, enforced limits on a build, checked wherever course content is written.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BuildConfig {
    pub max_units: u32,
    pub max_lessons_per_unit: u32,
    /// 0 disables research citations entirely.
    pub max_sources: u32,
    pub max_exercises_per_lesson: u32,
    /// Skip web search during planning and author from model knowledge alone.
    pub skip_research: bool,
}

impl Default for BuildConfig {
    fn default() -> Self {
        Self {
            max_units: 6,
            max_lessons_per_unit: 6,
            max_sources: 8,
            max_exercises_per_lesson: 8,
            skip_research: false,
        }
    }
}

/// What the last build actually accomplished: lessons deliberately left for
/// later (`deferred`) versus lessons lost to a failure.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildOutcome {
    pub finished_at: String,
    #[serde(default)]
    pub written: u32,
    #[serde(default)]
    pub total: u32,
    #[serde(default)]
    pub deferred: u32,
    #[serde(default = "default_true")]
    pub ok: bool,
    #[serde(default)]
    pub detail: String,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Course {
    pub id: String,
    pub slug: String,
    pub title: String,
    /// The learner's original request, verbatim.
    pub topic: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub level: CourseLevel,
    #[serde(default)]
    pub status: CourseStatus,
    #[serde(default)]
    pub curation: CurationMode,
    #[serde(default)]
    pub build_config: BuildConfig,
    /// Hex accent colour driving the whole course theme.
    #[serde(default = "default_color")]
    pub color: String,
    #[serde(default)]
    pub units: Vec<Unit>,
    #[serde(default)]
    pub sources: Vec<Source>,
    #[serde(default)]
    pub claims: Vec<Claim>,
    #[serde(default)]
    pub research_notes: String,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_build: Option<BuildOutcome>,
}

/// One entry of [`Course::lesson_sequence`].
#[derive(Debug, Clone, Copy)]
pub struct SequencedLesson<'a> {
    pub unit: &'a Unit,
    pub unit_index: usize,
    pub lesson: &'a Lesson,
    pub lesson_index: usize,
    pub global_index: usize,
}

impl Course {
    pub fn total_lessons(&self) -> usize {
        self.units.iter().map(|u| u.lessons.len()).sum()
    }

    pub fn authored_lessons(&self) -> usize {
        self.units.iter().flat_map(|u| &u.lessons).filter(|l| l.authored).count()
    }

    /// Lessons the last build was supposed to write and didn't. Without a
    /// recorded outcome we cannot tell lost from deferred, so assume nothing is lost.
    pub fn lost_lessons(&self) -> usize {
        let Some(last) = &self.last_build else { return 0 };
        let unwritten = self.total_lessons() - self.authored_lessons();
        unwritten.saturating_sub(last.deferred as usize)
    }

    pub fn find_lesson(&self, lesson_id: &str) -> Option<(&Unit, &Lesson)> {
        self.units
            .iter()
            .find_map(|u| u.lessons.iter().find(|l| l.id == lesson_id).map(|l| (u, l)))
    }

    pub fn find_lesson_mut(&mut self, lesson_id: &str) -> Option<&mut Lesson> {
        self.units.iter_mut().flat_map(|u| u.lessons.iter_mut()).find(|l| l.id == lesson_id)
    }

    /// Flat, ordered list of every lesson with its unit context.
    pub fn lesson_sequence(&self) -> Vec<SequencedLesson<'_>> {
        let mut out = Vec::with_capacity(self.total_lessons());
        for (unit_index, unit) in self.units.iter().enumerate() {
            for (lesson_index, lesson) in unit.lessons.iter().enumerate() {
                let global_index = out.len();
                out.push(SequencedLesson { unit, unit_index, lesson, lesson_index, global_index });
            }
        }
        out
    }
}

/* ------------------------------------------------------------------ */
/* Authoring input shapes (what the agent's tools accept)              */
/* ------------------------------------------------------------------ */

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanLesson {
    pub title: String,
    pub objective: String,
    #[serde(default)]
    pub kind: LessonKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blueprint: Option<Blueprint>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanUnit {
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub lessons: Vec<PlanLesson>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoursePlan {
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub level: CourseLevel,
    #[serde(default = "default_color")]
    pub color: String,
    pub units: Vec<PlanUnit>,
    #[serde(default)]
    pub sources: Vec<Source>,
}

/// A lesson arrives as blocks rather than one markdown string, so citations
/// can attach to something smaller than the whole lesson.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LessonBlock {
    pub markdown: String,
    /// Claim ids that back this block.
    #[serde(default)]
    pub cites: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LessonWrite {
    pub blocks: Vec<LessonBlock>,
    pub exercises: Vec<Exercise>,
}

/* ------------------------------------------------------------------ */
/* Validation                                                          */
/* ------------------------------------------------------------------ */

fn json(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_default()
}

fn json_list(items: &[String]) -> String {
    serde_json::to_string(items).unwrap_or_default()
}

fn has_duplicates(items: &[String]) -> bool {
    let mut seen = std::collections::HashSet::with_capacity(items.len());
    !items.iter().all(|i| seen.insert(i))
}

impl Validate for ExerciseBase {
    fn validate(&mut self, v: &mut Issues) {
        v.text("prompt", "prompt", &mut self.prompt, 2000);
        v.opt_text_max("explanation", &mut self.explanation, 1200);
        v.opt_text_max("hint", &mut self.hint, 400);
        v.range("difficulty", self.difficulty as i64, 1, 3);
        v.texts("tags", "tag", &mut self.tags, 60);
        if let Some(code) = &mut self.code {
            v.at("code", |v| {
                v.text("language", "code.language", &mut code.language, 30);
                v.text("source", "code.source", &mut code.source, 4000);
            });
        }
    }
}

impl Validate for Exercise {
    fn validate(&mut self, v: &mut Issues) {
        self.base.validate(v);
        let prompt = self.base.prompt.clone();
        match &mut self.kind {
            ExerciseKind::MultipleChoice { choices, answer } => {
                v.len("choices", choices.len(), 2, 6);
                v.texts("choices", "choice", choices, 400);
                v.text("answer", "answer", answer, 400);
                if !choices.contains(answer) {
                    v.issue("answer", format!("answer {} is not one of choices {}", json(answer), json_list(choices)));
                }
                if has_duplicates(choices) {
                    v.issue("choices", "choices must be unique");
                }
            }
            ExerciseKind::MultiSelect { choices, answers } => {
                v.len("choices", choices.len(), 3, 8);
                v.texts("choices", "choice", choices, 400);
                v.len("answers", answers.len(), 1, usize::MAX);
                v.texts("answers", "answer", answers, 400);
                for a in answers.iter() {
                    if !choices.contains(a) {
                        v.issue("answers", format!("answer {} is not one of choices {}", json(a), json_list(choices)));
                    }
                }
                if answers.len() == choices.len() {
                    v.issue("answers", "at least one choice must be incorrect, otherwise the exercise is trivial");
                }
            }
            ExerciseKind::TrueFalse { .. } => {}
            ExerciseKind::Flashcard { back } => v.text("back", "back", back, 1200),
            ExerciseKind::FillBlank { blanks, word_bank } => {
                v.len("blanks", blanks.len(), 1, 4);
                for (i, blank) in blanks.iter_mut().enumerate() {
                    v.at("blanks", |v| {
                        v.at(i, |v| {
                            v.len("accepted", blank.accepted.len(), 1, usize::MAX);
                            v.texts("accepted", "accepted answer", &mut blank.accepted, 200);
                        })
                    });
                }
                let markers = prompt.matches(BLANK_MARKER).count();
                if markers != blanks.len() {
                    v.issue(
                        "prompt",
                        format!(
                            "prompt contains {markers} \"{BLANK_MARKER}\" marker(s) but {} blank(s) were defined; they must match",
                            blanks.len()
                        ),
                    );
                }
                if let Some(bank) = word_bank {
                    v.len("wordBank", bank.len(), 0, 10);
                    v.texts("wordBank", "word", bank, 200);
                    for blank in blanks.iter() {
                        let Some(canonical) = blank.accepted.first() else { continue };
                        if !bank.iter().any(|w| w.to_lowercase() == canonical.to_lowercase()) {
                            v.issue("wordBank", format!("wordBank is missing the canonical answer {}", json(canonical)));
                        }
                    }
                    if bank.len() <= blanks.len() {
                        v.issue("wordBank", "wordBank needs at least one distractor beyond the correct answers");
                    }
                }
            }
            ExerciseKind::MatchPairs { pairs } => {
                v.len("pairs", pairs.len(), 3, 6);
                for (i, pair) in pairs.iter_mut().enumerate() {
                    v.at("pairs", |v| {
                        v.at(i, |v| {
                            v.text("left", "pair.left", &mut pair.left, 200);
                            v.text("right", "pair.right", &mut pair.right, 200);
                        })
                    });
                }
                let lefts: Vec<String> = pairs.iter().map(|p| p.left.clone()).collect();
                let rights: Vec<String> = pairs.iter().map(|p| p.right.clone()).collect();
                if has_duplicates(&lefts) || has_duplicates(&rights) {
                    v.issue("pairs", "every left and every right value must be unique, otherwise matching is ambiguous");
                }
            }
            ExerciseKind::OrderSequence { items } => {
                v.len("items", items.len(), 3, 7);
                v.texts("items", "item", items, 300);
                if has_duplicates(items) {
                    v.issue("items", "items must be unique");
                }
            }
            ExerciseKind::Categorize { categories, items } => {
                v.len("categories", categories.len(), 2, 4);
                v.texts("categories", "category", categories, 80);
                v.len("items", items.len(), 4, 10);
                for (i, item) in items.iter_mut().enumerate() {
                    v.at("items", |v| {
                        v.at(i, |v| {
                            v.text("text", "item.text", &mut item.text, 200);
                            v.text("category", "item.category", &mut item.category, 80);
                        })
                    });
                }
                for item in items.iter() {
                    if !categories.contains(&item.category) {
                        v.issue(
                            "items",
                            format!(
                                "item {} has category {} which is not in {}",
                                json(&item.text),
                                json(&item.category),
                                json_list(categories)
                            ),
                        );
                    }
                }
                for c in categories.iter() {
                    if !items.iter().any(|i| &i.category == c) {
                        v.issue("categories", format!("category {} has no items; every category needs at least one", json(c)));
                    }
                }
            }
            ExerciseKind::ShortAnswer { key_points, exemplar, min_words } => {
                v.len("keyPoints", key_points.len(), 1, 5);
                v.texts("keyPoints", "key point", key_points, 300);
                v.text("exemplar", "exemplar", exemplar, 1500);
                v.range("minWords", *min_words as i64, 1, 200);
            }
        }
    }
}

impl Validate for Blueprint {
    fn validate(&mut self, v: &mut Issues) {
        v.text_max("summary", &mut self.summary, 1000);
        v.len("keyPoints", self.key_points.len(), 0, 10);
        v.texts("keyPoints", "blueprint.keyPoint", &mut self.key_points, 240);
        v.len("prerequisites", self.prerequisites.len(), 0, 10);
        v.texts("prerequisites", "blueprint.prerequisite", &mut self.prerequisites, 160);
    }
}

impl Validate for Lesson {
    fn validate(&mut self, v: &mut Issues) {
        v.text("title", "lesson.title", &mut self.title, 120);
        v.text("objective", "lesson.objective", &mut self.objective, 400);
        v.at("blueprint", |v| self.blueprint.validate(v));
        v.max_chars("notes", &self.notes, 8000);
        v.each("exercises", &mut self.exercises);
        for (i, c) in self.citations.iter().enumerate() {
            if let Some(score) = c.score {
                v.at("citations", |v| v.at(i, |v| v.range_f("score", score, 0.0, 1.0)));
            }
        }
    }
}

impl Validate for Unit {
    fn validate(&mut self, v: &mut Issues) {
        v.text("title", "unit.title", &mut self.title, 120);
        v.text_max("description", &mut self.description, 600);
        v.len("lessons", self.lessons.len(), 1, usize::MAX);
        v.each("lessons", &mut self.lessons);
    }
}

impl Validate for Claim {
    fn validate(&mut self, v: &mut Issues) {
        v.text("text", "claim.text", &mut self.text, 600);
        if self.quote.chars().count() < 20 {
            v.issue("quote", "A quote needs to be long enough to identify — 20 characters or more.");
        }
        v.max_chars("quote", &self.quote, 600);
    }
}

impl Validate for Source {
    fn validate(&mut self, v: &mut Issues) {
        v.text("title", "source.title", &mut self.title, 300);
        if let Some(url) = &self.url
            && !looks_like_url(url) {
                v.issue("url", "Invalid url");
            }
        if let Some(note) = &self.note {
            v.max_chars("note", note, 600);
        }
    }
}

fn looks_like_url(s: &str) -> bool {
    match s.split_once("://") {
        Some((scheme, rest)) => {
            !scheme.is_empty()
                && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
                && !rest.is_empty()
        }
        None => false,
    }
}

fn is_hex_color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].chars().all(|c| c.is_ascii_hexdigit())
}

impl Validate for BuildConfig {
    fn validate(&mut self, v: &mut Issues) {
        v.range("maxUnits", self.max_units as i64, 1, 8);
        v.range("maxLessonsPerUnit", self.max_lessons_per_unit as i64, 1, 8);
        v.range("maxSources", self.max_sources as i64, 0, 20);
        v.range("maxExercisesPerLesson", self.max_exercises_per_lesson as i64, 3, 12);
    }
}

impl Validate for Course {
    fn validate(&mut self, v: &mut Issues) {
        v.text("title", "course.title", &mut self.title, 140);
        v.text("topic", "course.topic", &mut self.topic, 300);
        v.text_max("description", &mut self.description, 1200);
        v.at("buildConfig", |v| self.build_config.validate(v));
        if !is_hex_color(&self.color) {
            v.issue("color", "Invalid");
        }
        v.each("units", &mut self.units);
        v.each("sources", &mut self.sources);
        v.each("claims", &mut self.claims);
        v.max_chars("researchNotes", &self.research_notes, 20000);
    }
}

impl Validate for PlanLesson {
    fn validate(&mut self, v: &mut Issues) {
        v.text("title", "lesson.title", &mut self.title, 120);
        v.text("objective", "lesson.objective", &mut self.objective, 400);
        if let Some(bp) = &mut self.blueprint {
            v.at("blueprint", |v| {
                v.text("summary", "blueprint.summary", &mut bp.summary, 1000);
                v.len("keyPoints", bp.key_points.len(), 2, 10);
                v.texts("keyPoints", "blueprint.keyPoint", &mut bp.key_points, 240);
                v.len("prerequisites", bp.prerequisites.len(), 0, 10);
                v.texts("prerequisites", "blueprint.prerequisite", &mut bp.prerequisites, 160);
            });
        }
    }
}

impl Validate for PlanUnit {
    fn validate(&mut self, v: &mut Issues) {
        v.text("title", "unit.title", &mut self.title, 120);
        v.text_max("description", &mut self.description, 600);
        v.len("lessons", self.lessons.len(), 1, 8);
        v.each("lessons", &mut self.lessons);
    }
}

impl Validate for CoursePlan {
    fn validate(&mut self, v: &mut Issues) {
        v.text("title", "course.title", &mut self.title, 140);
        v.text_max("description", &mut self.description, 1200);
        if !is_hex_color(&self.color) {
            v.issue("color", "Invalid");
        }
        v.len("units", self.units.len(), 1, 8);
        v.each("units", &mut self.units);
        v.each("sources", &mut self.sources);
    }
}

impl Validate for LessonWrite {
    fn validate(&mut self, v: &mut Issues) {
        v.len("blocks", self.blocks.len(), 1, 30);
        for (i, block) in self.blocks.iter_mut().enumerate() {
            v.at("blocks", |v| v.at(i, |v| v.text("markdown", "block.markdown", &mut block.markdown, 2000)));
        }
        v.len("exercises", self.exercises.len(), 3, 12);
        v.each("exercises", &mut self.exercises);
    }
}
