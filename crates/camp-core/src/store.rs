//! One JSON file per course, one for progress, one for config, one archive
//! file per course, all under `~/.metaharness` (or `$METAHARNESS_DIR`).
//!
//! The layout and file formats are the TS app's, so both can run against the
//! same data directory during the migration. Every write is atomic
//! (temp file + rename) and serialised through one lock.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use serde::{Deserialize, Serialize};

use crate::ids::short_id;
use crate::progress::Progress;
use crate::schema::{Course, CourseLevel, CourseStatus};
use crate::time::{self, Instant};
use crate::validate::Validate;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("course not found: {0}")]
    NotFound(String),
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, StoreError>;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppConfig {
    /// Driver id used to author courses, e.g. `claude`, `codex`, or `auto`.
    pub driver: String,
    /// Model name in the driver CLI's own spelling. Empty leaves the CLI on its default.
    pub model: String,
    /// Reasoning effort in the driver CLI's own vocabulary.
    pub effort: String,
    pub driver_args: Vec<String>,
    /// Command template for the `custom` driver; `{prompt}` is substituted.
    pub custom_command: String,
    pub author_concurrency: u32,
    /// Grade short answers with the model as well as the local heuristic.
    pub llm_grading: bool,
    pub daily_goal_xp: u32,
    /// Practise without losing hearts.
    pub unlimited_hearts: bool,
    pub dev_mode: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            driver: "auto".into(),
            model: String::new(),
            effort: String::new(),
            driver_args: Vec::new(),
            custom_command: String::new(),
            author_concurrency: 3,
            llm_grading: true,
            daily_goal_xp: 50,
            unlimited_hearts: false,
            dev_mode: false,
        }
    }
}

/// One archived document. `ok: false` records a source that could not be captured.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchivedSource {
    pub id: String,
    pub url: String,
    pub title: String,
    pub fetched_at: String,
    /// Readable text, whitespace-normalised. Empty when `ok` is false.
    pub text: String,
    /// The page's own HTML, scripts stripped, so the viewer can show the document itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub html: Option<String>,
    pub ok: bool,
    /// Learner-facing reason the archive is missing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CourseSummary {
    pub id: String,
    pub slug: String,
    pub title: String,
    pub topic: String,
    pub description: String,
    pub level: CourseLevel,
    pub status: CourseStatus,
    pub color: String,
    pub unit_count: usize,
    pub lesson_count: usize,
    pub authored_count: usize,
    pub created_at: String,
    pub updated_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl From<&Course> for CourseSummary {
    fn from(c: &Course) -> Self {
        Self {
            id: c.id.clone(),
            slug: c.slug.clone(),
            title: c.title.clone(),
            topic: c.topic.clone(),
            description: c.description.clone(),
            level: c.level,
            status: c.status,
            color: c.color.clone(),
            unit_count: c.units.len(),
            lesson_count: c.total_lessons(),
            authored_count: c.authored_lessons(),
            created_at: c.created_at.clone(),
            updated_at: c.updated_at.clone(),
            error: c.error.clone(),
        }
    }
}

/// A course file that could not be loaded, and why. Kept so the app can say
/// so rather than silently showing one course fewer.
#[derive(Debug, Clone)]
pub struct SkippedFile {
    pub path: PathBuf,
    pub reason: String,
}

pub fn default_data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("METAHARNESS_DIR") {
        return PathBuf::from(dir);
    }
    dirs_home().join(".metaharness")
}

fn dirs_home() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn write_json_atomic(path: &Path, value: &impl Serialize) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("json.{}.tmp", short_id(6)));
    let mut body = serde_json::to_string_pretty(value)?;
    body.push('\n');
    fs::write(&tmp, body)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

struct State {
    courses: Vec<Course>,
    progress: Progress,
    config: AppConfig,
}

pub struct Store {
    pub dir: PathBuf,
    state: Mutex<State>,
    pub skipped: Vec<SkippedFile>,
}

impl Store {
    pub fn courses_dir(&self) -> PathBuf {
        self.dir.join("courses")
    }
    pub fn archives_dir(&self) -> PathBuf {
        self.dir.join("archives")
    }
    pub fn progress_path(&self) -> PathBuf {
        self.dir.join("progress.json")
    }
    pub fn config_path(&self) -> PathBuf {
        self.dir.join("config.json")
    }
    fn course_path(&self, slug: &str) -> PathBuf {
        self.courses_dir().join(format!("{slug}.json"))
    }
    pub fn archive_path(&self, course_id: &str) -> PathBuf {
        self.archives_dir().join(format!("{course_id}.json"))
    }

    /// Open (creating if needed) a data directory and load everything in it.
    pub fn open(dir: impl Into<PathBuf>) -> Result<Self> {
        let dir = dir.into();
        let mut store = Self {
            dir,
            state: Mutex::new(State { courses: Vec::new(), progress: Progress::default(), config: AppConfig::default() }),
            skipped: Vec::new(),
        };
        fs::create_dir_all(store.courses_dir())?;
        fs::create_dir_all(store.archives_dir())?;

        let progress_path = store.progress_path();
        let progress = match fs::read_to_string(&progress_path) {
            Ok(raw) => match serde_json::from_str::<Progress>(&raw) {
                Ok(p) => p,
                Err(_) => {
                    // A corrupt progress file must never brick the app; start fresh but keep the old one.
                    let aside = progress_path.with_extension(format!("json.corrupt-{}", time::now().timestamp_millis()));
                    let _ = fs::rename(&progress_path, aside);
                    Progress::default()
                }
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => Progress::default(),
            Err(e) => return Err(e.into()),
        };

        let config = fs::read_to_string(store.config_path())
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();

        let mut courses = Vec::new();
        let mut entries: Vec<_> = fs::read_dir(store.courses_dir())?.filter_map(|e| e.ok()).map(|e| e.path()).collect();
        entries.sort();
        for path in entries.into_iter().filter(|p| p.extension().is_some_and(|e| e == "json")) {
            match load_course(&path) {
                Ok(course) => courses.push(course),
                Err(reason) => store.skipped.push(SkippedFile { path, reason }),
            }
        }

        *store.state.get_mut().unwrap_or_else(|e| e.into_inner()) = State { courses, progress, config };
        Ok(store)
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /* --------------------------- courses --------------------------- */

    /// Most recently updated first.
    pub fn list_courses(&self) -> Vec<CourseSummary> {
        let mut out: Vec<CourseSummary> = self.lock().courses.iter().map(CourseSummary::from).collect();
        out.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
        out
    }

    pub fn get_course(&self, id_or_slug: &str) -> Option<Course> {
        let state = self.lock();
        state
            .courses
            .iter()
            .find(|c| c.id == id_or_slug)
            .or_else(|| state.courses.iter().find(|c| c.slug == id_or_slug))
            .cloned()
    }

    /// Slug uniqueness keeps two "Linear Algebra" courses from clobbering each other.
    pub fn unique_slug(&self, base: &str) -> String {
        let state = self.lock();
        let taken = |s: &str| state.courses.iter().any(|c| c.slug == s);
        let mut slug = base.to_string();
        let mut n = 2;
        while taken(&slug) {
            slug = format!("{base}-{n}");
            n += 1;
        }
        slug
    }

    pub fn save_course(&self, course: Course) -> Result<Course> {
        let mut state = self.lock();
        let next = Course { updated_at: time::iso(time::now()), ..course };
        write_json_atomic(&self.course_path(&next.slug), &next)?;
        match state.courses.iter_mut().find(|c| c.id == next.id) {
            Some(slot) => *slot = next.clone(),
            None => state.courses.push(next.clone()),
        }
        Ok(next)
    }

    /// Read-modify-write under the store lock. Every mutation of an existing
    /// course goes through here so concurrent writers cannot interleave.
    pub fn update_course<E>(&self, id: &str, mutate: impl FnOnce(&mut Course) -> std::result::Result<(), E>) -> Result<std::result::Result<Course, E>> {
        let mut state = self.lock();
        let slot = state.courses.iter_mut().find(|c| c.id == id).ok_or_else(|| StoreError::NotFound(id.into()))?;
        let mut next = slot.clone();
        if let Err(e) = mutate(&mut next) {
            return Ok(Err(e));
        }
        next.updated_at = time::iso(time::now());
        write_json_atomic(&self.course_path(&next.slug), &next)?;
        *slot = next.clone();
        Ok(Ok(next))
    }

    pub fn delete_course(&self, id: &str) -> Result<bool> {
        let mut state = self.lock();
        let Some(pos) = state.courses.iter().position(|c| c.id == id) else { return Ok(false) };
        let course = state.courses.remove(pos);
        let _ = fs::remove_file(self.course_path(&course.slug));
        let _ = fs::remove_file(self.archive_path(id));
        // Drop the learner's records for this course too, or progress grows forever.
        state.progress.forget_course(&course);
        write_json_atomic(&self.progress_path(), &state.progress)?;
        Ok(true)
    }

    /* ----------------------------- archives ----------------------------- */

    /// Archives live beside the course, not inside it: a course is small and
    /// rewritten constantly; an archive is large and never changes once fetched.
    pub fn get_archives(&self, course_id: &str) -> Vec<ArchivedSource> {
        fs::read_to_string(self.archive_path(course_id))
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }

    /// Replaces any archive already held for the same URL.
    pub fn save_archives(&self, course_id: &str, incoming: Vec<ArchivedSource>) -> Result<Vec<ArchivedSource>> {
        let _guard = self.lock();
        let mut all = self.get_archives(course_id);
        for archive in incoming {
            match all.iter_mut().find(|a| a.url == archive.url) {
                Some(slot) => *slot = archive,
                None => all.push(archive),
            }
        }
        write_json_atomic(&self.archive_path(course_id), &all)?;
        Ok(all)
    }

    /* -------------------------- progress --------------------------- */

    pub fn progress(&self, now: Instant) -> Progress {
        self.lock().progress.settle_hearts(now)
    }

    pub fn update_progress<R>(&self, mutate: impl FnOnce(&mut Progress) -> R) -> Result<R> {
        let mut state = self.lock();
        let mut next = state.progress.settle_hearts(time::now());
        let out = mutate(&mut next);
        write_json_atomic(&self.progress_path(), &next)?;
        state.progress = next;
        Ok(out)
    }

    /* --------------------------- config ---------------------------- */

    pub fn config(&self) -> AppConfig {
        self.lock().config.clone()
    }

    pub fn update_config(&self, mutate: impl FnOnce(&mut AppConfig)) -> Result<AppConfig> {
        let mut state = self.lock();
        let mut next = state.config.clone();
        mutate(&mut next);
        write_json_atomic(&self.config_path(), &next)?;
        state.config = next.clone();
        Ok(next)
    }
}

fn load_course(path: &Path) -> std::result::Result<Course, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("unreadable: {e}"))?;
    let mut course: Course = serde_json::from_str(&raw).map_err(|e| format!("not a course: {e}"))?;
    course.check().map_err(|e| format!("invalid course:\n{e}"))?;
    Ok(course)
}
