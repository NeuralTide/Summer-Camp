//! The public data types. Timestamps are ISO strings, as in camp-core.

use serde::{Deserialize, Serialize};

pub type ConceptId = i64;
pub type EvidenceId = i64;
pub type MisconceptionId = i64;
pub type FactId = i64;

macro_rules! string_enum {
    ($(#[$m:meta])* $name:ident { $($(#[$vm:meta])* $variant:ident => $s:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum $name { $($(#[$vm])* $variant),+ }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant),+];
            pub fn as_str(self) -> &'static str {
                match self { $($name::$variant => $s),+ }
            }
            pub fn parse(s: &str) -> Option<Self> {
                match s { $($s => Some($name::$variant),)+ _ => None }
            }
        }
    };
}

string_enum! {
    /// `Topic` nodes come from course, unit and lesson titles; `Concept`
    /// nodes from tags, key points, prerequisites and conversation.
    ConceptKind { Concept => "concept", Topic => "topic" }
}

string_enum! {
    /// `src prerequisite_of dst`: learn `src` first. `src part_of dst`: `src`
    /// is a piece of the larger `dst`. `related_to` is stored once, either way.
    EdgeKind { PrerequisiteOf => "prerequisite_of", PartOf => "part_of", RelatedTo => "related_to" }
}

string_enum! {
    /// Where a concept appeared in a course.
    SourceRole {
        Course => "course",
        Unit => "unit",
        Lesson => "lesson",
        Tag => "tag",
        KeyPoint => "key_point",
        Prerequisite => "prerequisite",
    }
}

string_enum! {
    EvidenceKind {
        /// An answered exercise (replayed from an SRS card, or graded live).
        Exercise => "exercise",
        /// A finished lesson's score.
        LessonResult => "lesson_result",
        /// Something the learner said in conversation that shows understanding (or not).
        Statement => "statement",
        /// "I don't know": an explicit gap.
        Gap => "gap",
        /// The learner's own rating of how well they know something.
        SelfReport => "self_report",
        /// A misconception was observed.
        Misconception => "misconception",
    }
}

impl EvidenceKind {
    /// How many exercise answers one piece of this evidence is worth.
    pub fn default_weight(self) -> f64 {
        match self {
            Self::Exercise | Self::Gap => 1.0,
            Self::LessonResult | Self::Statement | Self::Misconception => 0.5,
            Self::SelfReport => 0.3,
        }
    }
}

string_enum! {
    FactKind {
        Interest => "interest",
        Goal => "goal",
        Background => "background",
        /// How they like to learn, e.g. "prefers visual explanations".
        Preference => "preference",
        Other => "other",
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConceptSource {
    pub course_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub lesson_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub exercise_id: String,
    pub role: SourceRole,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Concept {
    pub id: ConceptId,
    pub key: String,
    pub name: String,
    pub kind: ConceptKind,
    pub description: String,
    pub aliases: Vec<String>,
    pub sources: Vec<ConceptSource>,
    pub user_edited: bool,
    pub has_embedding: bool,
    pub created_at: String,
}

/// A concept with its learner state at a moment in time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConceptView {
    pub id: ConceptId,
    pub name: String,
    pub kind: ConceptKind,
    /// Expected chance of a correct answer now, forgetting included. 0..1.
    pub mastery: f64,
    /// Posterior mean, before forgetting.
    pub mean: f64,
    /// Posterior standard deviation. 0.5 when never seen.
    pub uncertainty: f64,
    pub evidence_count: u32,
    pub interval_days: f64,
    pub last_seen: Option<String>,
    pub next_review: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Edge {
    pub src: ConceptId,
    pub dst: ConceptId,
    pub kind: EdgeKind,
    pub weight: f64,
    /// Why the edge exists, e.g. `course:crs_x:blueprint`, `tutor`, `user`.
    pub provenance: String,
    pub course_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Evidence {
    pub id: EvidenceId,
    pub kind: EvidenceKind,
    pub concepts: Vec<ConceptId>,
    pub score: f64,
    pub weight: f64,
    pub at: String,
    /// Free-form origin, e.g. `progress`, `chat:<session id>`, `user`.
    pub source: String,
    pub course_id: Option<String>,
    pub note: String,
    pub interval_hint: Option<f64>,
    pub misconception_id: Option<MisconceptionId>,
}

/// Evidence to record. Concepts are named; unknown names become new concepts.
#[derive(Debug, Clone, PartialEq)]
pub struct NewEvidence<'a> {
    pub kind: EvidenceKind,
    pub concepts: &'a [&'a str],
    /// 0 (wrong / doesn't know) to 1 (right / knows it).
    pub score: f64,
    /// Defaults to [`EvidenceKind::default_weight`].
    pub weight: Option<f64>,
    pub at: camp_core::time::Instant,
    pub source: &'a str,
    pub course_id: Option<&'a str>,
    pub note: &'a str,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Misconception {
    pub id: MisconceptionId,
    pub text: String,
    pub concepts: Vec<ConceptId>,
    pub source: String,
    pub course_id: Option<String>,
    pub confidence: f64,
    pub evidence_count: u32,
    pub first_seen: String,
    pub last_seen: String,
    pub resolved: bool,
    pub resolved_at: Option<String>,
    pub user_edited: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileFact {
    pub id: FactId,
    pub kind: FactKind,
    pub text: String,
    pub confidence: f64,
    pub source: String,
    pub created_at: String,
    pub updated_at: String,
    /// Set once the learner edits the fact; the tutor no longer overwrites it.
    pub user_edited: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Neighbourhood {
    pub center: ConceptId,
    pub nodes: Vec<ConceptView>,
    pub edges: Vec<Edge>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IngestReport {
    pub concepts: usize,
    pub edges: usize,
    pub evidence: usize,
    /// Cards or lessons whose course or exercise could not be found.
    pub skipped: usize,
}

/// Everything in the graph, for the learner to take away.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Export {
    pub schema_version: i64,
    pub exported_at: String,
    pub concepts: Vec<ExportedConcept>,
    pub edges: Vec<Edge>,
    pub evidence: Vec<Evidence>,
    pub misconceptions: Vec<Misconception>,
    pub profile: Vec<ProfileFact>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportedConcept {
    #[serde(flatten)]
    pub concept: Concept,
    pub state: ConceptView,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub embedding: Option<Vec<f32>>,
}
