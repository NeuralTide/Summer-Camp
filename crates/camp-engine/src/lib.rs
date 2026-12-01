//! Application backend shared by the native UI and its agent-facing MCP server.
pub mod archiver;
pub mod authoring;
pub mod build_config;
pub mod error;
pub mod events;
pub mod fixture;
pub mod grader;
pub mod interview;
pub mod mcp;
pub mod portable;
pub mod prompts;
pub mod provenance;
pub mod sessions;
pub mod standalone;
mod study;

use camp_core::ids::{prefixed_id, slugify};
use camp_core::store::{CourseSummary, Store};
use camp_core::{
    BuildConfig, Course, CourseLevel, CoursePlan, CourseStatus, CurationMode, LessonWrite,
    Validate, time,
};
use error::{EngineError, Result};
use events::{EngineEvent, EventBus};
use sessions::SessionRegistry;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
pub use study::*;

pub struct Engine {
    pub store: Arc<Store>,
    pub events: Arc<EventBus>,
    pub data_dir: PathBuf,
    sessions: Mutex<SessionRegistry>,
    pub(crate) jobs: Mutex<std::collections::BTreeMap<String, authoring::Job>>,
    pub(crate) graph: Mutex<camp_graph::Graph>,
}

impl Engine {
    pub fn open(path: impl AsRef<Path>) -> Result<Arc<Self>> {
        let path = path.as_ref().to_path_buf();
        let store = Arc::new(Store::open(&path)?);
        let graph = camp_graph::Graph::open(path.join(camp_graph::FILE_NAME))
            .map_err(|e| EngineError::internal(e.to_string()))?;
        let engine = Arc::new(Self {
            store,
            events: Arc::new(EventBus::default()),
            data_dir: path,
            sessions: Mutex::new(SessionRegistry::default()),
            jobs: Mutex::new(Default::default()),
            graph: Mutex::new(graph),
        });
        engine.sync_graph()?;
        Ok(engine)
    }
    pub fn course(&self, id: &str) -> Result<Course> {
        self.store
            .get_course(id)
            .ok_or_else(|| EngineError::not_found("Course not found"))
    }
    pub fn changed(&self, course: &Course) {
        self.events.emit(EngineEvent::CourseUpdated {
            course: CourseSummary::from(course),
        });
    }
    pub fn update(&self, id: &str, f: impl FnOnce(&mut Course) -> Result<()>) -> Result<Course> {
        let course = self.store.update_course(id, f)??;
        self.changed(&course);
        Ok(course)
    }
    pub fn create_course(
        &self,
        topic: &str,
        level: CourseLevel,
        config: BuildConfig,
        curation: CurationMode,
    ) -> Result<Course> {
        let topic = topic.trim();
        if !(2..=2000).contains(&topic.chars().count()) {
            return Err(EngineError::invalid(
                "Describe a topic in 2–2000 characters.",
            ));
        }
        let mut config = config;
        config
            .check()
            .map_err(|e| EngineError::validation("build limits", e))?;
        let now = time::iso(time::now());
        let course = Course {
            id: prefixed_id("crs", 10),
            slug: self.store.unique_slug(&slugify(topic, 80)),
            title: topic.chars().take(140).collect(),
            topic: topic.into(),
            description: String::new(),
            level,
            status: CourseStatus::Planning,
            curation,
            build_config: config,
            color: "#769826".into(),
            units: vec![],
            sources: vec![],
            claims: vec![],
            research_notes: String::new(),
            created_at: now.clone(),
            updated_at: now,
            error: None,
            last_build: None,
        };
        let course = self.store.save_course(course)?;
        self.changed(&course);
        Ok(course)
    }
    pub fn plan(&self, id: &str, mut plan: CoursePlan) -> Result<Course> {
        plan.check()
            .map_err(|e| EngineError::validation("course plan", e))?;
        let course = self.course(id)?;
        if course.authored_lessons() > 0 {
            return Err(EngineError::conflict(
                "A course with written lessons cannot be replanned. Create a new course.",
            ));
        }
        let plan = build_config::enforce_build_config(plan, &course.build_config)?;
        self.update(&course.id, |c| {
            c.title = plan.title;
            c.description = plan.description;
            c.level = plan.level;
            c.color = plan.color;
            c.units = build_config::to_stored_units(&plan.units);
            c.sources.extend(plan.sources);
            c.sources.truncate(c.build_config.max_sources as usize);
            c.status = CourseStatus::Authoring;
            Ok(())
        })
    }
    /// Replace a reviewing course's units and sources, as the TS
    /// `PATCH /api/courses/:id/outline` does. Status stays `reviewing`;
    /// approving is a separate build start.
    pub fn save_outline(
        &self,
        id: &str,
        units: Vec<camp_core::PlanUnit>,
        sources: Vec<camp_core::Source>,
    ) -> Result<Course> {
        let course = self.course(id)?;
        if course.status != CourseStatus::Reviewing {
            return Err(EngineError::invalid(format!(
                "Course status is \"{}\", not \"reviewing\" — the outline can't be edited right now.",
                format!("{:?}", course.status).to_lowercase()
            )));
        }
        let mut plan = CoursePlan {
            title: course.title.clone(),
            description: course.description.clone(),
            level: course.level,
            color: course.color.clone(),
            units,
            sources,
        };
        plan.check()
            .map_err(|e| EngineError::validation("outline", e))?;
        let plan = build_config::enforce_build_config(plan, &course.build_config)?;
        self.update(&course.id, |c| {
            c.sources = plan.sources;
            c.units = build_config::to_stored_units(&plan.units);
            Ok(())
        })
    }
    pub fn write_lesson(
        &self,
        id: &str,
        lesson_id: &str,
        mut input: LessonWrite,
    ) -> Result<Course> {
        input
            .check()
            .map_err(|e| EngineError::validation("lesson", e))?;
        let course = self.course(id)?;
        if input.exercises.len() > course.build_config.max_exercises_per_lesson as usize {
            return Err(EngineError::invalid(
                "Too many exercises for this course's limits.",
            ));
        }
        let mut citations = Vec::new();
        for (i, block) in input.blocks.iter().enumerate() {
            let prose = camp_core::prose_blocks(&block.markdown);
            if !course.claims.is_empty()
                && block.cites.is_empty()
                && prose.iter().any(|p| p.chars().count() >= 40)
            {
                return Err(EngineError::invalid(format!(
                    "blocks[{i}] needs a claim citation."
                )));
            }
            for claim_id in &block.cites {
                let claim = course
                    .claims
                    .iter()
                    .find(|c| &c.id == claim_id)
                    .ok_or_else(|| EngineError::invalid(format!("Unknown claim {claim_id}")))?;
                for p in &prose {
                    let support = camp_core::grade_support(p, &claim.text, &claim.quote);
                    citations.push(camp_core::BlockCitation {
                        block: camp_core::provenance_key(p),
                        claim_id: claim_id.clone(),
                        support: Some(support.level),
                        score: Some(support.score),
                    });
                }
            }
        }
        let old = course
            .find_lesson(lesson_id)
            .map(|(_, l)| l.exercises.as_slice())
            .unwrap_or_default();
        let mut reused = std::collections::HashSet::new();
        for ex in &mut input.exercises {
            ex.base.id = old
                .iter()
                .find(|old| {
                    old.base.prompt == ex.base.prompt
                        && old.kind == ex.kind
                        && !reused.contains(&old.base.id)
                })
                .map(|old| old.base.id.clone())
                .unwrap_or_else(|| prefixed_id("exr", 10));
            reused.insert(ex.base.id.clone());
        }
        let notes = input
            .blocks
            .iter()
            .map(|b| b.markdown.trim())
            .collect::<Vec<_>>()
            .join("\n\n");
        self.update(id, |c| {
            let lesson = c
                .find_lesson_mut(lesson_id)
                .ok_or_else(|| EngineError::not_found("Unknown lesson"))?;
            lesson.notes = notes;
            lesson.exercises = input.exercises;
            lesson.citations = citations;
            lesson.authored = true;
            Ok(())
        })
    }
    pub fn delete_course(&self, id: &str) -> Result<()> {
        if self
            .jobs
            .lock()
            .unwrap()
            .values()
            .any(|j| j.course_id == id && j.running)
        {
            return Err(EngineError::conflict(
                "Cancel the active build before deleting this course.",
            ));
        }
        let course = self.course(id)?;
        self.store.update_progress(|p| p.forget_course(&course))?;
        self.store.delete_course(&course.id)?;
        self.graph
            .lock()
            .unwrap()
            .forget_course(&course.id)
            .map_err(|e| EngineError::internal(e.to_string()))?;
        self.events.emit(EngineEvent::CourseDeleted {
            course_id: course.id,
        });
        Ok(())
    }
    pub fn sync_graph(&self) -> Result<()> {
        let courses: Vec<_> = self
            .store
            .list_courses()
            .iter()
            .filter_map(|c| self.store.get_course(&c.id))
            .collect();
        let mut graph = self.graph.lock().unwrap();
        for c in &courses {
            graph
                .ingest_course(c, time::now())
                .map_err(|e| EngineError::internal(e.to_string()))?;
        }
        graph
            .ingest_progress(&self.store.progress(time::now()), &courses, time::now())
            .map_err(|e| EngineError::internal(e.to_string()))?;
        Ok(())
    }
    pub fn graph_summary(&self) -> Result<serde_json::Value> {
        let graph = self.graph.lock().unwrap();
        Ok(
            serde_json::json!({"weak": graph.weakest_concepts(time::now(), 12).map_err(|e| EngineError::internal(e.to_string()))?, "ready": graph.ready_to_learn(time::now(), 12).map_err(|e| EngineError::internal(e.to_string()))?}),
        )
    }
}
