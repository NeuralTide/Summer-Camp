//! Everything the UI reacts to, on one channel.

use std::sync::Mutex;

use camp_core::store::CourseSummary;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BuildPhase {
    Starting,
    Researching,
    Planning,
    Authoring,
    Finishing,
    Done,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Info,
    Tool,
    Text,
    Warn,
    Error,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BuildLogEntry {
    pub at: String,
    pub level: LogLevel,
    pub message: String,
    /// Which authoring worker produced this, for a lane display.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worker: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TutorDeltaKind {
    Reasoning,
    Text,
}

/// Same `type` tags and fields as the TS `AppEvent`, so a JSON consumer of
/// either sees one protocol.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all_fields = "camelCase")]
pub enum EngineEvent {
    #[serde(rename = "course.updated")]
    CourseUpdated { course: CourseSummary },
    #[serde(rename = "course.deleted")]
    CourseDeleted { course_id: String },
    #[serde(rename = "build.started")]
    BuildStarted {
        job_id: String,
        course_id: String,
        driver: String,
    },
    #[serde(rename = "build.log")]
    BuildLog {
        job_id: String,
        course_id: String,
        entry: BuildLogEntry,
    },
    #[serde(rename = "build.progress")]
    BuildProgress {
        job_id: String,
        course_id: String,
        authored: usize,
        total: usize,
        phase: BuildPhase,
    },
    #[serde(rename = "build.finished")]
    BuildFinished {
        job_id: String,
        course_id: String,
        ok: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
    #[serde(rename = "progress.updated")]
    ProgressUpdated,
    /// A model's second opinion on a short answer, arriving after the
    /// heuristic verdict was already returned.
    #[serde(rename = "grade.updated")]
    GradeUpdated {
        exercise_id: String,
        correct: bool,
        score: f64,
        feedback: String,
    },
    /// The tutor, mid-answer. Scoped by a caller-chosen `turn_id` so two views
    /// of the same lesson do not pour their answers into each other. `kind`
    /// separates the model's working-out from the reply it stands behind.
    #[serde(rename = "tutor.delta")]
    TutorDelta {
        turn_id: String,
        kind: TutorDeltaKind,
        text: String,
    },
}

/// Fan-out to any number of subscribers. A subscriber that has gone away is
/// dropped on the next emit rather than stalling the emitter.
#[derive(Default)]
pub struct EventBus {
    subscribers: Mutex<Vec<flume::Sender<EngineEvent>>>,
    recent: Mutex<std::collections::VecDeque<EngineEvent>>,
}

const RECENT: usize = 300;

impl EventBus {
    pub fn subscribe(&self) -> flume::Receiver<EngineEvent> {
        let (tx, rx) = flume::unbounded();
        self.subscribers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(tx);
        rx
    }

    pub fn emit(&self, event: EngineEvent) {
        {
            let mut recent = self.recent.lock().unwrap_or_else(|e| e.into_inner());
            if recent.len() >= RECENT {
                recent.pop_front();
            }
            recent.push_back(event.clone());
        }
        self.subscribers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|tx| tx.send(event.clone()).is_ok());
    }

    /// The last few hundred events, for a view that opens mid-build.
    pub fn recent(&self) -> Vec<EngineEvent> {
        self.recent
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect()
    }
}
