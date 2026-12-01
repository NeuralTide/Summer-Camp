//! A running widget: state, handlers, animation and the resolved tree.
//!
//! Every change is transactional. A handler, tick step or input that fails
//! (script error, wrong type, limit hit) leaves the state exactly as it was
//! and returns a [`ScriptError`] the app can show or send back to the agent.
//! After every successful change the tree is re-resolved, so
//! [`WidgetInstance::resolved_tree`] is always drawable without running script.

use std::collections::HashMap;
use std::fmt;

use camp_core::validate::ValidationError;
use indexmap::IndexMap;
use rhai::{Array, Dynamic, FLOAT, INT, Scope};
use serde::{Deserialize, Serialize};

use crate::resolve::RElement;
use crate::sandbox::{Effect, Limits, Sandbox, ScriptError, ScriptErrorKind};
use crate::spec::*;
use crate::validate::{Budget, Compiled, compile_widget};

/// A state value. JSON: a bare number, bool, string or array.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Number(f64),
    Text(String),
    List(Vec<f64>),
    Points(Vec<[f64; 2]>),
}

impl Value {
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Number(x) => Some(*x),
            Self::Int(i) => Some(*i as f64),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        if let Self::Bool(b) = self {
            Some(*b)
        } else {
            None
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        if let Self::Text(s) = self {
            Some(s)
        } else {
            None
        }
    }

    pub(crate) fn to_dynamic(&self) -> Dynamic {
        match self {
            Self::Bool(b) => Dynamic::from_bool(*b),
            Self::Int(i) => Dynamic::from_int(*i),
            Self::Number(x) => Dynamic::from_float(*x),
            Self::Text(s) => Dynamic::from(s.clone()),
            Self::List(v) => {
                Dynamic::from_array(v.iter().map(|x| Dynamic::from_float(*x)).collect())
            }
            Self::Points(v) => Dynamic::from_array(
                v.iter()
                    .map(|[x, y]| {
                        Dynamic::from_array(vec![Dynamic::from_float(*x), Dynamic::from_float(*y)])
                    })
                    .collect(),
            ),
        }
    }

    pub(crate) fn initial(decl: &StateDecl) -> Self {
        match decl {
            StateDecl::Number { init, .. } => Self::Number(*init),
            StateDecl::Int { init, .. } => Self::Int(*init),
            StateDecl::Bool { init } => Self::Bool(*init),
            StateDecl::Text { init, .. } | StateDecl::Choice { init, .. } => {
                Self::Text(init.clone())
            }
            StateDecl::List { init, .. } => Self::List(init.clone()),
            StateDecl::Points { init, .. } => Self::Points(init.clone()),
        }
    }

    /// Convert to the declared type, clamping numbers into range. Errors say
    /// what arrived and what was expected.
    pub(crate) fn coerce(self, decl: &StateDecl, max_points: usize) -> Result<Self, String> {
        let got = self.kind();
        let wrong = |want: &str| format!("expected {want} but got {got}");
        match decl {
            StateDecl::Number { min, max, .. } => {
                let x = self.as_f64().ok_or_else(|| wrong("a number"))?;
                if !x.is_finite() {
                    return Err(format!(
                        "got {x}, which is not a finite number (division by zero or sqrt of a negative?)"
                    ));
                }
                Ok(Self::Number(clamp(x, *min, *max)))
            }
            StateDecl::Int { min, max, .. } => {
                let x = match self {
                    Self::Int(i) => i,
                    Self::Number(x) if x.fract() == 0.0 && x.is_finite() => x as i64,
                    Self::Number(_) => {
                        return Err(wrong("a whole number (use floor() or round())"));
                    }
                    _ => return Err(wrong("an int")),
                };
                Ok(Self::Int(
                    x.clamp(min.unwrap_or(i64::MIN), max.unwrap_or(i64::MAX)),
                ))
            }
            StateDecl::Bool { .. } => self
                .as_bool()
                .map(Self::Bool)
                .ok_or_else(|| wrong("true or false")),
            StateDecl::Text { max_len, .. } => {
                let s = self.as_str().ok_or_else(|| wrong("a string"))?.to_string();
                let max = max_len.unwrap_or(200) as usize;
                if s.chars().count() > max {
                    return Err(format!("text is longer than maxLen {max}"));
                }
                Ok(Self::Text(s))
            }
            StateDecl::Choice { options, .. } => {
                let s = self.as_str().ok_or_else(|| wrong("one of the options"))?;
                if !options.iter().any(|o| o == s) {
                    return Err(format!("{s:?} is not one of the options {options:?}"));
                }
                Ok(Self::Text(s.to_string()))
            }
            StateDecl::List { max_len, .. } => {
                let v = match self {
                    Self::List(v) => v,
                    Self::Points(p) if p.is_empty() => vec![],
                    _ => return Err(wrong("a list of numbers")),
                };
                check_len(v.len(), *max_len, max_points)?;
                if v.iter().any(|x| !x.is_finite()) {
                    return Err("list holds a value that is not a finite number".into());
                }
                Ok(Self::List(v))
            }
            StateDecl::Points { max_len, .. } => {
                let v = match self {
                    Self::Points(p) => p,
                    Self::List(v) if v.is_empty() => vec![],
                    _ => return Err(wrong("a list of [x, y] points")),
                };
                check_len(v.len(), *max_len, max_points)?;
                Ok(Self::Points(v))
            }
        }
    }

    fn kind(&self) -> &'static str {
        match self {
            Self::Bool(_) => "a bool",
            Self::Int(_) => "an int",
            Self::Number(_) => "a number",
            Self::Text(_) => "a string",
            Self::List(_) => "a list of numbers",
            Self::Points(_) => "a list of points",
        }
    }
}

fn clamp(x: f64, min: Option<f64>, max: Option<f64>) -> f64 {
    let x = min.map_or(x, |m| x.max(m));
    max.map_or(x, |m| x.min(m))
}

fn check_len(len: usize, max_len: Option<u32>, cap: usize) -> Result<(), String> {
    let max = max_len.map_or(cap, |m| m as usize);
    if len > max {
        Err(format!("list grew to {len} items; maxLen is {max}"))
    } else {
        Ok(())
    }
}

/// Convert a script value back into a [`Value`] without a declared type.
pub(crate) fn from_dynamic(d: &Dynamic) -> Result<Value, String> {
    if let Ok(b) = d.as_bool() {
        return Ok(Value::Bool(b));
    }
    if let Ok(i) = d.as_int() {
        return Ok(Value::Int(i));
    }
    if let Ok(x) = d.as_float() {
        return Ok(Value::Number(x));
    }
    if d.is_string() {
        return Ok(Value::Text(d.clone().into_string().unwrap_or_default()));
    }
    if d.is_array() {
        let arr = d.clone().into_array().unwrap_or_default();
        if arr.is_empty() {
            return Ok(Value::List(vec![]));
        }
        if arr.iter().all(|e| e.is_array()) {
            let mut pts = Vec::with_capacity(arr.len());
            for e in &arr {
                pts.push(point(e)?);
            }
            return Ok(Value::Points(pts));
        }
        let mut out = Vec::with_capacity(arr.len());
        for e in &arr {
            out.push(
                number(e).ok_or_else(|| format!("list holds {}, not a number", e.type_name()))?,
            );
        }
        return Ok(Value::List(out));
    }
    Err(format!(
        "a script value of type {} cannot be stored in state",
        d.type_name()
    ))
}

pub(crate) fn number(d: &Dynamic) -> Option<f64> {
    d.as_float()
        .ok()
        .or_else(|| d.as_int().ok().map(|i| i as f64))
}

pub(crate) fn point(d: &Dynamic) -> Result<[f64; 2], String> {
    let a: Array = d
        .clone()
        .into_array()
        .map_err(|t| format!("expected an [x, y] pair, got {t}"))?;
    match a.as_slice() {
        [x, y] => match (number(x), number(y)) {
            (Some(x), Some(y)) => Ok([x, y]),
            _ => Err("a point must hold two numbers".into()),
        },
        _ => Err(format!("a point must be [x, y], got {} items", a.len())),
    }
}

/// Something the learner did.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Event {
    /// A control bound to `bind` produced `value`. Runs the `onChange` of
    /// every control bound to that key.
    Input { bind: String, value: Value },
    /// A plot handle (by its resolved `handle` id) was dragged to `[x, y]`.
    Drag { handle: String, x: f64, y: f64 },
    /// A button's handler.
    Press { handler: String },
    /// The learner committed a prediction.
    Predict {
        id: String,
        answer: PredictionAnswer,
    },
    /// Back to the initial state, then `init` again.
    Reset,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PredictionAnswer {
    Number(f64),
    Choice(String),
}

/// A committed prediction.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PredictionStatus {
    pub answer: PredictionAnswer,
    pub correct: bool,
}

/// The outcome of one [`WidgetInstance::tick`].
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TickReport {
    pub steps: u32,
    /// Elapsed time dropped because the frame's step or operation budget ran out.
    pub dropped_seconds: f64,
    pub effects: Vec<Effect>,
}

/// Why a widget could not be created.
#[derive(Debug, Clone, PartialEq)]
pub enum WidgetError {
    /// The spec breaks the format; every issue at once.
    Invalid(ValidationError),
    /// The spec is well-formed but a script failed on its first run.
    Script(ScriptError),
}

impl fmt::Display for WidgetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(e) => write!(f, "{e}"),
            Self::Script(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for WidgetError {}

impl From<ValidationError> for WidgetError {
    fn from(e: ValidationError) -> Self {
        Self::Invalid(e)
    }
}

impl From<ScriptError> for WidgetError {
    fn from(e: ScriptError) -> Self {
        Self::Script(e)
    }
}

/// Parse, validate and dry-run a widget from agent JSON. The error is the
/// text to send back to the agent.
pub fn check_widget(json: &str) -> Result<WidgetSpec, WidgetError> {
    let spec: WidgetSpec = crate::parse::parse_json(json)?;
    let instance = WidgetInstance::new(spec)?;
    Ok(instance.spec().clone())
}

pub(crate) struct HandleBinding {
    pub x: Option<String>,
    pub y: Option<String>,
    pub on_change: Option<String>,
}

pub struct WidgetInstance {
    pub(crate) spec: WidgetSpec,
    pub(crate) sandbox: Sandbox,
    pub(crate) compiled: Compiled,
    pub(crate) budget: Budget,
    pub(crate) state: IndexMap<String, Value>,
    pub(crate) derived: IndexMap<String, Value>,
    pub(crate) predictions: HashMap<String, PredictionStatus>,
    pub(crate) handles: HashMap<String, HandleBinding>,
    pub(crate) tree: RElement,
    accumulator: f64,
    halted: Option<ScriptError>,
}

impl fmt::Debug for WidgetInstance {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WidgetInstance")
            .field("title", &self.spec.title)
            .field("state", &self.state)
            .finish()
    }
}

impl WidgetInstance {
    /// Validate, compile, run `init`, and resolve the tree once.
    pub fn new(spec: WidgetSpec) -> Result<Self, WidgetError> {
        Self::with_limits(spec, Limits::default(), Budget::default())
    }

    pub fn with_limits(
        mut spec: WidgetSpec,
        limits: Limits,
        budget: Budget,
    ) -> Result<Self, WidgetError> {
        let sandbox = Sandbox::new(&limits, spec.seed.unwrap_or(0x5EED));
        let compiled = compile_widget(&mut spec, &sandbox, &budget)?;
        let state = spec
            .state
            .iter()
            .map(|(k, d)| (k.clone(), Value::initial(d)))
            .collect();
        let mut inst = Self {
            spec,
            sandbox,
            compiled,
            budget,
            state,
            derived: IndexMap::new(),
            predictions: HashMap::new(),
            handles: HashMap::new(),
            tree: RElement::placeholder(),
            accumulator: 0.0,
            halted: None,
        };
        inst.start()?;
        Ok(inst)
    }

    fn start(&mut self) -> Result<Vec<Effect>, ScriptError> {
        self.refresh()?;
        if let Some(init) = self.spec.init.clone() {
            self.run_handler(&init, None)?;
            self.refresh()?;
        }
        Ok(self.sandbox.take_effects())
    }

    pub fn spec(&self) -> &WidgetSpec {
        &self.spec
    }

    /// Current state, in declaration order.
    pub fn state(&self) -> &IndexMap<String, Value> {
        &self.state
    }

    /// Current derived values, in declaration order.
    pub fn derived(&self) -> &IndexMap<String, Value> {
        &self.derived
    }

    pub fn prediction(&self, id: &str) -> Option<&PredictionStatus> {
        self.predictions.get(id)
    }

    /// The tree with every expression evaluated, for the current state.
    pub fn resolved_tree(&self) -> &RElement {
        &self.tree
    }

    /// Set when an animation step failed; ticking stops until [`Self::reset`].
    pub fn halted(&self) -> Option<&ScriptError> {
        self.halted.as_ref()
    }

    /// Whether the widget animates at all right now.
    pub fn is_animating(&self) -> bool {
        self.halted.is_none()
            && self
                .spec
                .tick
                .as_ref()
                .is_some_and(|t| self.flag_value(&t.running, "tick.running").unwrap_or(false))
    }

    /// Apply a learner action. On error nothing changes.
    pub fn dispatch(&mut self, event: Event) -> Result<Vec<Effect>, ScriptError> {
        let saved = self.snapshot();
        let result = self.apply(event);
        match result {
            Ok(()) => match self.refresh() {
                Ok(()) => Ok(self.sandbox.take_effects()),
                Err(e) => {
                    self.restore(saved);
                    Err(e)
                }
            },
            Err(e) => {
                self.restore(saved);
                Err(e)
            }
        }
    }

    /// Reset state, predictions and animation, then run `init`.
    pub fn reset(&mut self) -> Result<Vec<Effect>, ScriptError> {
        self.dispatch(Event::Reset)
    }

    fn apply(&mut self, event: Event) -> Result<(), ScriptError> {
        self.sandbox.take_effects();
        match event {
            Event::Input { bind, value } => {
                let at = format!("input.{bind}");
                let decl = self.spec.state.get(&bind).ok_or_else(|| ScriptError {
                    at: at.clone(),
                    kind: ScriptErrorKind::Type,
                    message: format!("{bind:?} is not a state key"),
                })?;
                let v = value
                    .coerce(decl, self.budget.max_points)
                    .map_err(|m| type_error(&at, m))?;
                self.state.insert(bind.clone(), v);
                for h in self.on_change_for(&bind) {
                    self.refresh_derived()?;
                    self.run_handler(&h, None)?;
                }
            }
            Event::Drag { handle, x, y } => {
                let at = format!("drag.{handle}");
                let b = self.handles.get(&handle).ok_or_else(|| ScriptError {
                    at: at.clone(),
                    kind: ScriptErrorKind::Type,
                    message: "no draggable handle with this id in the current tree".into(),
                })?;
                let (bx, by, on_change) = (b.x.clone(), b.y.clone(), b.on_change.clone());
                for (key, v) in [(bx, x), (by, y)] {
                    if let Some(key) = key {
                        let decl = &self.spec.state[&key];
                        let v = Value::Number(v)
                            .coerce(decl, self.budget.max_points)
                            .map_err(|m| type_error(&at, m))?;
                        self.state.insert(key, v);
                    }
                }
                if let Some(h) = on_change {
                    self.refresh_derived()?;
                    self.run_handler(&h, None)?;
                }
            }
            Event::Press { handler } => {
                if !self.compiled.handlers.contains_key(&handler) {
                    return Err(type_error(
                        &format!("press.{handler}"),
                        format!("no handler named {handler:?}"),
                    ));
                }
                self.run_handler(&handler, None)?;
            }
            Event::Predict { id, answer } => self.predict(id, answer)?,
            Event::Reset => {
                self.state = self
                    .spec
                    .state
                    .iter()
                    .map(|(k, d)| (k.clone(), Value::initial(d)))
                    .collect();
                self.predictions.clear();
                self.accumulator = 0.0;
                self.halted = None;
                self.refresh_derived()?;
                if let Some(init) = self.spec.init.clone() {
                    self.run_handler(&init, None)?;
                }
            }
        }
        Ok(())
    }

    fn predict(&mut self, id: String, answer: PredictionAnswer) -> Result<(), ScriptError> {
        let at = format!("predict.{id}");
        let Some((check, bind, on_commit)) = find_prediction(&self.spec.root, &id) else {
            return Err(type_error(&at, format!("no prediction with id {id:?}")));
        };
        if self.predictions.contains_key(&id) {
            return Err(type_error(
                &at,
                "this prediction is already committed".into(),
            ));
        }
        let correct = match (&check, &answer) {
            (
                PredictionCheck::Choice {
                    options,
                    answer: right,
                },
                PredictionAnswer::Choice(a),
            ) => {
                if !options.contains(a) {
                    return Err(type_error(&at, format!("{a:?} is not one of the options")));
                }
                a == right
            }
            (
                PredictionCheck::Number {
                    answer: right,
                    tolerance,
                    ..
                },
                PredictionAnswer::Number(a),
            ) => {
                let right = self.num_value(right, &format!("{at}.answer"))?;
                (a - right).abs() <= *tolerance + 1e-9
            }
            _ => {
                return Err(type_error(
                    &at,
                    "answer kind does not match the prediction".into(),
                ));
            }
        };
        if let Some(key) = bind {
            let v = match &answer {
                PredictionAnswer::Number(x) => Value::Number(*x),
                PredictionAnswer::Choice(s) => Value::Text(s.clone()),
            };
            let v = v
                .coerce(&self.spec.state[&key], self.budget.max_points)
                .map_err(|m| type_error(&at, m))?;
            self.state.insert(key, v);
        }
        self.predictions
            .insert(id, PredictionStatus { answer, correct });
        if let Some(h) = on_commit {
            self.refresh_derived()?;
            self.run_handler(&h, None)?;
        }
        Ok(())
    }

    fn on_change_for(&self, bind: &str) -> Vec<String> {
        let mut out = Vec::new();
        visit(&self.spec.root, &mut |node| {
            let (b, h) = match node {
                Node::Slider {
                    bind, on_change, ..
                }
                | Node::Stepper {
                    bind, on_change, ..
                }
                | Node::Toggle {
                    bind, on_change, ..
                }
                | Node::Choice {
                    bind, on_change, ..
                }
                | Node::TextInput {
                    bind, on_change, ..
                }
                | Node::NumberInput {
                    bind, on_change, ..
                } => (bind, on_change),
                _ => return,
            };
            if b == bind
                && let Some(h) = h
                && !out.contains(h)
            {
                out.push(h.clone());
            }
        });
        out
    }

    /// Advance the animation by `elapsed` real seconds in fixed `tick.dt`
    /// steps. On a script error the step is undone and ticking halts.
    pub fn tick(&mut self, elapsed: f64) -> TickReport {
        let mut report = TickReport::default();
        let Some(tick) = self.spec.tick.clone() else {
            return report;
        };
        if self.halted.is_some() || !elapsed.is_finite() || elapsed <= 0.0 {
            return report;
        }
        self.accumulator += elapsed.min(1.0);
        let limits = self.sandbox.limits().clone();
        let mut ops = 0u64;
        while self.accumulator >= tick.dt {
            if report.steps >= limits.max_steps_per_frame || ops >= limits.ops_per_frame {
                report.dropped_seconds = self.accumulator;
                self.accumulator = 0.0;
                break;
            }
            match self.flag_value(&tick.running, "tick.running") {
                Ok(true) => {}
                Ok(false) => {
                    self.accumulator = 0.0;
                    break;
                }
                Err(e) => {
                    self.halted = Some(e);
                    break;
                }
            }
            let saved = self.snapshot();
            let step = self.run_handler(&tick.run, Some(tick.dt)).and_then(|_| {
                ops += self.sandbox.last_ops();
                self.refresh()
            });
            if let Err(e) = step {
                self.restore(saved);
                self.halted = Some(e);
                break;
            }
            self.accumulator -= tick.dt;
            report.steps += 1;
        }
        report.effects = self.sandbox.take_effects();
        report
    }

    /// `name(x)` for each x, for a one-parameter script function. Non-finite
    /// results come back as NaN (a gap in the curve).
    pub fn sample_function(&self, name: &str, xs: &[f64]) -> Result<Vec<f64>, ScriptError> {
        let at = format!("script.{name}");
        if !self
            .compiled
            .fn_arity
            .get(name)
            .is_some_and(|a| a.contains(&1))
        {
            return Err(type_error(
                &at,
                format!("no one-parameter function named {name:?}"),
            ));
        }
        self.load_env();
        let mut out = Vec::with_capacity(xs.len());
        for &x in xs {
            let y = self
                .sandbox
                .call(&self.compiled.lib, name, (x as FLOAT,), &at)?;
            let y = number(&y).ok_or_else(|| {
                type_error(
                    &at,
                    format!("{name}({x}) returned {}, not a number", y.type_name()),
                )
            })?;
            out.push(if y.is_finite() { y } else { f64::NAN });
        }
        Ok(out)
    }

    /* -------------------------------------------------------------- */
    /* Internals                                                      */
    /* -------------------------------------------------------------- */

    fn snapshot(
        &self,
    ) -> (
        IndexMap<String, Value>,
        IndexMap<String, Value>,
        HashMap<String, PredictionStatus>,
    ) {
        (
            self.state.clone(),
            self.derived.clone(),
            self.predictions.clone(),
        )
    }

    fn restore(
        &mut self,
        (state, derived, predictions): (
            IndexMap<String, Value>,
            IndexMap<String, Value>,
            HashMap<String, PredictionStatus>,
        ),
    ) {
        self.state = state;
        self.derived = derived;
        self.predictions = predictions;
        self.sandbox.take_effects();
        self.load_env();
    }

    /// Make state and derived values visible to script functions and expressions.
    pub(crate) fn load_env(&self) {
        self.sandbox.set_env(
            self.state
                .iter()
                .chain(self.derived.iter())
                .map(|(k, v)| (k.clone(), v.to_dynamic())),
        );
    }

    fn refresh_derived(&mut self) -> Result<(), ScriptError> {
        self.load_env();
        let mut derived = IndexMap::new();
        for (name, ast) in &self.compiled.derived {
            let at = format!("derived.{name}");
            let d = self.sandbox.eval(ast, &at)?;
            let v = from_dynamic(&d).map_err(|m| type_error(&at, m))?;
            if let Value::Number(x) = v
                && !x.is_finite()
            {
                // Keep it: NaN is a legitimate "undefined here" for display.
            }
            self.sandbox.env_insert(name, d);
            derived.insert(name.clone(), v);
        }
        self.derived = derived;
        Ok(())
    }

    /// Recompute derived values and the resolved tree.
    pub(crate) fn refresh(&mut self) -> Result<(), ScriptError> {
        self.refresh_derived()?;
        let (tree, handles) = crate::resolve::resolve(self)?;
        self.tree = tree;
        self.handles = handles;
        Ok(())
    }

    fn run_handler(&mut self, name: &str, dt: Option<f64>) -> Result<(), ScriptError> {
        let at = format!("handlers.{name}");
        let ast = self
            .compiled
            .handlers
            .get(name)
            .ok_or_else(|| type_error(&at, "no such handler".into()))?
            .clone();
        self.load_env();
        let mut scope = Scope::new();
        for (k, v) in &self.state {
            scope.push_dynamic(k.as_str(), v.to_dynamic());
        }
        if let Some(dt) = dt {
            scope.push_constant("dt", dt as FLOAT);
        }
        self.sandbox.run(&ast, &mut scope, &at)?;
        for (key, decl) in &self.spec.state {
            let Some(d) = scope.get(key) else { continue };
            let v = from_dynamic(d).map_err(|m| type_error(&format!("{at} → state.{key}"), m))?;
            let v = v
                .coerce(decl, self.budget.max_points)
                .map_err(|m| type_error(&format!("{at} → state.{key}"), m))?;
            self.state.insert(key.clone(), v);
        }
        Ok(())
    }

    pub(crate) fn eval_src(&self, src: &str, at: &str) -> Result<Dynamic, ScriptError> {
        let ast = self
            .compiled
            .exprs
            .get(src.trim())
            .ok_or_else(|| ScriptError {
                at: at.to_string(),
                kind: ScriptErrorKind::Syntax,
                message: format!(
                    "expression {src:?} was not compiled; was the spec changed after validation?"
                ),
            })?;
        self.sandbox.eval(ast, at)
    }

    pub(crate) fn num_value(&self, n: &Num, at: &str) -> Result<f64, ScriptError> {
        match n {
            Num::Lit(x) => Ok(*x),
            Num::Expr(s) => match s.strip_prefix('=') {
                Some(src) => {
                    let d = self.eval_src(src, at)?;
                    number(&d).ok_or_else(|| {
                        type_error(at, format!("expected a number, got {}", d.type_name()))
                    })
                }
                // A bare key: a handle axis bound to state.
                None => self
                    .state
                    .get(s)
                    .and_then(Value::as_f64)
                    .ok_or_else(|| type_error(at, format!("{s:?} is not a number state key"))),
            },
        }
    }

    pub(crate) fn flag_value(&self, f: &Flag, at: &str) -> Result<bool, ScriptError> {
        match f {
            Flag::Lit(b) => Ok(*b),
            Flag::Expr(s) => {
                self.load_env();
                let d = self.eval_src(s.trim_start_matches('='), at)?;
                d.as_bool()
                    .map_err(|t| type_error(at, format!("expected true or false, got {t}")))
            }
        }
    }
}

pub(crate) fn type_error(at: &str, message: String) -> ScriptError {
    ScriptError {
        at: at.to_string(),
        kind: ScriptErrorKind::Type,
        message,
    }
}

fn visit(el: &Element, f: &mut impl FnMut(&Node)) {
    f(&el.node);
    for c in el.node.children() {
        visit(c, f);
    }
}

fn find_prediction(
    el: &Element,
    id: &str,
) -> Option<(PredictionCheck, Option<String>, Option<String>)> {
    if el.id.as_deref() == Some(id)
        && let Node::Prediction {
            check,
            bind,
            on_commit,
            ..
        } = &el.node
    {
        return Some((check.clone(), bind.clone(), on_commit.clone()));
    }
    el.node
        .children()
        .iter()
        .find_map(|c| find_prediction(c, id))
}

#[allow(dead_code)]
fn int(d: &Dynamic) -> Option<INT> {
    d.as_int().ok()
}
