//! Declarative widgets, bounded scripts, and interactive lecture playback.
pub mod instance;
pub mod lecture;
pub mod parse;
pub mod resolve;
pub mod sandbox;
pub mod schema;
pub mod spec;
pub mod tokens;
pub mod validate;

pub use instance::{WidgetError, WidgetInstance};
pub use lecture::{Lecture, LecturePlayer, validate_lecture};
pub use rhai;
pub use spec::WidgetSpec;
pub use validate::validate_widget;
