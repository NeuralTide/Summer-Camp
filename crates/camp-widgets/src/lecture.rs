//! Interactive lectures: narration spoken over live widgets, with checks
//! that pause the lecture and branch on the answer.
//!
//! A lecture is an ordered list of segments. The main flow plays every
//! segment not marked `detour`; detours play only when a check branches to
//! them (a recap after a wrong answer, a deeper dive after a right one).
//!
//! [`LecturePlayer`] is a pure state machine: the UI and the voice layer feed
//! it inputs (`play`, `sentence_finished`, `answer`, …) and act on the
//! [`PlayerEvent`]s it returns. It never touches audio, time or widgets
//! itself, so every transition is unit-testable.

use std::collections::{HashMap, HashSet};

use camp_core::Validate;
use camp_core::validate::{Issue, Issues, ValidationError};
use camp_core::{Exercise, ExerciseKind};
use indexmap::IndexMap;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::instance::{Event, PredictionAnswer, Value, WidgetInstance};
use crate::sandbox::{Effect, ScriptError};
use crate::spec::{Num, PredictionCheck, WidgetSpec};

/// The lecture format version this crate reads and writes.
pub const LECTURE_FORMAT_VERSION: u32 = 1;

/// Speaking rate used for duration estimates.
pub const WORDS_PER_MINUTE: f64 = 150.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Lecture {
    pub version: u32,
    pub title: String,
    /// Widgets shared by several segments, by key.
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub widgets: IndexMap<String, WidgetSpec>,
    pub segments: Vec<Segment>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Segment {
    /// Unique within the lecture; branches refer to it.
    pub id: String,
    /// Skipped by the main flow; played only when a check branches here.
    #[serde(default, skip_serializing_if = "is_false")]
    pub detour: bool,
    #[serde(flatten)]
    pub kind: SegmentKind,
}

fn is_false(b: &bool) -> bool {
    !*b
}
fn yes() -> bool {
    true
}

/// A widget: a key into `widgets`, or a spec written inline (its key is then the segment id).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum WidgetRef {
    Key(String),
    Inline(Box<WidgetSpec>),
}

impl WidgetRef {
    /// The key a player uses for this widget.
    pub fn key<'a>(&'a self, segment_id: &'a str) -> &'a str {
        match self {
            Self::Key(k) => k,
            Self::Inline(_) => segment_id,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
// Segments are stored once per lecture; keep the authored schema directly typed.
#[allow(clippy::large_enum_variant)]
pub enum SegmentKind {
    /// Spoken by TTS and shown as captions, one sentence at a time.
    Narration {
        text: String,
        /// Widget shown beside the narration.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        widget: Option<WidgetRef>,
        /// State changes timed to sentences.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        cues: Vec<Cue>,
    },
    /// The learner explores a widget; the lecture waits for "continue", or
    /// for the widget to `emit(until)`.
    Widget {
        widget: WidgetRef,
        /// Spoken before waiting, e.g. what to try.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        say: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        until: Option<String>,
    },
    /// Pauses the lecture for an answer, then branches.
    Check {
        check: CheckItem,
        #[serde(default)]
        on_correct: Branch,
        #[serde(default)]
        on_wrong: Branch,
    },
    /// Closing points, spoken and shown.
    Summary { points: Vec<String> },
}

impl SegmentKind {
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Narration { .. } => "narration",
            Self::Widget { .. } => "widget",
            Self::Check { .. } => "check",
            Self::Summary { .. } => "summary",
        }
    }

    fn widget(&self) -> Option<&WidgetRef> {
        match self {
            Self::Narration { widget, .. } => widget.as_ref(),
            Self::Widget { widget, .. } => Some(widget),
            _ => None,
        }
    }
}

/// A state change timed to a narration sentence.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Cue {
    /// 0-based sentence index; the cue fires as that sentence starts.
    pub at: usize,
    /// Widget key; defaults to the narration's widget.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub widget: Option<String>,
    /// State values to set, applied like control input.
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    #[schemars(with = "IndexMap<String, serde_json::Value>")]
    pub set: IndexMap<String, Value>,
    /// Handler to run after `set`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum CheckItem {
    /// Graded by the app with `camp_core::grade_exercise`; report with [`LecturePlayer::answer`].
    Exercise {
        #[schemars(schema_with = "crate::schema::exercise_schema")]
        exercise: Exercise,
    },
    /// Graded by the player; report with [`LecturePlayer::answer_prediction`].
    Prediction {
        prompt: String,
        check: PredictionCheck,
    },
}

/// What a check does with a result.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "do", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum Branch {
    #[default]
    Continue,
    /// Play detour segments, then ask again (`retry`, the default) or move on.
    Recap {
        segments: Vec<String>,
        #[serde(default = "yes")]
        retry: bool,
    },
    /// Play detour segments, then move on.
    Deeper { segments: Vec<String> },
}

impl Branch {
    fn segments(&self) -> &[String] {
        match self {
            Self::Continue => &[],
            Self::Recap { segments, .. } | Self::Deeper { segments } => segments,
        }
    }
}

/// Split narration into sentences on `.`, `!`, `?` or `…` followed by
/// whitespace. Decimals like `3.14` stay whole.
pub fn sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        cur.push(c);
        let ends = matches!(c, '.' | '!' | '?' | '…');
        if ends && chars.peek().is_none_or(|n| n.is_whitespace()) {
            // Swallow trailing closing quotes/brackets into this sentence.
            let s = cur.trim();
            if !s.is_empty() {
                out.push(s.to_string());
            }
            cur.clear();
        }
    }
    let s = cur.trim();
    if !s.is_empty() {
        out.push(s.to_string());
    }
    out
}

impl Lecture {
    /// Every widget the lecture uses, keyed as players refer to them.
    pub fn widget_specs(&self) -> IndexMap<String, &WidgetSpec> {
        let mut out: IndexMap<String, &WidgetSpec> =
            self.widgets.iter().map(|(k, w)| (k.clone(), w)).collect();
        for s in &self.segments {
            if let Some(WidgetRef::Inline(spec)) = s.kind.widget() {
                out.insert(s.id.clone(), spec);
            }
        }
        out
    }

    /// Spoken lines of a segment.
    pub fn spoken(&self, seg: &Segment) -> Vec<String> {
        match &seg.kind {
            SegmentKind::Narration { text, .. } => sentences(text),
            SegmentKind::Widget { say, .. } => say.as_deref().map(sentences).unwrap_or_default(),
            SegmentKind::Check { .. } => vec![],
            SegmentKind::Summary { points } => points.clone(),
        }
    }

    /// Main-flow length at [`WORDS_PER_MINUTE`], plus 20 s per widget
    /// exploration and 30 s per check.
    pub fn estimated_seconds(&self) -> f64 {
        self.segments
            .iter()
            .filter(|s| !s.detour)
            .map(|s| {
                let words: usize = self
                    .spoken(s)
                    .iter()
                    .map(|l| l.split_whitespace().count())
                    .sum();
                let extra = match s.kind {
                    SegmentKind::Widget { .. } => 20.0,
                    SegmentKind::Check { .. } => 30.0,
                    _ => 0.0,
                };
                words as f64 * 60.0 / WORDS_PER_MINUTE + extra
            })
            .sum()
    }
}

/* ------------------------------------------------------------------ */
/* Validation                                                          */
/* ------------------------------------------------------------------ */

/// Validate a lecture in place, including every widget it holds.
pub fn validate_lecture(lecture: &mut Lecture) -> Result<(), ValidationError> {
    let mut found: Vec<Issue> = Vec::new();
    let mut issue = |path: Vec<String>, message: String| found.push(Issue { path, message });
    let p = |parts: &[&str]| parts.iter().map(|s| s.to_string()).collect::<Vec<_>>();

    if lecture.version != LECTURE_FORMAT_VERSION {
        issue(
            p(&["version"]),
            format!(
                "version {} is not supported; this app reads version {LECTURE_FORMAT_VERSION}",
                lecture.version
            ),
        );
    }
    let mut v = Issues::default();
    v.text("title", "title", &mut lecture.title, 140);
    v.len("segments", lecture.segments.len(), 1, 60);
    if let Err(ValidationError(i)) = v.finish() {
        i.into_iter().for_each(|i| issue(i.path, i.message));
    }

    // Widgets: validate each, remembering state types and handler names for cues.
    let mut widgets: HashMap<String, WidgetSpec> = HashMap::new();
    for (key, spec) in lecture.widgets.iter_mut() {
        nested_widget(spec, &["widgets", key], &mut issue);
        widgets.insert(key.clone(), spec.clone());
    }
    let ids: Vec<String> = lecture.segments.iter().map(|s| s.id.clone()).collect();
    for (i, seg) in lecture.segments.iter_mut().enumerate() {
        let id = seg.id.clone();
        if let Some(WidgetRef::Inline(spec)) = match &mut seg.kind {
            SegmentKind::Narration { widget, .. } => widget.as_mut(),
            SegmentKind::Widget { widget, .. } => Some(widget),
            _ => None,
        } {
            nested_widget(spec, &["segments", &i.to_string(), "widget"], &mut issue);
            if widgets.contains_key(&id) {
                issue(
                    p(&["segments", &i.to_string(), "id"]),
                    format!(
                        "{id:?} is also a key in `widgets`; inline widgets take their segment's id as key"
                    ),
                );
            }
            widgets.insert(id.clone(), (**spec).clone());
        }
    }
    if widgets.len() > 8 {
        issue(
            p(&["widgets"]),
            format!("{} widgets; a lecture may use at most 8", widgets.len()),
        );
    }

    let mut seen = HashSet::new();
    let mut targets: HashSet<String> = HashSet::new();
    let detours: HashSet<String> = lecture
        .segments
        .iter()
        .filter(|s| s.detour)
        .map(|s| s.id.clone())
        .collect();
    if lecture.segments.iter().all(|s| s.detour) && !lecture.segments.is_empty() {
        issue(
            p(&["segments"]),
            "every segment is a detour; the main flow would be empty".into(),
        );
    }

    for (i, seg) in lecture.segments.iter_mut().enumerate() {
        let at = |f: &[&str]| {
            let mut v = vec!["segments".to_string(), i.to_string()];
            v.extend(f.iter().map(|s| s.to_string()));
            v
        };
        let valid_id = !seg.id.is_empty()
            && seg.id.len() <= 40
            && seg
                .id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "-_".contains(c));
        if !valid_id {
            issue(
                at(&["id"]),
                format!("id {:?} must be 1..=40 letters, digits, - or _", seg.id),
            );
        }
        if !seen.insert(seg.id.clone()) {
            issue(at(&["id"]), format!("id {:?} is used twice", seg.id));
        }
        let widget_key = |w: &WidgetRef| w.key(&seg.id).to_string();
        let check_widget = |w: &WidgetRef, issue: &mut dyn FnMut(Vec<String>, String)| {
            if let WidgetRef::Key(k) = w
                && !widgets.contains_key(k)
            {
                let mut keys: Vec<_> = widgets.keys().cloned().collect();
                keys.sort();
                issue(
                    at(&["widget"]),
                    format!(
                        "widget {k:?} is not defined; `widgets` has: {}",
                        keys.join(", ")
                    ),
                );
            }
        };
        match &mut seg.kind {
            SegmentKind::Narration { text, widget, cues } => {
                let mut v = Issues::default();
                v.text("text", "text", text, 3000);
                if let Err(ValidationError(found)) = v.finish() {
                    for f in found {
                        issue(at(&["text"]), f.message);
                    }
                }
                let n = sentences(text).len();
                if let Some(w) = widget {
                    check_widget(w, &mut issue);
                }
                for (ci, cue) in cues.iter().enumerate() {
                    let cp = |f: &str| at(&["cues", &ci.to_string(), f]);
                    if cue.at >= n {
                        issue(
                            cp("at"),
                            format!(
                                "sentence {} does not exist; the text has {n} sentence(s), numbered from 0",
                                cue.at
                            ),
                        );
                    }
                    let key = cue
                        .widget
                        .clone()
                        .or_else(|| widget.as_ref().map(widget_key));
                    let Some(key) = key else {
                        issue(
                            cp("widget"),
                            "name the widget this cue changes; the narration shows none".into(),
                        );
                        continue;
                    };
                    let Some(spec) = widgets.get(&key) else {
                        issue(cp("widget"), format!("widget {key:?} is not defined"));
                        continue;
                    };
                    if cue.set.is_empty() && cue.run.is_none() {
                        issue(cp("set"), "a cue needs `set`, `run` or both".into());
                    }
                    for (k, val) in &cue.set {
                        match spec.state.get(k) {
                            None => issue(
                                cp("set"),
                                format!(
                                    "{k:?} is not a state key of widget {key:?}; it has: {}",
                                    spec.state.keys().cloned().collect::<Vec<_>>().join(", ")
                                ),
                            ),
                            Some(decl) => {
                                if let Err(m) = val.clone().coerce(decl, usize::MAX) {
                                    issue(cp("set"), format!("{k}: {m}"));
                                }
                            }
                        }
                    }
                    if let Some(h) = &cue.run
                        && !spec.handlers.contains_key(h)
                    {
                        issue(cp("run"), format!("widget {key:?} has no handler {h:?}"));
                    }
                }
            }
            SegmentKind::Widget { widget, say, until } => {
                check_widget(widget, &mut issue);
                let mut v = Issues::default();
                v.opt_text_max("say", say, 1500);
                if let Some(u) = until {
                    v.text("until", "until", u, 60);
                }
                if let Err(ValidationError(found)) = v.finish() {
                    found
                        .into_iter()
                        .for_each(|f| issue(at(&[&f.path.join(".")]), f.message));
                }
            }
            SegmentKind::Check {
                check,
                on_correct,
                on_wrong,
            } => {
                match check {
                    CheckItem::Exercise { exercise } => {
                        let mut v = Issues::default();
                        exercise.validate(&mut v);
                        if let Err(ValidationError(found)) = v.finish() {
                            for f in found {
                                let mut path = at(&["check", "exercise"]);
                                path.extend(f.path);
                                issue(path, f.message);
                            }
                        }
                        if matches!(
                            exercise.kind,
                            ExerciseKind::Flashcard { .. } | ExerciseKind::ShortAnswer { .. }
                        ) {
                            issue(
                                at(&["check", "exercise", "type"]),
                                "a lecture check must grade instantly; use multiple_choice, true_false, fill_blank, multi_select, match_pairs, order_sequence or categorize".into(),
                            );
                        }
                    }
                    CheckItem::Prediction { prompt, check } => {
                        if prompt.trim().is_empty() {
                            issue(at(&["check", "prompt"]), "prompt must not be empty".into());
                        }
                        match check {
                            PredictionCheck::Choice { options, answer } => {
                                if options.len() < 2 {
                                    issue(
                                        at(&["check", "check", "options"]),
                                        "give at least 2 options".into(),
                                    );
                                }
                                if !options.contains(answer) {
                                    issue(
                                        at(&["check", "check", "answer"]),
                                        format!(
                                            "answer {answer:?} is not one of options {options:?}; repeat the correct option verbatim"
                                        ),
                                    );
                                }
                            }
                            PredictionCheck::Number {
                                answer, tolerance, ..
                            } => {
                                if !matches!(answer, Num::Lit(x) if x.is_finite()) {
                                    issue(
                                        at(&["check", "check", "answer"]),
                                        "a lecture prediction needs a literal number answer".into(),
                                    );
                                }
                                if !(tolerance.is_finite() && *tolerance >= 0.0) {
                                    issue(
                                        at(&["check", "check", "tolerance"]),
                                        "tolerance must be ≥ 0".into(),
                                    );
                                }
                            }
                        }
                    }
                }
                let in_detour = seg.detour;
                for (field, branch) in [("onCorrect", &*on_correct), ("onWrong", &*on_wrong)] {
                    if in_detour && !matches!(branch, Branch::Continue) {
                        issue(at(&[field]), "a check inside a detour cannot branch again; use {\"do\": \"continue\"}".into());
                    }
                    if !matches!(branch, Branch::Continue) && branch.segments().is_empty() {
                        issue(
                            at(&[field, "segments"]),
                            "list at least one detour segment id".into(),
                        );
                    }
                    for (si, target) in branch.segments().iter().enumerate() {
                        targets.insert(target.clone());
                        let tp = at(&[field, "segments", &si.to_string()]);
                        if !ids.contains(target) {
                            issue(tp, format!("{target:?} is not a segment id"));
                        } else if !detours.contains(target) {
                            issue(
                                tp,
                                format!(
                                    "segment {target:?} is in the main flow; mark it `\"detour\": true` so it only plays from this branch"
                                ),
                            );
                        }
                    }
                }
            }
            SegmentKind::Summary { points } => {
                let mut v = Issues::default();
                v.len("points", points.len(), 1, 6);
                v.texts("points", "point", points, 300);
                if let Err(ValidationError(found)) = v.finish() {
                    for f in found {
                        let mut path = at(&[]);
                        path.extend(f.path);
                        issue(path, f.message);
                    }
                }
            }
        }
    }
    for (i, seg) in lecture.segments.iter().enumerate() {
        if seg.detour && !targets.contains(&seg.id) {
            issue(
                vec!["segments".into(), i.to_string(), "detour".into()],
                format!(
                    "detour {:?} is never branched to, so it would never play",
                    seg.id
                ),
            );
        }
    }
    if found.is_empty() {
        Ok(())
    } else {
        Err(ValidationError(found))
    }
}

fn nested_widget(
    spec: &mut WidgetSpec,
    prefix: &[&str],
    issue: &mut impl FnMut(Vec<String>, String),
) {
    let result = crate::validate_widget(spec)
        .map_err(crate::WidgetError::Invalid)
        .and_then(|_| {
            // Dry run: catches runtime errors in derived values and the first resolve.
            WidgetInstance::new(spec.clone()).map(|_| ())
        });
    match result {
        Ok(()) => {}
        Err(crate::WidgetError::Invalid(ValidationError(found))) => {
            for f in found {
                let mut path: Vec<String> = prefix.iter().map(|s| s.to_string()).collect();
                path.extend(f.path);
                issue(path, f.message);
            }
        }
        Err(crate::WidgetError::Script(e)) => {
            let mut path: Vec<String> = prefix.iter().map(|s| s.to_string()).collect();
            path.extend(e.at.split('.').map(String::from));
            issue(path, e.message);
        }
    }
}

/* ------------------------------------------------------------------ */
/* Player                                                              */
/* ------------------------------------------------------------------ */

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayerStatus {
    /// Not started.
    Ready,
    /// Speaking; waiting for `sentence_finished`.
    Playing,
    Paused,
    /// A widget segment is waiting for `continue_on` or its `until` signal.
    WaitingForContinue,
    /// A check is waiting for `answer`.
    WaitingForAnswer,
    Finished,
}

/// What the UI and voice layer should do next.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PlayerEvent {
    SegmentStarted {
        index: usize,
        id: String,
        kind: &'static str,
        detour: bool,
    },
    /// Show this widget (by key) next to the captions.
    ShowWidget {
        widget: String,
    },
    /// No widget for this segment.
    HideWidget,
    /// Speak and caption one sentence, then call `sentence_finished`.
    Speak {
        segment: String,
        sentence: usize,
        text: String,
    },
    /// Apply to the widget with [`apply_cue`].
    Cue {
        widget: String,
        set: IndexMap<String, Value>,
        run: Option<String>,
    },
    /// Rebuild the widget from its spec (sent before replaying cues on seek).
    ResetWidget {
        widget: String,
    },
    AwaitContinue {
        segment: String,
        until: Option<String>,
    },
    AwaitAnswer {
        segment: String,
        check: CheckItem,
    },
    /// A check was answered and is branching.
    Branched {
        segment: String,
        correct: bool,
        action: &'static str,
    },
    Summary {
        points: Vec<String>,
    },
    Paused,
    Resumed,
    Finished,
}

#[derive(Debug, Clone, PartialEq)]
enum Return {
    /// Ask the check at this index again.
    Retry(usize),
    /// Continue the main flow after this index.
    After(usize),
}

#[derive(Debug, Clone, PartialEq)]
struct Detour {
    queue: Vec<usize>,
    pos: usize,
    back: Return,
}

/// How many times a learner gets recapped on one check before the lecture moves on anyway.
pub const MAX_RETRIES: u32 = 2;

#[derive(Debug, Clone)]
pub struct LecturePlayer {
    lecture: Lecture,
    spoken: Vec<Vec<String>>,
    index: HashMap<String, usize>,
    seg: usize,
    sentence: usize,
    detour: Option<Detour>,
    status: PlayerStatus,
    resume_to: PlayerStatus,
    attempts: HashMap<usize, u32>,
    results: Vec<(String, bool)>,
}

impl LecturePlayer {
    /// Validate and load. The lecture does not start until [`Self::play`].
    pub fn new(mut lecture: Lecture) -> Result<Self, ValidationError> {
        validate_lecture(&mut lecture)?;
        let spoken = lecture.segments.iter().map(|s| lecture.spoken(s)).collect();
        let index = lecture
            .segments
            .iter()
            .enumerate()
            .map(|(i, s)| (s.id.clone(), i))
            .collect();
        Ok(Self {
            lecture,
            spoken,
            index,
            seg: 0,
            sentence: 0,
            detour: None,
            status: PlayerStatus::Ready,
            resume_to: PlayerStatus::Playing,
            attempts: HashMap::new(),
            results: Vec::new(),
        })
    }

    pub fn lecture(&self) -> &Lecture {
        &self.lecture
    }

    pub fn status(&self) -> PlayerStatus {
        self.status
    }

    /// The current segment (`None` once finished).
    pub fn current(&self) -> Option<&Segment> {
        (self.status != PlayerStatus::Finished).then(|| &self.lecture.segments[self.seg])
    }

    pub fn current_index(&self) -> usize {
        self.seg
    }

    pub fn in_detour(&self) -> bool {
        self.detour.is_some()
    }

    /// The caption for the sentence being spoken.
    pub fn caption(&self) -> Option<&str> {
        match self.status {
            PlayerStatus::Playing | PlayerStatus::Paused => {
                self.spoken[self.seg].get(self.sentence).map(String::as_str)
            }
            _ => None,
        }
    }

    /// Check results so far, by segment id, in order answered.
    pub fn results(&self) -> &[(String, bool)] {
        &self.results
    }

    /// Indices of the main-flow segments, for a seek bar.
    pub fn main_flow(&self) -> Vec<usize> {
        (0..self.lecture.segments.len())
            .filter(|&i| !self.lecture.segments[i].detour)
            .collect()
    }

    /// Start, or resume after a pause.
    pub fn play(&mut self) -> Vec<PlayerEvent> {
        match self.status {
            PlayerStatus::Ready => {
                let first = self.main_flow()[0];
                self.enter(first)
            }
            PlayerStatus::Paused => {
                self.status = self.resume_to;
                let mut out = vec![PlayerEvent::Resumed];
                // TTS was cut off mid-sentence: say it again from the start.
                if self.status == PlayerStatus::Playing {
                    out.extend(self.speak_current());
                }
                out
            }
            _ => vec![],
        }
    }

    pub fn pause(&mut self) -> Vec<PlayerEvent> {
        match self.status {
            PlayerStatus::Playing
            | PlayerStatus::WaitingForContinue
            | PlayerStatus::WaitingForAnswer => {
                self.resume_to = self.status;
                self.status = PlayerStatus::Paused;
                vec![PlayerEvent::Paused]
            }
            _ => vec![],
        }
    }

    /// The voice layer finished the current sentence.
    pub fn sentence_finished(&mut self) -> Vec<PlayerEvent> {
        if self.status != PlayerStatus::Playing {
            return vec![];
        }
        self.sentence += 1;
        if self.sentence < self.spoken[self.seg].len() {
            return self.speak_current();
        }
        self.after_speech()
    }

    /// The learner pressed continue on a widget segment.
    pub fn continue_on(&mut self) -> Vec<PlayerEvent> {
        if self.status != PlayerStatus::WaitingForContinue {
            return vec![];
        }
        self.advance()
    }

    /// A widget emitted `emit(name)`; ends a widget segment waiting on it.
    pub fn widget_signal(&mut self, name: &str) -> Vec<PlayerEvent> {
        match &self.lecture.segments[self.seg].kind {
            SegmentKind::Widget { until: Some(u), .. }
                if u == name && self.status == PlayerStatus::WaitingForContinue =>
            {
                self.advance()
            }
            _ => vec![],
        }
    }

    /// The learner answered the current check (graded by the app).
    pub fn answer(&mut self, correct: bool) -> Vec<PlayerEvent> {
        if self.status != PlayerStatus::WaitingForAnswer {
            return vec![];
        }
        let SegmentKind::Check {
            on_correct,
            on_wrong,
            ..
        } = &self.lecture.segments[self.seg].kind
        else {
            return vec![];
        };
        let id = self.lecture.segments[self.seg].id.clone();
        self.results.push((id.clone(), correct));
        let attempts = self.attempts.entry(self.seg).or_insert(0);
        *attempts += 1;
        let mut branch = if correct {
            on_correct.clone()
        } else {
            on_wrong.clone()
        };
        // A learner who keeps missing is not looped forever.
        if !correct
            && matches!(branch, Branch::Recap { retry: true, .. })
            && *attempts > MAX_RETRIES
        {
            branch = Branch::Continue;
        }
        let (action, queue, back) = match &branch {
            Branch::Continue => ("continue", vec![], Return::After(self.seg)),
            Branch::Recap { segments, retry } => (
                "recap",
                segments.clone(),
                if *retry {
                    Return::Retry(self.seg)
                } else {
                    Return::After(self.seg)
                },
            ),
            Branch::Deeper { segments } => ("deeper", segments.clone(), Return::After(self.seg)),
        };
        let mut out = vec![PlayerEvent::Branched {
            segment: id,
            correct,
            action,
        }];
        let queue: Vec<usize> = queue
            .iter()
            .filter_map(|s| self.index.get(s).copied())
            .collect();
        if queue.is_empty() {
            out.extend(self.advance());
        } else {
            let first = queue[0];
            self.detour = Some(Detour {
                queue,
                pos: 0,
                back,
            });
            out.extend(self.enter(first));
        }
        out
    }

    /// Grade a prediction check and branch on it.
    pub fn answer_prediction(&mut self, answer: &PredictionAnswer) -> Vec<PlayerEvent> {
        let correct = match (&self.lecture.segments[self.seg].kind, answer) {
            (
                SegmentKind::Check {
                    check:
                        CheckItem::Prediction {
                            check: PredictionCheck::Choice { answer: right, .. },
                            ..
                        },
                    ..
                },
                PredictionAnswer::Choice(a),
            ) => a == right,
            (
                SegmentKind::Check {
                    check:
                        CheckItem::Prediction {
                            check:
                                PredictionCheck::Number {
                                    answer: Num::Lit(right),
                                    tolerance,
                                    ..
                                },
                            ..
                        },
                    ..
                },
                PredictionAnswer::Number(a),
            ) => (a - right).abs() <= *tolerance + 1e-9,
            _ => return vec![],
        };
        self.answer(correct)
    }

    /// Skip to the next segment.
    pub fn skip(&mut self) -> Vec<PlayerEvent> {
        if matches!(self.status, PlayerStatus::Ready | PlayerStatus::Finished) {
            return vec![];
        }
        self.advance()
    }

    /// Jump to a main-flow segment by id. Widgets are reset and every cue
    /// before the target replayed, so they look as if played through.
    pub fn seek(&mut self, id: &str) -> Vec<PlayerEvent> {
        let Some(&target) = self.index.get(id) else {
            return vec![];
        };
        if self.lecture.segments[target].detour {
            return vec![];
        }
        self.detour = None;
        let mut out: Vec<PlayerEvent> = self
            .lecture
            .widget_specs()
            .keys()
            .map(|k| PlayerEvent::ResetWidget { widget: k.clone() })
            .collect();
        for i in self.main_flow().into_iter().take_while(|&i| i < target) {
            out.extend(self.cues_for(i, usize::MAX));
        }
        out.extend(self.enter(target));
        out
    }

    /// Estimated seconds left in the main flow, from the current segment.
    pub fn remaining_seconds(&self) -> f64 {
        if self.status == PlayerStatus::Finished {
            return 0.0;
        }
        let rest = Lecture {
            segments: self.lecture.segments[self.seg..]
                .iter()
                .filter(|s| !s.detour)
                .cloned()
                .collect(),
            ..Lecture {
                version: 1,
                title: String::new(),
                widgets: IndexMap::new(),
                segments: vec![],
            }
        };
        rest.estimated_seconds()
    }

    /* -------------------------------------------------------------- */

    fn cues_for(&self, seg: usize, through_sentence: usize) -> Vec<PlayerEvent> {
        let s = &self.lecture.segments[seg];
        let SegmentKind::Narration { widget, cues, .. } = &s.kind else {
            return vec![];
        };
        cues.iter()
            .filter(|c| c.at <= through_sentence)
            .filter_map(|c| {
                let key = c
                    .widget
                    .clone()
                    .or_else(|| widget.as_ref().map(|w| w.key(&s.id).to_string()))?;
                Some(PlayerEvent::Cue {
                    widget: key,
                    set: c.set.clone(),
                    run: c.run.clone(),
                })
            })
            .collect()
    }

    fn cues_at(&self, seg: usize, sentence: usize) -> Vec<PlayerEvent> {
        let s = &self.lecture.segments[seg];
        let SegmentKind::Narration { widget, cues, .. } = &s.kind else {
            return vec![];
        };
        cues.iter()
            .filter(|c| c.at == sentence)
            .filter_map(|c| {
                let key = c
                    .widget
                    .clone()
                    .or_else(|| widget.as_ref().map(|w| w.key(&s.id).to_string()))?;
                Some(PlayerEvent::Cue {
                    widget: key,
                    set: c.set.clone(),
                    run: c.run.clone(),
                })
            })
            .collect()
    }

    fn speak_current(&self) -> Vec<PlayerEvent> {
        let seg = &self.lecture.segments[self.seg];
        let mut out = self.cues_at(self.seg, self.sentence);
        if let Some(text) = self.spoken[self.seg].get(self.sentence) {
            out.push(PlayerEvent::Speak {
                segment: seg.id.clone(),
                sentence: self.sentence,
                text: text.clone(),
            });
        }
        out
    }

    fn enter(&mut self, seg: usize) -> Vec<PlayerEvent> {
        self.seg = seg;
        self.sentence = 0;
        let s = &self.lecture.segments[seg];
        let mut out = vec![PlayerEvent::SegmentStarted {
            index: seg,
            id: s.id.clone(),
            kind: s.kind.type_name(),
            detour: s.detour,
        }];
        match s.kind.widget() {
            Some(w) => out.push(PlayerEvent::ShowWidget {
                widget: w.key(&s.id).to_string(),
            }),
            None if matches!(s.kind, SegmentKind::Summary { .. }) => {
                out.push(PlayerEvent::HideWidget)
            }
            None => {}
        }
        if let SegmentKind::Summary { points } = &s.kind {
            out.push(PlayerEvent::Summary {
                points: points.clone(),
            });
        }
        if self.spoken[seg].is_empty() {
            out.extend(self.after_speech());
        } else {
            self.status = PlayerStatus::Playing;
            out.extend(self.speak_current());
        }
        out
    }

    /// The segment's speech is done: wait, or move on.
    fn after_speech(&mut self) -> Vec<PlayerEvent> {
        let s = &self.lecture.segments[self.seg];
        match &s.kind {
            SegmentKind::Widget { until, .. } => {
                self.status = PlayerStatus::WaitingForContinue;
                vec![PlayerEvent::AwaitContinue {
                    segment: s.id.clone(),
                    until: until.clone(),
                }]
            }
            SegmentKind::Check { check, .. } => {
                self.status = PlayerStatus::WaitingForAnswer;
                vec![PlayerEvent::AwaitAnswer {
                    segment: s.id.clone(),
                    check: check.clone(),
                }]
            }
            _ => self.advance(),
        }
    }

    fn advance(&mut self) -> Vec<PlayerEvent> {
        if let Some(d) = &mut self.detour {
            d.pos += 1;
            if d.pos < d.queue.len() {
                let next = d.queue[d.pos];
                return self.enter(next);
            }
            let back = d.back.clone();
            self.detour = None;
            return match back {
                Return::Retry(check) => self.enter(check),
                Return::After(check) => self.next_main(check),
            };
        }
        self.next_main(self.seg)
    }

    fn next_main(&mut self, after: usize) -> Vec<PlayerEvent> {
        match (after + 1..self.lecture.segments.len()).find(|&i| !self.lecture.segments[i].detour) {
            Some(next) => self.enter(next),
            None => {
                self.status = PlayerStatus::Finished;
                vec![PlayerEvent::Finished]
            }
        }
    }
}

/// Apply a [`PlayerEvent::Cue`] to a running widget: each `set` as control
/// input (so `onChange` handlers run), then `run`.
pub fn apply_cue(
    widget: &mut WidgetInstance,
    set: &IndexMap<String, Value>,
    run: Option<&str>,
) -> Result<Vec<Effect>, ScriptError> {
    let mut effects = Vec::new();
    for (k, v) in set {
        effects.extend(widget.dispatch(Event::Input {
            bind: k.clone(),
            value: v.clone(),
        })?);
    }
    if let Some(h) = run {
        effects.extend(widget.dispatch(Event::Press {
            handler: h.to_string(),
        })?);
    }
    Ok(effects)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sentence_split() {
        assert_eq!(
            sentences("The slope is 2.5 here. Really?  Yes! And then…"),
            ["The slope is 2.5 here.", "Really?", "Yes!", "And then…"]
        );
        assert_eq!(sentences("No terminator"), ["No terminator"]);
        assert!(sentences("   ").is_empty());
    }
}
