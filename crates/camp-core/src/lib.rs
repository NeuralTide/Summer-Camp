//! Summer Camp's domain core: the course schema, local grading, spaced
//! repetition, progress, and the on-disk store.
//!
//! Everything here is synchronous and UI-free, and reads and writes the same
//! files as the TypeScript app it replaces.

pub mod grading;
pub mod ids;
pub mod progress;
pub mod schema;
pub mod srs;
pub mod store;
pub mod time;
pub mod validate;

pub use grading::{Answer, GradeResult, grade_exercise};
pub use progress::{CourseProgressView, Progress, course_progress, weak_areas};
pub use schema::*;
pub use srs::SrsCard;
pub use store::{AppConfig, ArchivedSource, Store};
pub use validate::{Validate, ValidationError};
