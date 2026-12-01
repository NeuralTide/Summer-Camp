//! Incremental, cancellable authoring using the user's installed agent CLI.
use crate::{
    Engine,
    error::{EngineError, Result},
    events::{BuildLogEntry, EngineEvent, LogLevel},
    mcp::Endpoint,
    prompts,
};
use camp_core::{CourseStatus, CurationMode, time};
use camp_harness::{CancellationToken, DriverRegistry, HarnessEvent, McpServerSpec, RunOptions};
use serde::Serialize;
use std::{collections::BTreeMap, path::PathBuf, sync::Arc, time::Duration};

/// Per-request choices that override the saved config, like the TS
/// builder's `driver`/`model`/`effort` request fields. `None` keeps the
/// config value; `Some("")` asks for the CLI's own default.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RunOverrides {
    pub driver: Option<String>,
    pub model: Option<String>,
    pub effort: Option<String>,
}

impl RunOverrides {
    fn driver(&self, config: &camp_core::AppConfig) -> String {
        self.driver.clone().unwrap_or_else(|| config.driver.clone())
    }
    fn model(&self, config: &camp_core::AppConfig) -> String {
        self.model.clone().unwrap_or_else(|| config.model.clone())
    }
    fn effort(&self, config: &camp_core::AppConfig) -> String {
        self.effort.clone().unwrap_or_else(|| config.effort.clone())
    }
}

/// Receives each piece of an agent's reply text as it arrives.
pub type TextSink = Arc<dyn Fn(&str) + Send + Sync>;

#[derive(Clone, Serialize)]
pub struct Job {
    pub id: String,
    pub course_id: String,
    pub running: bool,
    pub error: Option<String>,
    #[serde(skip)]
    pub cancel: CancellationToken,
    #[serde(skip)]
    pub overrides: RunOverrides,
}
impl Engine {
    pub fn jobs(&self) -> Vec<Job> {
        self.jobs.lock().unwrap().values().cloned().collect()
    }
    pub fn cancel_job(&self, id: &str) {
        if let Some(job) = self.jobs.lock().unwrap().get(id) {
            job.cancel.cancel();
        }
    }
    pub fn start_build(
        self: &Arc<Self>,
        course_id: &str,
        lesson_id: Option<String>,
        all: bool,
    ) -> Result<String> {
        self.start_build_focused(course_id, lesson_id, all, None, RunOverrides::default())
    }
    /// As [`Self::start_build`], with the learner's optional steer for the
    /// planning stage ("focus on the maths"). Like the TS builder, the focus
    /// belongs to this build request and is not stored on the course.
    pub fn start_build_focused(
        self: &Arc<Self>,
        course_id: &str,
        lesson_id: Option<String>,
        all: bool,
        focus: Option<String>,
        overrides: RunOverrides,
    ) -> Result<String> {
        let course = self.course(course_id)?;
        if let Some(id) = &lesson_id
            && course.find_lesson(id).is_none() {
                return Err(EngineError::not_found("Unknown lesson"));
            }
        let mut jobs = self.jobs.lock().unwrap();
        if jobs.values().any(|j| j.course_id == course.id && j.running) {
            return Err(EngineError::conflict(
                "A build is already running for this course.",
            ));
        }
        let id = camp_core::ids::prefixed_id("job", 12);
        let cancel = CancellationToken::new();
        jobs.insert(
            id.clone(),
            Job {
                id: id.clone(),
                course_id: course.id.clone(),
                running: true,
                error: None,
                cancel: cancel.clone(),
                overrides,
            },
        );
        drop(jobs);
        let engine = self.clone();
        let job_id = id.clone();
        tokio::spawn(async move {
            let outcome = engine
                .build(&job_id, &course.id, lesson_id, all, focus, cancel.clone())
                .await;
            let error = outcome.err().map(|e| e.to_string());
            if let Some(job) = engine.jobs.lock().unwrap().get_mut(&job_id) {
                job.running = false;
                job.error = error.clone();
            }
            if let Some(ref error) = error {
                let _ = engine.update(&course.id, |c| {
                    c.status = CourseStatus::Failed;
                    c.error = Some(error.clone());
                    Ok(())
                });
            }
            engine.events.emit(EngineEvent::BuildFinished {
                job_id,
                course_id: course.id,
                ok: error.is_none(),
                error,
            });
        });
        Ok(id)
    }
    async fn build(
        self: &Arc<Self>,
        job: &str,
        id: &str,
        target: Option<String>,
        all: bool,
        focus: Option<String>,
        cancel: CancellationToken,
    ) -> Result<()> {
        let config = self.store.config();
        let overrides = self.job_overrides(job);
        let registry = DriverRegistry::new(&config.custom_command);
        let (driver, status) = registry
            .resolve(&overrides.driver(&config), true)
            .await
            .map_err(|e| EngineError::invalid(e.to_string()))?;
        self.events.emit(EngineEvent::BuildStarted {
            job_id: job.into(),
            course_id: id.into(),
            driver: status.name,
        });
        let course = self.course(id)?;
        if course.units.is_empty() {
            let prompt = prompts::research_and_plan_prompt(&prompts::ResearchPromptInput {
                course_id: id,
                topic: &course.topic,
                level: course.level,
                focus: focus.as_deref(),
                has_web_search: driver.id() == "claude"
                    && !course.build_config.skip_research
                    && course.build_config.max_sources > 0,
                build_config: &course.build_config,
            });
            self.agent_run(driver.clone(), job, id, None, prompt, cancel.clone())
                .await?;
            if self.course(id)?.units.is_empty() {
                return Err(EngineError::invalid(
                    "Agent exited without saving a plan. Retry the build.",
                ));
            }
            if course.curation != CurationMode::Auto {
                self.update(id, |c| {
                    c.status = CourseStatus::Reviewing;
                    c.error = None;
                    Ok(())
                })?;
                return Ok(());
            }
        }
        self.update(id, |c| {
            c.status = CourseStatus::Authoring;
            c.error = None;
            Ok(())
        })?;
        loop {
            if cancel.is_cancelled() {
                return Err(EngineError::conflict(
                    "Build cancelled. Saved lessons are preserved.",
                ));
            }
            let course = self.course(id)?;
            let next = if let Some(ref target) = target {
                course
                    .find_lesson(target)
                    .filter(|(_, l)| !l.authored)
                    .map(|(_, l)| l.id.clone())
            } else {
                course
                    .lesson_sequence()
                    .iter()
                    .find(|e| !e.lesson.authored)
                    .map(|e| e.lesson.id.clone())
            };
            let Some(next) = next else { break };
            let prompt = prompts::author_lesson_prompt(&course, &next)
                .ok_or_else(|| EngineError::not_found("Lesson missing"))?;
            self.agent_run(
                driver.clone(),
                job,
                id,
                Some(next.clone()),
                prompt,
                cancel.clone(),
            )
            .await?;
            if !self
                .course(id)?
                .find_lesson(&next)
                .is_some_and(|(_, l)| l.authored)
            {
                return Err(EngineError::invalid(
                    "Agent exited without writing the assigned lesson. Retry to continue.",
                ));
            }
            if !all || target.is_some() {
                break;
            }
        }
        self.update(id, |c| {
            c.status = CourseStatus::Ready;
            c.error = None;
            c.last_build = Some(camp_core::BuildOutcome {
                finished_at: time::iso(time::now()),
                written: c.authored_lessons() as u32,
                total: c.total_lessons() as u32,
                deferred: (c.total_lessons() - c.authored_lessons()) as u32,
                ok: true,
                detail: "Remaining lessons are generated on demand.".into(),
            });
            Ok(())
        })?;
        self.sync_graph()?;
        Ok(())
    }
    async fn agent_run(
        self: &Arc<Self>,
        driver: Arc<dyn camp_harness::Driver>,
        job: &str,
        id: &str,
        lesson: Option<String>,
        prompt: String,
        cancel: CancellationToken,
    ) -> Result<String> {
        let endpoint = Endpoint::start(self.clone(), id, lesson.clone()).await?;
        let exe = persistent_exe().map_err(|e| EngineError::internal(e.to_string()))?;
        let mut env = BTreeMap::new();
        env.insert("SUMMER_CAMP_RPC".into(), endpoint.url.clone());
        env.insert("SUMMER_CAMP_TOKEN".into(), endpoint.token.clone());
        let servers = BTreeMap::from([(
            prompts::MCP_SERVER_NAME.into(),
            McpServerSpec {
                command: exe.to_string_lossy().into(),
                args: vec!["mcp".into()],
                env: Some(env),
            },
        )]);
        let workspace = self
            .data_dir
            .join("runs")
            .join(job)
            .join(lesson.as_deref().unwrap_or("plan"));
        let cwd = camp_harness::prepare_workspace(&workspace, driver.id(), &servers)
            .map_err(|e| EngineError::internal(e.to_string()))?;
        let events = self.events.clone();
        let job_id = job.to_string();
        let course_id = id.to_string();
        let on_event = Arc::new(move |event: &HarnessEvent| {
            let (level, message) = match event {
                HarnessEvent::Text { text } => (LogLevel::Text, text.clone()),
                HarnessEvent::Tool { name, .. } => (LogLevel::Tool, name.clone()),
                HarnessEvent::Error { message } => (LogLevel::Error, message.clone()),
                HarnessEvent::Stderr { text } => (LogLevel::Warn, text.clone()),
                _ => return,
            };
            events.emit(EngineEvent::BuildLog {
                job_id: job_id.clone(),
                course_id: course_id.clone(),
                entry: BuildLogEntry {
                    at: time::iso(time::now()),
                    level,
                    message,
                    worker: None,
                },
            });
        });
        let config = self.store.config();
        let overrides = self.job_overrides(job);
        let result = driver
            .run(RunOptions {
                prompt,
                system_prompt: Some(prompts::AUTHOR_SYSTEM_PROMPT.into()),
                model: overrides.model(&config),
                effort: overrides.effort(&config),
                cwd: Some(cwd),
                mcp_servers: servers,
                allowed_tools: prompts::allowed_tools_for(
                    if lesson.is_some() {
                        prompts::Stage::Author
                    } else {
                        prompts::Stage::Plan
                    },
                    driver.id() == "claude",
                ),
                timeout: Some(Duration::from_secs(20 * 60)),
                cancel: Some(cancel),
                on_event: Some(on_event),
            })
            .await;
        drop(endpoint);
        if result.ok {
            Ok(result.text)
        } else {
            Err(EngineError::invalid(result.error.unwrap_or_else(|| {
                format!("Agent exited {:?}", result.exit_code)
            })))
        }
    }
    pub async fn revise(
        self: &Arc<Self>,
        id: &str,
        lesson_id: &str,
        objection: &str,
    ) -> Result<String> {
        if objection.trim().is_empty() {
            return Err(EngineError::invalid("Describe the problem first."));
        }
        let course = self.course(id)?;
        let (unit, lesson) = course
            .find_lesson(lesson_id)
            .ok_or_else(|| EngineError::not_found("Lesson missing"))?;
        let config = self.store.config();
        let (driver, _) = DriverRegistry::new(&config.custom_command)
            .resolve(&config.driver, true)
            .await
            .map_err(|e| EngineError::invalid(e.to_string()))?;
        let prompt = prompts::revise_lesson_prompt(&prompts::ReviseLessonPromptInput {
            course: &course,
            unit_title: &unit.title,
            lesson,
            objection,
            has_web_search: driver.id() == "claude",
        });
        let job = camp_core::ids::prefixed_id("rev", 12);
        let cancel = CancellationToken::new();
        {
            let mut jobs = self.jobs.lock().unwrap();
            if jobs.values().any(|j| j.course_id == id && j.running) {
                return Err(EngineError::conflict(
                    "Wait for this course's build to finish before revising.",
                ));
            }
            jobs.insert(
                job.clone(),
                Job {
                    id: job.clone(),
                    course_id: id.into(),
                    running: true,
                    error: None,
                    cancel: cancel.clone(),
                    overrides: RunOverrides::default(),
                },
            );
        }
        let result = self
            .agent_run(driver, &job, id, Some(lesson_id.into()), prompt, cancel)
            .await;
        if let Some(job) = self.jobs.lock().unwrap().get_mut(&job) {
            job.running = false;
            job.error = result.as_ref().err().map(|e| e.to_string());
        }
        result
    }
    fn job_overrides(&self, job: &str) -> RunOverrides {
        self.jobs
            .lock()
            .unwrap()
            .get(job)
            .map(|j| j.overrides.clone())
            .unwrap_or_default()
    }

    /// One turn of the setup interview, as `Builder.interview` in the TS.
    ///
    /// No MCP and no tools: this agent is talking, not writing, and the course
    /// does not exist yet. MCP support is still required when resolving,
    /// because the driver picked here authors the course afterwards; better
    /// to fail during the conversation than after it.
    pub async fn interview(
        &self,
        turns: &[prompts::ChatTurn],
        overrides: &RunOverrides,
        cancel: CancellationToken,
    ) -> Result<crate::interview::InterviewReply> {
        let config = self.store.config();
        let (driver, _) = DriverRegistry::new(&config.custom_command)
            .resolve(&overrides.driver(&config), true)
            .await
            .map_err(|e| EngineError::invalid(e.to_string()))?;
        let result = driver
            .run(RunOptions {
                prompt: prompts::chat_reply_prompt(turns),
                system_prompt: Some(prompts::INTERVIEW_SYSTEM_PROMPT.into()),
                model: overrides.model(&config),
                effort: overrides.effort(&config),
                allowed_tools: vec![],
                // Short, because someone is sitting there waiting.
                timeout: Some(Duration::from_secs(90)),
                cancel: Some(cancel),
                ..Default::default()
            })
            .await;
        if result.ok {
            Ok(crate::interview::parse_control_block(&result.text))
        } else {
            Err(EngineError::invalid(result.error.unwrap_or_else(|| {
                format!("{} failed to reply.", driver.id())
            })))
        }
    }

    pub async fn reply(
        &self,
        prompt: String,
        system: Option<String>,
        cancel: CancellationToken,
    ) -> Result<String> {
        self.reply_streaming(prompt, system, cancel, None).await
    }

    /// [`Self::reply`], calling `on_text` with each piece of reply text as the
    /// agent writes it, so the learner sees the answer forming.
    pub async fn reply_streaming(
        &self,
        prompt: String,
        system: Option<String>,
        cancel: CancellationToken,
        on_text: Option<TextSink>,
    ) -> Result<String> {
        let config = self.store.config();
        let (driver, _) = DriverRegistry::new(&config.custom_command)
            .resolve(&config.driver, false)
            .await
            .map_err(|e| EngineError::invalid(e.to_string()))?;
        let result = driver
            .run(RunOptions {
                prompt,
                system_prompt: system,
                model: config.model,
                effort: config.effort,
                timeout: Some(Duration::from_secs(180)),
                cancel: Some(cancel),
                on_event: on_text.map(|f| {
                    Arc::new(move |e: &HarnessEvent| {
                        if let HarnessEvent::Text { text } = e {
                            f(text)
                        }
                    }) as camp_harness::EventSink
                }),
                ..Default::default()
            })
            .await;
        if result.ok {
            Ok(result.text)
        } else {
            Err(EngineError::invalid(
                result.error.unwrap_or_else(|| "Agent failed".into()),
            ))
        }
    }
}
/// Paths persisted into CLI configs must outlive an AppImage's temporary mount.
pub fn persistent_exe() -> std::io::Result<PathBuf> {
    std::env::var_os("APPIMAGE")
        .map(PathBuf::from)
        .map(Ok)
        .unwrap_or_else(std::env::current_exe)
}
