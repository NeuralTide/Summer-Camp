//! The Rhai engine every widget script runs in.
//!
//! Rhai has no filesystem, network, process or clock access to begin with;
//! this build also drops `import` (`no_module`), `timestamp` (`no_time`),
//! custom syntax and `eval`. On top of that every call is bounded: an
//! operation count, a wall-clock deadline, call depth, expression depth and
//! the size of any string, array or map. Randomness comes from a seeded
//! counter-based generator, so a widget replays identically from its seed.
//!
//! Script functions cannot see the caller's variables in Rhai. A variable
//! resolver gives them read access to the widget's state and derived values
//! (the "environment"), which is what lets `fn f(x) { a*sin(b*x) }` work.

use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use rhai::{AST, CallFnOptions, Dynamic, Engine, EvalAltResult, FLOAT, INT, ParseError, Scope};
use serde::{Deserialize, Serialize};

use crate::tokens::SoundCue;

/// Resource limits for widget scripts.
#[derive(Debug, Clone, PartialEq)]
pub struct Limits {
    /// Rhai operations allowed in one handler, derived value, function call or expression.
    pub ops_per_call: u64,
    /// Operations allowed across all steps of one [`crate::WidgetInstance::tick`].
    pub ops_per_frame: u64,
    /// Wall-clock limit for one call.
    pub time_per_call: Duration,
    /// Fixed steps run at most per tick; extra elapsed time is dropped.
    pub max_steps_per_frame: u32,
    pub max_call_levels: usize,
    pub max_expr_depth: usize,
    pub max_string_len: usize,
    pub max_array_len: usize,
    pub max_map_len: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            ops_per_call: 200_000,
            ops_per_frame: 400_000,
            time_per_call: Duration::from_millis(50),
            max_steps_per_frame: 8,
            max_call_levels: 24,
            max_expr_depth: 48,
            max_string_len: 4_000,
            max_array_len: 5_000,
            max_map_len: 200,
        }
    }
}

/// Something a script asked the app to do.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Effect {
    /// `sound("chime")`.
    Sound { cue: SoundCue },
    /// `emit("reached_target")`: a named signal for the tutor or lecture.
    Emit { name: String },
}

/// Where in the widget a script error happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScriptErrorKind {
    /// Did not parse.
    Syntax,
    /// Failed while running (unknown variable, wrong type, …).
    Runtime,
    /// Ran out of operations: usually an infinite loop.
    TooManyOperations,
    /// Ran past the time limit.
    Timeout,
    /// Built a string, array or map past the size limit.
    TooLarge,
    /// Returned or assigned a value of the wrong type.
    Type,
}

/// A script failure, phrased for the agent that wrote the script.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScriptError {
    /// Spec path of the code that failed, e.g. `handlers.reset`.
    pub at: String,
    pub kind: ScriptErrorKind,
    pub message: String,
}

impl fmt::Display for ScriptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "- {}: {}", self.at, self.message)
    }
}

impl std::error::Error for ScriptError {}

pub(crate) struct Sandbox {
    pub engine: Engine,
    env: Arc<RwLock<HashMap<String, Dynamic>>>,
    effects: Arc<Mutex<Vec<Effect>>>,
    deadline: Arc<Mutex<Instant>>,
    ops: Arc<AtomicU64>,
    limits: Limits,
}

/// splitmix64 step: counter-based, so the generator is one atomic.
fn splitmix(state: &AtomicU64) -> u64 {
    let mut z = state
        .fetch_add(0x9E37_79B9_7F4A_7C15, Ordering::Relaxed)
        .wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn unit_float(state: &AtomicU64) -> FLOAT {
    (splitmix(state) >> 11) as FLOAT / (1u64 << 53) as FLOAT
}

const CONSTANTS: [(&str, FLOAT); 3] = [
    ("PI", std::f64::consts::PI),
    ("E", std::f64::consts::E),
    ("TAU", std::f64::consts::TAU),
];

impl Sandbox {
    pub fn new(limits: &Limits, seed: u64) -> Self {
        let mut engine = Engine::new();
        let env: Arc<RwLock<HashMap<String, Dynamic>>> = Arc::default();
        let effects: Arc<Mutex<Vec<Effect>>> = Arc::default();
        let deadline = Arc::new(Mutex::new(Instant::now() + limits.time_per_call));
        let ops = Arc::new(AtomicU64::new(0));
        let rng = Arc::new(AtomicU64::new(seed));

        engine
            .set_max_operations(limits.ops_per_call)
            .set_max_call_levels(limits.max_call_levels)
            .set_max_expr_depths(limits.max_expr_depth, limits.max_expr_depth)
            .set_max_string_size(limits.max_string_len)
            .set_max_array_size(limits.max_array_len)
            .set_max_map_size(limits.max_map_len)
            .set_max_variables(256)
            .set_max_functions(64)
            .set_strict_variables(false)
            .set_allow_anonymous_fn(false);
        // `eval` would let a script compile new code at runtime.
        engine.disable_symbol("eval");
        engine.on_print(|_| {});
        engine.on_debug(|_, _, _| {});

        {
            let (deadline, ops) = (deadline.clone(), ops.clone());
            engine.on_progress(move |n| {
                ops.store(n, Ordering::Relaxed);
                if n % 512 == 0
                    && Instant::now() > *deadline.lock().unwrap_or_else(|e| e.into_inner())
                {
                    return Some("time limit".into());
                }
                None
            });
        }
        {
            let env = env.clone();
            #[allow(deprecated)] // stable in practice; marked volatile upstream
            engine.on_var(move |name, index, ctx| {
                if index > 0 || ctx.scope().contains(name) {
                    return Ok(None);
                }
                if let Some(v) = env.read().unwrap_or_else(|e| e.into_inner()).get(name) {
                    return Ok(Some(v.clone()));
                }
                Ok(CONSTANTS
                    .iter()
                    .find(|(n, _)| *n == name)
                    .map(|(_, v)| Dynamic::from_float(*v)))
            });
        }

        // Randomness, seeded per widget.
        let r = rng.clone();
        engine.register_fn("rand", move || unit_float(&r));
        let r = rng.clone();
        engine.register_fn("rand_int", move |lo: INT, hi: INT| -> INT {
            if hi <= lo {
                return lo;
            }
            let span = (hi - lo) as u64 + 1;
            lo + (splitmix(&r) % span) as INT
        });
        let r = rng;
        engine.register_fn("rand_normal", move || -> FLOAT {
            // Box–Muller.
            let u1 = unit_float(&r).max(1e-12);
            let u2 = unit_float(&r);
            (-2.0 * u1.ln()).sqrt() * (std::f64::consts::TAU * u2).cos()
        });

        // Effects.
        let fx = effects.clone();
        engine.register_fn(
            "sound",
            move |name: &str| -> Result<(), Box<EvalAltResult>> {
                let cue = SoundCue::from_name(name).ok_or_else(|| {
                    let names: Vec<_> = SoundCue::ALL.iter().map(|c| c.name()).collect();
                    format!(
                        "sound({name:?}) is not a known cue; use one of {}",
                        names.join(", ")
                    )
                })?;
                fx.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(Effect::Sound { cue });
                Ok(())
            },
        );
        let fx = effects.clone();
        engine.register_fn("emit", move |name: &str| {
            fx.lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(Effect::Emit {
                    name: name.to_string(),
                });
        });

        register_math(&mut engine);

        Self {
            engine,
            env,
            effects,
            deadline,
            ops,
            limits: limits.clone(),
        }
    }

    pub fn limits(&self) -> &Limits {
        &self.limits
    }

    pub fn set_env(&self, values: impl IntoIterator<Item = (String, Dynamic)>) {
        let mut env = self.env.write().unwrap_or_else(|e| e.into_inner());
        env.clear();
        env.extend(values);
    }

    pub fn env_insert(&self, name: &str, value: Dynamic) {
        self.env
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(name.to_string(), value);
    }

    pub fn take_effects(&self) -> Vec<Effect> {
        std::mem::take(&mut *self.effects.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// Operations used by the most recent call.
    pub fn last_ops(&self) -> u64 {
        self.ops.load(Ordering::Relaxed)
    }

    fn arm(&self) {
        self.ops.store(0, Ordering::Relaxed);
        *self.deadline.lock().unwrap_or_else(|e| e.into_inner()) =
            Instant::now() + self.limits.time_per_call;
    }

    pub fn eval(&self, ast: &AST, at: &str) -> Result<Dynamic, ScriptError> {
        self.arm();
        self.engine
            .eval_ast::<Dynamic>(ast)
            .map_err(|e| self.runtime_error(*e, at))
    }

    pub fn run(&self, ast: &AST, scope: &mut Scope, at: &str) -> Result<(), ScriptError> {
        self.arm();
        self.engine
            .run_ast_with_scope(scope, ast)
            .map_err(|e| self.runtime_error(*e, at))
    }

    pub fn call(
        &self,
        lib: &AST,
        name: &str,
        args: impl rhai::FuncArgs,
        at: &str,
    ) -> Result<Dynamic, ScriptError> {
        self.arm();
        let opts = CallFnOptions::new().eval_ast(false).rewind_scope(true);
        self.engine
            .call_fn_with_options::<Dynamic>(opts, &mut Scope::new(), lib, name, args)
            .map_err(|e| self.runtime_error(*e, at))
    }

    pub fn runtime_error(&self, e: EvalAltResult, at: &str) -> ScriptError {
        use EvalAltResult as E;
        let (kind, message) = match &e {
            E::ErrorTooManyOperations(pos) => (
                ScriptErrorKind::TooManyOperations,
                format!(
                    "stopped after {} operations{}; this is usually a loop that never ends. Bound every loop and keep per-call work small",
                    self.limits.ops_per_call,
                    at_pos(*pos)
                ),
            ),
            E::ErrorTerminated(_, pos) => (
                ScriptErrorKind::Timeout,
                format!(
                    "stopped after {:?}{}; make the code do less work per call",
                    self.limits.time_per_call,
                    at_pos(*pos)
                ),
            ),
            E::ErrorDataTooLarge(what, pos) => (
                ScriptErrorKind::TooLarge,
                format!(
                    "{what} grew past the limit{} (strings {} chars, arrays {} items, maps {} keys)",
                    at_pos(*pos),
                    self.limits.max_string_len,
                    self.limits.max_array_len,
                    self.limits.max_map_len
                ),
            ),
            E::ErrorStackOverflow(pos) => (
                ScriptErrorKind::TooManyOperations,
                format!(
                    "recursion deeper than {} calls{}",
                    self.limits.max_call_levels,
                    at_pos(*pos)
                ),
            ),
            E::ErrorVariableNotFound(name, pos) => (
                ScriptErrorKind::Runtime,
                format!(
                    "unknown name `{name}`{}; declare it in `state` or `derived`, or define it with `let` first",
                    at_pos(*pos)
                ),
            ),
            E::ErrorAssignmentToConstant(name, pos) => (
                ScriptErrorKind::Runtime,
                format!(
                    "cannot assign `{name}`{}: only state keys are assignable, and only inside handlers (functions and derived values are read-only)",
                    at_pos(*pos)
                ),
            ),
            E::ErrorFunctionNotFound(sig, pos) => (
                ScriptErrorKind::Runtime,
                format!(
                    "no function matches `{sig}`{}; check the name, the argument count and the argument types (ints and floats are distinct: write 2.0 not 2 where a float is needed)",
                    at_pos(*pos)
                ),
            ),
            _ => (ScriptErrorKind::Runtime, e.to_string()),
        };
        ScriptError {
            at: at.to_string(),
            kind,
            message,
        }
    }
}

fn at_pos(pos: rhai::Position) -> String {
    match (pos.line(), pos.position()) {
        (Some(l), Some(c)) => format!(" (line {l}, column {c})"),
        (Some(l), None) => format!(" (line {l})"),
        _ => String::new(),
    }
}

pub(crate) fn syntax_error(e: &ParseError, at: &str) -> ScriptError {
    ScriptError {
        at: at.to_string(),
        kind: ScriptErrorKind::Syntax,
        message: format!("syntax error: {e}"),
    }
}

/// Integer overloads for the float maths functions (Rhai does not convert
/// arguments), plus the helpers widgets keep reaching for.
fn register_math(engine: &mut Engine) {
    macro_rules! int_overload {
        ($($name:literal => $f:expr),* $(,)?) => {
            $( engine.register_fn($name, |x: INT| -> FLOAT { let f: fn(FLOAT) -> FLOAT = $f; f(x as FLOAT) }); )*
        };
    }
    int_overload!(
        "sin" => FLOAT::sin, "cos" => FLOAT::cos, "tan" => FLOAT::tan,
        "asin" => FLOAT::asin, "acos" => FLOAT::acos, "atan" => FLOAT::atan,
        "sqrt" => FLOAT::sqrt, "exp" => FLOAT::exp, "ln" => FLOAT::ln, "log" => FLOAT::log10,
        "to_radians" => FLOAT::to_radians, "to_degrees" => FLOAT::to_degrees,
    );
    fn num(d: &Dynamic) -> Option<FLOAT> {
        d.as_float()
            .ok()
            .or_else(|| d.as_int().ok().map(|i| i as FLOAT))
    }
    let as_f =
        |a: Dynamic, b: Dynamic, c: Dynamic| -> Result<(FLOAT, FLOAT, FLOAT), Box<EvalAltResult>> {
            match (num(&a), num(&b), num(&c)) {
                (Some(a), Some(b), Some(c)) => Ok((a, b, c)),
                _ => Err("expected numbers".into()),
            }
        };
    engine.register_fn("clamp", move |x: Dynamic, lo: Dynamic, hi: Dynamic| {
        as_f(x, lo, hi).map(|(x, lo, hi)| x.max(lo).min(hi))
    });
    engine.register_fn("lerp", move |a: Dynamic, b: Dynamic, t: Dynamic| {
        as_f(a, b, t).map(|(a, b, t)| a + (b - a) * t)
    });
    engine.register_fn(
        "atan2",
        |y: Dynamic, x: Dynamic| -> Result<FLOAT, Box<EvalAltResult>> {
            Ok(num(&y)
                .ok_or("atan2 expects numbers")?
                .atan2(num(&x).ok_or("atan2 expects numbers")?))
        },
    );
    engine.register_fn(
        "hypot",
        |x: Dynamic, y: Dynamic| -> Result<FLOAT, Box<EvalAltResult>> {
            Ok(num(&x)
                .ok_or("hypot expects numbers")?
                .hypot(num(&y).ok_or("hypot expects numbers")?))
        },
    );
    engine.register_fn("float", |x: INT| x as FLOAT);
    engine.register_fn("float", |x: FLOAT| x);
    // `fmt(x, 2)` → "3.14".
    engine.register_fn("fmt", |x: FLOAT, d: INT| {
        format!("{:.*}", d.clamp(0, 6) as usize, x)
    });
    engine.register_fn("fmt", |x: INT, d: INT| {
        format!("{:.*}", d.clamp(0, 6) as usize, x as FLOAT)
    });
}
