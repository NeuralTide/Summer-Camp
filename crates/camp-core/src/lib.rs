//! Summer Camp's domain core: the course schema, local grading, spaced
//! repetition, progress, and the on-disk store.
//!
//! Everything here is synchronous and UI-free, and reads and writes the same
//! files as the TypeScript app it replaces.

pub mod archive;
pub mod grading;
pub mod ids;
pub mod progress;
pub mod schema;
pub mod session;
pub mod srs;
pub mod store;
pub mod time;
pub mod validate;

pub use archive::{
    ArchivedSource, BlockProvenance, CitationKind, CitationSupport, Passage, PreparedDocument,
    QuoteLocation, extract_text, grade_support, locate_prose, locate_quote, prepare_document,
    prose_blocks, provenance_key,
};
pub use grading::{Answer, GradeResult, grade_exercise};
pub use progress::{CourseProgressView, Progress, course_progress, weak_areas};
pub use schema::*;
pub use session::{
    PlayableExercise, PlayableKind, PracticeOptions, QuizMode, QuizOptions, SeededRandom, Session,
    SessionKind, build_lesson_session, build_practice_session, build_quiz_session,
};
pub use srs::SrsCard;
pub use store::{AppConfig, Store};
pub use validate::{Validate, ValidationError};
