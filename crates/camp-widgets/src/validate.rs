//! Widget validation: every binding, reference, bound and budget, reported
//! all at once as `path: message`, in `camp_core::validate` style.
//!
//! Validation also compiles every piece of script in the spec, so syntax
//! errors come back with the path of the field that holds the code. The
//! compiled form is what [`crate::WidgetInstance`] runs.

use std::collections::{HashMap, HashSet};

use camp_core::Validate;
use camp_core::validate::{Issue, Issues, ValidationError};
use rhai::AST;

use crate::sandbox::{Limits, Sandbox};
use crate::spec::*;

/// Size limits that keep a widget cheap to validate, run and draw.
#[derive(Debug, Clone, PartialEq)]
pub struct Budget {
    /// Elements, plot layers and canvas shapes together.
    pub max_nodes: usize,
    pub max_depth: usize,
    pub max_state: usize,
    pub max_derived: usize,
    pub max_handlers: usize,
    pub max_script_chars: usize,
    pub max_handler_chars: usize,
    pub max_expr_chars: usize,
    pub max_text_chars: usize,
    /// Function samples across all plot layers.
    pub max_samples: u32,
    /// Points across literal lists, list/points state and any list an expression returns.
    pub max_points: usize,
    pub max_graph_nodes: usize,
    pub max_graph_edges: usize,
    pub max_table_rows: usize,
    pub max_table_columns: usize,
    pub max_timeline_events: usize,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            max_nodes: 160,
            max_depth: 10,
            max_state: 48,
            max_derived: 48,
            max_handlers: 32,
            max_script_chars: 6_000,
            max_handler_chars: 1_500,
            max_expr_chars: 300,
            max_text_chars: 4_000,
            max_samples: 4_000,
            max_points: 2_000,
            max_graph_nodes: 40,
            max_graph_edges: 80,
            max_table_rows: 24,
            max_table_columns: 8,
            max_timeline_events: 30,
        }
    }
}

pub const DEFAULT_SAMPLES: u32 = 160;

/// Everything compiled out of a valid spec.
pub(crate) struct Compiled {
    /// Script functions only.
    pub lib: AST,
    pub fn_arity: HashMap<String, Vec<usize>>,
    pub derived: Vec<(String, AST)>,
    pub handlers: HashMap<String, AST>,
    /// Keyed by expression source without the leading `=`.
    pub exprs: HashMap<String, AST>,
}

/// Validate a spec in place (text fields are trimmed). Does not run any script.
pub fn validate_widget(spec: &mut WidgetSpec) -> Result<(), ValidationError> {
    let sandbox = Sandbox::new(&Limits::default(), 0);
    compile_widget(spec, &sandbox, &Budget::default()).map(|_| ())
}

pub(crate) fn compile_widget(
    spec: &mut WidgetSpec,
    sandbox: &Sandbox,
    budget: &Budget,
) -> Result<Compiled, ValidationError> {
    let mut c = Checker::new(sandbox, budget);
    c.root(spec);
    let Checker {
        found,
        lib,
        fn_arity,
        derived,
        handlers,
        exprs,
        ..
    } = c;
    if found.is_empty() {
        Ok(Compiled {
            lib,
            fn_arity,
            derived,
            handlers,
            exprs,
        })
    } else {
        Err(ValidationError(found))
    }
}

/// Text with `{{expr}}` holes.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Part<'a> {
    Lit(&'a str),
    Expr(&'a str),
}

pub(crate) fn template_parts(s: &str) -> Result<Vec<Part<'_>>, String> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(open) = rest.find("{{") {
        if open > 0 {
            out.push(Part::Lit(&rest[..open]));
        }
        let after = &rest[open + 2..];
        let close = after.find("}}").ok_or_else(|| {
            "`{{` is never closed; write `{{expr}}`, e.g. `{{fmt(v, 2)}}`".to_string()
        })?;
        let expr = after[..close].trim();
        if expr.is_empty() {
            return Err("empty `{{}}`; put an expression inside".into());
        }
        out.push(Part::Expr(expr));
        rest = &after[close + 2..];
    }
    if !rest.is_empty() {
        out.push(Part::Lit(rest));
    }
    Ok(out)
}

const RHAI_RESERVED: &[&str] = &[
    "let",
    "const",
    "if",
    "else",
    "switch",
    "do",
    "while",
    "loop",
    "until",
    "for",
    "in",
    "continue",
    "break",
    "return",
    "throw",
    "try",
    "catch",
    "fn",
    "private",
    "import",
    "export",
    "as",
    "true",
    "false",
    "this",
    "is_def_var",
    "is_def_fn",
    "is_shared",
    "Fn",
    "call",
    "curry",
    "type_of",
    "print",
    "debug",
    "eval",
    "global",
    "var",
    "static",
    "shared",
    "goto",
    "exit",
    "match",
    "case",
    "public",
    "protected",
    "new",
    "use",
    "with",
    "module",
    "package",
    "super",
    "spawn",
    "thread",
    "go",
    "sync",
    "async",
    "await",
    "yield",
    "default",
    "void",
    "null",
    "nil",
];
/// Names the runtime provides.
const PROVIDED: &[&str] = &["dt", "PI", "E", "TAU"];

fn is_identifier(s: &str) -> bool {
    let mut chars = s.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_lowercase() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && s.len() <= 32
}

/// Whether a compiled script has top-level statements. Rhai only exposes the
/// statement list under its `internals` feature; the Debug form is stable
/// enough to read `body: []` from, and a test pins it.
pub(crate) fn has_statements(ast: &AST) -> bool {
    !format!("{:?}", ast.clone_statements_only()).contains("body: []")
}

fn json(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_default()
}

fn expected_list(names: impl Iterator<Item = impl AsRef<str>>) -> String {
    let v: Vec<String> = names.map(|n| n.as_ref().to_string()).collect();
    if v.is_empty() {
        "(none declared)".into()
    } else {
        v.join(", ")
    }
}

struct Checker<'a> {
    sandbox: &'a Sandbox,
    budget: &'a Budget,
    path: Vec<String>,
    found: Vec<Issue>,
    state: HashMap<String, StateDecl>,
    state_order: Vec<String>,
    derived_names: Vec<String>,
    handler_names: Vec<String>,
    ids: HashSet<String>,
    nodes: usize,
    samples: u32,
    points: usize,
    lib: AST,
    fn_arity: HashMap<String, Vec<usize>>,
    derived: Vec<(String, AST)>,
    handlers: HashMap<String, AST>,
    exprs: HashMap<String, AST>,
}

impl<'a> Checker<'a> {
    fn new(sandbox: &'a Sandbox, budget: &'a Budget) -> Self {
        Self {
            sandbox,
            budget,
            path: Vec::new(),
            found: Vec::new(),
            state: HashMap::new(),
            state_order: Vec::new(),
            derived_names: Vec::new(),
            handler_names: Vec::new(),
            ids: HashSet::new(),
            nodes: 0,
            samples: 0,
            points: 0,
            lib: AST::empty(),
            fn_arity: HashMap::new(),
            derived: Vec::new(),
            handlers: HashMap::new(),
            exprs: HashMap::new(),
        }
    }

    fn issue(&mut self, field: impl ToString, message: impl Into<String>) {
        let mut path = self.path.clone();
        let field = field.to_string();
        if !field.is_empty() {
            path.push(field);
        }
        self.found.push(Issue {
            path,
            message: message.into(),
        });
    }

    fn push(&mut self, seg: impl ToString) {
        self.path.push(seg.to_string());
    }

    fn pop(&mut self) {
        self.path.pop();
    }

    fn with_issues(&mut self, f: impl FnOnce(&mut Issues)) {
        let mut v = Issues::default();
        f(&mut v);
        if let Err(ValidationError(found)) = v.finish() {
            for mut i in found {
                let mut path = self.path.clone();
                path.append(&mut i.path);
                self.found.push(Issue {
                    path,
                    message: i.message,
                });
            }
        }
    }

    fn text(&mut self, field: &str, value: &mut String, max: usize) {
        self.with_issues(|v| v.text(field, field, value, max));
    }

    fn opt_text(&mut self, field: &str, value: &mut Option<String>, max: usize) {
        if let Some(s) = value {
            self.text(field, s, max);
        }
    }

    /* -------------------------------------------------------------- */
    /* Top level                                                      */
    /* -------------------------------------------------------------- */

    fn root(&mut self, spec: &mut WidgetSpec) {
        if spec.version != WIDGET_FORMAT_VERSION {
            self.issue(
                "version",
                format!(
                    "version {} is not supported; this app reads version {WIDGET_FORMAT_VERSION}",
                    spec.version
                ),
            );
        }
        self.text("title", &mut spec.title, 120);
        self.with_issues(|v| v.text_max("description", &mut spec.description, 600));

        self.declarations(spec);
        self.script(&spec.script);
        self.derived(&spec.derived);
        self.handlers(&spec.handlers);

        if let Some(init) = &spec.init {
            self.handler_ref("init", init);
        }
        if let Some(tick) = &spec.tick {
            self.push("tick");
            self.handler_ref("run", &tick.run);
            self.flag("running", &tick.running);
            if !(0.005..=0.1).contains(&tick.dt) {
                self.issue(
                    "dt",
                    format!(
                        "dt {} is outside 0.005..=0.1 seconds; 1/60 ≈ 0.0167 is usual",
                        tick.dt
                    ),
                );
            }
            self.pop();
        }

        self.push("root");
        self.element(&mut spec.root, 1);
        self.pop();

        if self.nodes > self.budget.max_nodes {
            self.issue(
                "root",
                format!(
                    "widget has {} nodes (elements, plot layers and shapes) but the limit is {}; split it or simplify",
                    self.nodes, self.budget.max_nodes
                ),
            );
        }
        if self.samples > self.budget.max_samples {
            self.issue(
                "root",
                format!(
                    "plot functions sample {} points in total but the limit is {}; lower `samples`",
                    self.samples, self.budget.max_samples
                ),
            );
        }
        if self.points > self.budget.max_points {
            self.issue(
                "root",
                format!(
                    "literal points and list state hold {} values but the limit is {}",
                    self.points, self.budget.max_points
                ),
            );
        }
    }

    fn name_ok(&mut self, field: &str, name: &str, what: &str) -> bool {
        if !is_identifier(name) {
            self.issue(
                field,
                format!(
                    "{what} name {} must be a lowercase identifier like `speed` or `x0` (letters, digits, _; at most 32 chars)",
                    json(name)
                ),
            );
            return false;
        }
        if RHAI_RESERVED.contains(&name) || PROVIDED.contains(&name) {
            self.issue(
                field,
                format!("{what} name {} is reserved; pick another", json(name)),
            );
            return false;
        }
        true
    }

    fn declarations(&mut self, spec: &WidgetSpec) {
        if spec.state.len() > self.budget.max_state {
            self.issue(
                "state",
                format!(
                    "{} state keys; the limit is {}",
                    spec.state.len(),
                    self.budget.max_state
                ),
            );
        }
        self.push("state");
        for (key, decl) in &spec.state {
            self.push(key);
            self.name_ok("", key, "state");
            self.state_decl(decl);
            self.pop();
            self.state.insert(key.clone(), decl.clone());
            self.state_order.push(key.clone());
        }
        self.pop();

        if spec.derived.len() > self.budget.max_derived {
            self.issue(
                "derived",
                format!(
                    "{} derived values; the limit is {}",
                    spec.derived.len(),
                    self.budget.max_derived
                ),
            );
        }
        for key in spec.derived.keys() {
            self.push("derived");
            if self.name_ok(key, key, "derived") && self.state.contains_key(key) {
                self.issue(
                    key,
                    format!(
                        "{} is both a state key and a derived value; rename one",
                        json(key)
                    ),
                );
            }
            self.pop();
        }
        self.derived_names = spec.derived.keys().cloned().collect();

        if spec.handlers.len() > self.budget.max_handlers {
            self.issue(
                "handlers",
                format!(
                    "{} handlers; the limit is {}",
                    spec.handlers.len(),
                    self.budget.max_handlers
                ),
            );
        }
        for key in spec.handlers.keys() {
            self.push("handlers");
            self.name_ok(key, key, "handler");
            self.pop();
        }
        self.handler_names = spec.handlers.keys().cloned().collect();
    }

    fn state_decl(&mut self, decl: &StateDecl) {
        let finite = |x: f64| x.is_finite();
        match decl {
            StateDecl::Number { init, min, max } => {
                if !finite(*init)
                    || min.is_some_and(|m| !finite(m))
                    || max.is_some_and(|m| !finite(m))
                {
                    self.issue("", "numbers must be finite");
                }
                self.bounds(*init, *min, *max);
            }
            StateDecl::Int { init, min, max } => {
                self.bounds(*init as f64, min.map(|m| m as f64), max.map(|m| m as f64));
            }
            StateDecl::Bool { .. } => {}
            StateDecl::Text { init, max_len } => {
                let max = max_len.unwrap_or(200) as usize;
                if max > self.budget.max_text_chars {
                    self.issue(
                        "maxLen",
                        format!("maxLen must be at most {}", self.budget.max_text_chars),
                    );
                }
                if init.chars().count() > max {
                    self.issue("init", format!("init is longer than maxLen {max}"));
                }
            }
            StateDecl::Choice { init, options } => {
                if options.len() < 2 || options.len() > 8 {
                    self.issue("options", "a choice needs 2..=8 options");
                }
                let unique: HashSet<_> = options.iter().collect();
                if unique.len() != options.len() {
                    self.issue("options", "options must be unique");
                }
                if !options.contains(init) {
                    self.issue(
                        "init",
                        format!(
                            "init {} is not one of options {}",
                            json(init),
                            serde_json::to_string(options).unwrap_or_default()
                        ),
                    );
                }
            }
            StateDecl::List { init, max_len } => {
                if init.iter().any(|x| !x.is_finite()) {
                    self.issue("init", "numbers must be finite");
                }
                self.list_len(init.len(), *max_len);
            }
            StateDecl::Points { init, max_len } => {
                if init.iter().flatten().any(|x| !x.is_finite()) {
                    self.issue("init", "numbers must be finite");
                }
                self.list_len(init.len(), *max_len);
            }
        }
    }

    fn bounds(&mut self, init: f64, min: Option<f64>, max: Option<f64>) {
        if let (Some(lo), Some(hi)) = (min, max)
            && lo >= hi
        {
            self.issue("min", format!("min {lo} must be less than max {hi}"));
        }
        if min.is_some_and(|lo| init < lo) || max.is_some_and(|hi| init > hi) {
            self.issue("init", format!("init {init} is outside [min, max]"));
        }
    }

    fn list_len(&mut self, len: usize, max_len: Option<u32>) {
        let cap = max_len.map_or(self.budget.max_points, |m| m as usize);
        if cap > self.budget.max_points {
            self.issue(
                "maxLen",
                format!("maxLen must be at most {}", self.budget.max_points),
            );
        }
        if len > cap {
            self.issue("init", format!("init has {len} items but maxLen is {cap}"));
        }
        self.points += len;
    }

    fn script(&mut self, script: &str) {
        if script.chars().count() > self.budget.max_script_chars {
            self.issue(
                "script",
                format!(
                    "script is longer than {} characters; keep only what the widget needs",
                    self.budget.max_script_chars
                ),
            );
            return;
        }
        if script.trim().is_empty() {
            return;
        }
        match self.sandbox.engine.compile(script) {
            Err(e) => {
                let err = crate::sandbox::syntax_error(&e, "script");
                self.issue("script", err.message);
            }
            Ok(ast) => {
                if has_statements(&ast) {
                    self.issue(
                        "script",
                        "script may only contain `fn` definitions; put starting values in `state`, constants in `derived`, and code that changes state in `handlers`",
                    );
                }
                for f in ast.iter_functions() {
                    if self.state.contains_key(f.name)
                        || self.derived_names.iter().any(|d| d == f.name)
                    {
                        self.issue("script", format!("function `{}` has the same name as a state or derived value; rename it", f.name));
                    }
                    self.fn_arity
                        .entry(f.name.to_string())
                        .or_default()
                        .push(f.params.len());
                }
                self.lib = ast.clone_functions_only();
            }
        }
    }

    fn derived(&mut self, derived: &IndexMap<String, String>) {
        self.push("derived");
        for (name, src) in derived {
            if let Some(ast) = self.compile_expr(name, src.trim()) {
                self.derived.push((name.clone(), ast));
            }
        }
        self.pop();
    }

    fn handlers(&mut self, handlers: &IndexMap<String, String>) {
        self.push("handlers");
        for (name, src) in handlers {
            if src.chars().count() > self.budget.max_handler_chars {
                self.issue(name, format!("handler is longer than {} characters; move shared logic into `script` functions", self.budget.max_handler_chars));
                continue;
            }
            match self.sandbox.engine.compile(src) {
                Err(e) => self.issue(name, crate::sandbox::syntax_error(&e, "").message),
                Ok(ast) => {
                    if ast.has_functions() {
                        self.issue(name, "define functions in `script`, not inside a handler");
                    }
                    for key in self.assigned_names(src) {
                        if self.derived_names.contains(&key) {
                            self.issue(name, format!("`{key}` is a derived value and cannot be assigned; assign the state it is computed from"));
                        }
                    }
                    self.handlers.insert(name.clone(), self.lib.merge(&ast));
                }
            }
        }
        self.pop();
    }

    /// Identifiers directly followed by an assignment operator. A cheap
    /// lexical scan, only used to give a clearer message than the runtime's.
    fn assigned_names(&self, src: &str) -> Vec<String> {
        let bytes = src.as_bytes();
        let mut out = Vec::new();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
                let start = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                let word = &src[start..i];
                let rest = src[i..].trim_start();
                let preceded_by_let = src[..start].trim_end().ends_with("let")
                    || src[..start].trim_end().ends_with("const");
                let assigns = ["+=", "-=", "*=", "/="]
                    .iter()
                    .any(|op| rest.starts_with(op))
                    || (rest.starts_with('=') && !rest.starts_with("=="));
                if assigns && !preceded_by_let && (start == 0 || bytes[start - 1] != b'.') {
                    out.push(word.to_string());
                }
            } else {
                i += 1;
            }
        }
        out
    }

    fn compile_expr(&mut self, field: &str, src: &str) -> Option<AST> {
        if src.is_empty() {
            self.issue(field, "expression is empty");
            return None;
        }
        if src.chars().count() > self.budget.max_expr_chars {
            self.issue(
                field,
                format!("expression is longer than {} characters; move the logic into a `script` function", self.budget.max_expr_chars),
            );
            return None;
        }
        if let Some(ast) = self.exprs.get(src) {
            return Some(ast.clone());
        }
        match self.sandbox.engine.compile_expression(src) {
            Err(e) => {
                self.issue(
                    field,
                    format!(
                        "{} in expression {}",
                        crate::sandbox::syntax_error(&e, "").message,
                        json(src)
                    ),
                );
                None
            }
            Ok(ast) => {
                let merged = self.lib.merge(&ast);
                self.exprs.insert(src.to_string(), merged.clone());
                Some(merged)
            }
        }
    }

    /* -------------------------------------------------------------- */
    /* Value checks                                                   */
    /* -------------------------------------------------------------- */

    fn expr_string(&mut self, field: &str, s: &str, what: &str) {
        match s.strip_prefix('=') {
            Some(src) => {
                self.compile_expr(field, src.trim());
            }
            None => self.issue(
                field,
                format!("{} is not {what}; dynamic values are strings starting with \"=\", e.g. \"={}\"", json(s), s.trim()),
            ),
        }
    }

    fn num(&mut self, field: &str, n: &Num) {
        match n {
            Num::Lit(x) if !x.is_finite() => self.issue(field, "number must be finite"),
            Num::Lit(_) => {}
            Num::Expr(s) => self.expr_string(field, s, "a number"),
        }
    }

    fn opt_num(&mut self, field: &str, n: &Option<Num>) {
        if let Some(n) = n {
            self.num(field, n);
        }
    }

    fn point(&mut self, field: &str, p: &Point) {
        self.push(field);
        self.num("0", &p[0]);
        self.num("1", &p[1]);
        self.pop();
    }

    fn flag(&mut self, field: &str, f: &Flag) {
        if let Flag::Expr(s) = f {
            self.expr_string(field, s, "true, false or an expression");
        }
    }

    fn color(&mut self, field: &str, c: &ColorVal) {
        if let ColorVal::Expr(s) = c {
            if s.starts_with('=') {
                self.expr_string(field, s, "");
            } else {
                let names: Vec<String> = all_color_names();
                self.issue(
                    field,
                    format!(
                        "{} is not a colour token; use one of {} (raw colours are not allowed), or \"=expr\" returning one",
                        json(s),
                        names.join(", ")
                    ),
                );
            }
        }
    }

    fn opt_color(&mut self, field: &str, c: &Option<ColorVal>) {
        if let Some(c) = c {
            self.color(field, c);
        }
    }

    fn points(&mut self, field: &str, p: &PointList) {
        match p {
            PointList::Lit(items) => {
                self.points += items.len();
                self.push(field);
                for (i, pt) in items.iter().enumerate() {
                    self.point(&i.to_string(), pt);
                }
                self.pop();
            }
            PointList::Expr(s) => self.expr_string(field, s, "a list of points"),
        }
    }

    fn num_list(&mut self, field: &str, l: &NumList) {
        match l {
            NumList::Lit(items) => {
                self.points += items.len();
                self.push(field);
                for (i, n) in items.iter().enumerate() {
                    self.num(&i.to_string(), n);
                }
                self.pop();
            }
            NumList::Expr(s) => self.expr_string(field, s, "a list of numbers"),
        }
    }

    fn text_list(&mut self, field: &str, l: &TextList) {
        if let TextList::Expr(s) = l {
            self.expr_string(field, s, "a list of strings");
        }
    }

    /// Text that may hold `{{expr}}`.
    fn template(&mut self, field: &str, value: &mut String, max: usize, required: bool) {
        if required {
            self.text(field, value, max);
        } else {
            self.with_issues(|v| v.text_max(field, value, max));
        }
        match template_parts(value) {
            Err(msg) => self.issue(field, msg),
            Ok(parts) => {
                let exprs: Vec<String> = parts
                    .into_iter()
                    .filter_map(|p| {
                        if let Part::Expr(e) = p {
                            Some(e.to_string())
                        } else {
                            None
                        }
                    })
                    .collect();
                for e in exprs {
                    self.compile_expr(field, &e);
                }
            }
        }
    }

    fn opt_template(&mut self, field: &str, value: &mut Option<String>, max: usize) {
        if let Some(s) = value {
            self.template(field, s, max, true);
        }
    }

    fn handler_ref(&mut self, field: &str, name: &str) {
        if !self.handler_names.iter().any(|h| h == name) {
            self.issue(
                field,
                format!(
                    "handler {} is not defined; `handlers` has: {}",
                    json(name),
                    expected_list(self.handler_names.iter())
                ),
            );
        }
    }

    fn opt_handler_ref(&mut self, field: &str, name: &Option<String>) {
        if let Some(n) = name {
            self.handler_ref(field, n);
        }
    }

    fn fn_ref(&mut self, field: &str, name: &str) {
        match self.fn_arity.get(name) {
            Some(arities) if arities.contains(&1) => {}
            Some(_) => self.issue(field, format!("function `{name}` must take exactly one parameter, x")),
            None => self.issue(
                field,
                format!(
                    "function {} is not defined in `script`; add `fn {name}(x) {{ ... }}` (defined: {})",
                    json(name),
                    expected_list(self.fn_arity.keys())
                ),
            ),
        }
    }

    /// `key` must be a state key of one of `types`.
    fn bind(&mut self, field: &str, key: &str, types: &[&str]) -> Option<StateDecl> {
        match self.state.get(key) {
            Some(decl) if types.contains(&decl.type_name()) => Some(decl.clone()),
            Some(decl) => {
                self.issue(
                    field,
                    format!(
                        "state {} is {} but this needs {}",
                        json(key),
                        decl.type_name(),
                        types.join(" or ")
                    ),
                );
                None
            }
            None => {
                let mut msg = format!("{} is not a state key", json(key));
                if self.derived_names.iter().any(|d| d == key) {
                    msg.push_str(" (it is a derived value, which controls cannot change)");
                }
                let candidates: Vec<&String> = self
                    .state_order
                    .iter()
                    .filter(|k| types.contains(&self.state[*k].type_name()))
                    .collect();
                msg.push_str(&format!(
                    "; {} state keys: {}",
                    types.join("/"),
                    expected_list(candidates.iter())
                ));
                self.issue(field, msg);
                None
            }
        }
    }

    fn id(&mut self, id: &Option<String>, required_for: Option<&str>) {
        match id {
            Some(id) => {
                if id.is_empty()
                    || id.len() > 64
                    || !id
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))
                {
                    self.issue(
                        "id",
                        format!(
                            "id {} must be 1..=64 characters of letters, digits, - and _",
                            json(id)
                        ),
                    );
                }
                if !self.ids.insert(id.clone()) {
                    self.issue(
                        "id",
                        format!(
                            "id {} is used twice; ids must be unique within a widget",
                            json(id)
                        ),
                    );
                }
            }
            None => {
                if let Some(kind) = required_for {
                    self.issue(
                        "id",
                        format!("a {kind} needs an `id` so its result can be reported"),
                    );
                }
            }
        }
    }

    /* -------------------------------------------------------------- */
    /* Tree                                                           */
    /* -------------------------------------------------------------- */

    fn children(&mut self, children: &mut [Element], depth: usize, min: usize) {
        if children.len() < min {
            self.issue("children", format!("needs at least {min} child element(s)"));
        }
        for (i, child) in children.iter_mut().enumerate() {
            self.push("children");
            self.push(i);
            self.element(child, depth + 1);
            self.pop();
            self.pop();
        }
    }

    fn element(&mut self, el: &mut Element, depth: usize) {
        self.nodes += 1;
        if depth > self.budget.max_depth {
            self.issue(
                "",
                format!(
                    "nested {depth} levels deep; the limit is {}",
                    self.budget.max_depth
                ),
            );
            return;
        }
        let needs_id = match el.node {
            Node::Exercise { .. } => Some("exercise"),
            Node::Prediction { .. } => Some("prediction"),
            _ => None,
        };
        self.id(&el.id, needs_id);
        if let Some(show) = &el.show {
            self.flag("show", show);
        }
        let max_text = self.budget.max_text_chars;
        match &mut el.node {
            Node::Stack { children, .. } | Node::Row { children, .. } => {
                self.children(children, depth, 1)
            }
            Node::Grid {
                children, columns, ..
            } => {
                if !(1..=4).contains(columns) {
                    self.issue("columns", "columns must be 1..=4");
                }
                self.children(children, depth, 1);
            }
            Node::Card {
                title, children, ..
            } => {
                self.opt_template("title", title, 120);
                self.children(children, depth, 1);
            }
            Node::Section {
                title, children, ..
            } => {
                self.template("title", title, 120, true);
                self.children(children, depth, 1);
            }
            Node::Markdown { text } => self.template("text", text, max_text, true),
            Node::Math { tex, .. } => self.template("tex", tex, 1000, true),
            Node::Slider {
                bind,
                label,
                min,
                max,
                step,
                format,
                on_change,
            } => {
                self.bind("bind", bind, &["number", "int"]);
                self.text("label", label, 80);
                self.range(min, max, step);
                if let Some(f) = format {
                    self.format("format", f);
                }
                self.opt_handler_ref("onChange", on_change);
            }
            Node::Stepper {
                bind,
                label,
                min,
                max,
                step,
                on_change,
            } => {
                self.bind("bind", bind, &["number", "int"]);
                self.text("label", label, 80);
                self.range(min, max, step);
                self.opt_handler_ref("onChange", on_change);
            }
            Node::Toggle {
                bind,
                label,
                on_change,
            } => {
                self.bind("bind", bind, &["bool"]);
                self.text("label", label, 80);
                self.opt_handler_ref("onChange", on_change);
            }
            Node::Choice {
                bind,
                label,
                on_change,
            } => {
                self.bind("bind", bind, &["choice"]);
                self.opt_text("label", label, 80);
                self.opt_handler_ref("onChange", on_change);
            }
            Node::TextInput {
                bind,
                label,
                placeholder,
                on_change,
            } => {
                self.bind("bind", bind, &["text"]);
                self.text("label", label, 80);
                self.opt_text("placeholder", placeholder, 120);
                self.opt_handler_ref("onChange", on_change);
            }
            Node::NumberInput {
                bind,
                label,
                min,
                max,
                step,
                on_change,
            } => {
                self.bind("bind", bind, &["number", "int"]);
                self.text("label", label, 80);
                self.opt_num("min", min);
                self.opt_num("max", max);
                self.opt_num("step", step);
                if let (Some(Num::Lit(lo)), Some(Num::Lit(hi))) = (min, max)
                    && lo >= hi
                {
                    self.issue("min", format!("min {lo} must be less than max {hi}"));
                }
                self.opt_handler_ref("onChange", on_change);
            }
            Node::Button {
                label, on, enabled, ..
            } => {
                self.template("label", label, 60, true);
                self.handler_ref("on", on);
                if let Some(f) = enabled {
                    self.flag("enabled", f);
                }
            }
            Node::Readout {
                label,
                value,
                format,
                ..
            } => {
                self.text("label", label, 80);
                self.num("value", value);
                self.format("format", format);
            }
            Node::Table {
                columns,
                rows,
                highlight_row,
            } => {
                if columns.is_empty() || columns.len() > self.budget.max_table_columns {
                    self.issue(
                        "columns",
                        format!(
                            "a table needs 1..={} columns",
                            self.budget.max_table_columns
                        ),
                    );
                }
                self.with_issues(|v| v.texts("columns", "column", columns, 60));
                if rows.len() > self.budget.max_table_rows {
                    self.issue(
                        "rows",
                        format!(
                            "a table may have at most {} rows",
                            self.budget.max_table_rows
                        ),
                    );
                }
                for (i, row) in rows.iter_mut().enumerate() {
                    self.push("rows");
                    self.push(i);
                    if row.len() != columns.len() {
                        self.issue(
                            "",
                            format!(
                                "row has {} cells but there are {} columns",
                                row.len(),
                                columns.len()
                            ),
                        );
                    }
                    for (j, cell) in row.iter_mut().enumerate() {
                        self.template(&j.to_string(), cell, 200, false);
                    }
                    self.pop();
                    self.pop();
                }
                self.opt_num("highlightRow", highlight_row);
            }
            Node::Meter {
                label,
                value,
                min,
                max,
                format,
                ..
            } => {
                self.text("label", label, 80);
                self.num("value", value);
                self.num("min", min);
                self.num("max", max);
                self.lit_order(min, max);
                self.format("format", format);
            }
            Node::Badge { text, .. } => self.template("text", text, 60, true),
            Node::Plot { x, y, layers, .. } => {
                self.axis("x", x);
                self.axis("y", y);
                if layers.is_empty() {
                    self.issue("layers", "a plot needs at least one layer");
                }
                for (i, layer) in layers.iter_mut().enumerate() {
                    self.push("layers");
                    self.push(i);
                    self.layer(layer);
                    self.pop();
                    self.pop();
                }
            }
            Node::Canvas { view, shapes, .. } => {
                for (axis, [lo, hi]) in [("x", view.x), ("y", view.y)] {
                    if !(lo.is_finite() && hi.is_finite() && lo < hi) {
                        self.push("view");
                        self.issue(
                            axis,
                            format!("view.{axis} must be [min, max] with min < max"),
                        );
                        self.pop();
                    }
                }
                if shapes.is_empty() {
                    self.issue("shapes", "a canvas needs at least one shape");
                }
                self.shapes(shapes, depth);
            }
            Node::Graph { nodes, edges, .. } => self.graph(nodes, edges),
            Node::Timeline { events, current } => {
                if events.is_empty() || events.len() > self.budget.max_timeline_events {
                    self.issue(
                        "events",
                        format!(
                            "a timeline needs 1..={} events",
                            self.budget.max_timeline_events
                        ),
                    );
                }
                for (i, e) in events.iter_mut().enumerate() {
                    self.push("events");
                    self.push(i);
                    self.text("at", &mut e.at, 40);
                    self.text("title", &mut e.title, 120);
                    self.opt_template("detail", &mut e.detail, 600);
                    self.pop();
                    self.pop();
                }
                self.opt_num("current", current);
            }
            Node::BarChart {
                values,
                labels,
                max,
                color,
                highlight,
                format,
                ..
            } => {
                self.num_list("values", values);
                if let (NumList::Lit(v), Some(TextList::Lit(l))) = (&*values, &*labels)
                    && v.len() != l.len()
                {
                    self.issue(
                        "labels",
                        format!(
                            "{} labels for {} values; give one label per value",
                            l.len(),
                            v.len()
                        ),
                    );
                }
                if let NumList::Lit(v) = values
                    && v.len() > 60
                {
                    self.issue("values", "a bar chart may have at most 60 bars");
                }
                if let Some(l) = labels {
                    self.text_list("labels", l);
                }
                self.opt_num("max", max);
                self.color("color", color);
                if let Some(h) = highlight {
                    self.num_list("highlight", h);
                }
                self.format("format", format);
            }
            Node::Image { asset, alt, .. } => {
                if !is_asset_path(asset) {
                    self.issue(
                        "asset",
                        format!(
                            "{} is not a trusted asset path; use a relative path into the course's assets such as \"diagrams/heart.png\" (no URL, no ..)",
                            json(asset)
                        ),
                    );
                }
                self.text("alt", alt, 300);
            }
            Node::Sound { label, .. } => self.text("label", label, 60),
            Node::Exercise { exercise } => {
                self.push("exercise");
                self.with_issues(|v| exercise.validate(v));
                self.pop();
            }
            Node::Prediction {
                prompt,
                check,
                bind,
                on_commit,
                explain,
            } => {
                self.template("prompt", prompt, 600, true);
                self.push("check");
                let kind = match check {
                    PredictionCheck::Choice { options, answer } => {
                        self.with_issues(|v| {
                            v.len("options", options.len(), 2, 6);
                            v.texts("options", "option", options, 200);
                            v.text("answer", "answer", answer, 200);
                        });
                        if !options.contains(answer) {
                            self.issue(
                                "answer",
                                format!(
                                    "answer {} is not one of options {}; repeat the correct option verbatim",
                                    json(answer),
                                    serde_json::to_string(options).unwrap_or_default()
                                ),
                            );
                        }
                        "text"
                    }
                    PredictionCheck::Number {
                        answer,
                        tolerance,
                        unit,
                    } => {
                        self.num("answer", answer);
                        if !(tolerance.is_finite() && *tolerance >= 0.0) {
                            self.issue("tolerance", "tolerance must be a finite number ≥ 0");
                        }
                        self.opt_text("unit", unit, 20);
                        "number"
                    }
                };
                self.pop();
                if let Some(b) = bind {
                    let types: &[&str] = if kind == "text" {
                        &["text", "choice"]
                    } else {
                        &["number"]
                    };
                    self.bind("bind", b, types);
                }
                self.opt_handler_ref("onCommit", on_commit);
                self.opt_template("explain", explain, 1200);
            }
        }
    }

    fn lit_order(&mut self, min: &Num, max: &Num) {
        if let (Num::Lit(lo), Num::Lit(hi)) = (min, max)
            && lo >= hi
        {
            self.issue("min", format!("min {lo} must be less than max {hi}"));
        }
    }

    fn range(&mut self, min: &Num, max: &Num, step: &Option<Num>) {
        self.num("min", min);
        self.num("max", max);
        self.opt_num("step", step);
        self.lit_order(min, max);
        if let Some(Num::Lit(s)) = step
            && *s <= 0.0
        {
            self.issue("step", "step must be greater than 0");
        }
    }

    fn format(&mut self, field: &str, f: &mut Format) {
        self.push(field);
        if let Some(d) = f.decimals
            && d > 6
        {
            self.issue("decimals", "decimals must be 0..=6");
        }
        self.opt_text("unit", &mut f.unit, 20);
        self.pop();
    }

    fn axis(&mut self, field: &str, a: &mut Axis) {
        self.push(field);
        self.num("min", &a.min);
        self.num("max", &a.max);
        self.lit_order(&a.min, &a.max);
        self.opt_text("label", &mut a.label, 60);
        self.pop();
    }

    fn layer(&mut self, layer: &mut Layer) {
        self.nodes += 1;
        match layer {
            Layer::Function {
                func,
                color,
                label,
                domain,
                samples,
                ..
            } => {
                self.fn_ref("fn", func);
                self.color("color", color);
                self.opt_text("label", label, 60);
                if let Some([a, b]) = domain {
                    self.push("domain");
                    self.num("0", a);
                    self.num("1", b);
                    self.pop();
                }
                let n = samples.unwrap_or(DEFAULT_SAMPLES);
                if !(2..=1000).contains(&n) {
                    self.issue("samples", "samples must be 2..=1000");
                }
                self.samples += n;
            }
            Layer::Line {
                points,
                color,
                label,
                ..
            } => {
                self.points("points", points);
                self.color("color", color);
                self.opt_text("label", label, 60);
            }
            Layer::Points {
                points,
                color,
                label,
            } => {
                self.points("points", points);
                self.color("color", color);
                self.opt_text("label", label, 60);
            }
            Layer::Segment {
                from,
                to,
                color,
                label,
                ..
            } => {
                self.point("from", from);
                self.point("to", to);
                self.color("color", color);
                self.opt_text("label", label, 60);
            }
            Layer::Vector {
                from,
                to,
                color,
                label,
            } => {
                if let Some(f) = from {
                    self.point("from", f);
                }
                self.point("to", to);
                self.color("color", color);
                self.opt_template("label", label, 60);
            }
            Layer::Area {
                func,
                from,
                to,
                color,
            } => {
                self.fn_ref("fn", func);
                self.num("from", from);
                self.num("to", to);
                self.color("color", color);
                self.samples += DEFAULT_SAMPLES;
            }
            Layer::Label {
                at, text, color, ..
            } => {
                self.point("at", at);
                self.template("text", text, 120, true);
                self.color("color", color);
            }
            Layer::Handle {
                x,
                y,
                color,
                label,
                on_change,
            } => {
                let mut draggable = false;
                for (field, n) in [("x", &*x), ("y", &*y)] {
                    match n {
                        Num::Expr(s) if !s.starts_with('=') => {
                            draggable = true;
                            self.bind(field, s, &["number"]);
                        }
                        _ => self.num(field, n),
                    }
                }
                if !draggable {
                    self.issue(
                        "",
                        "a handle needs at least one draggable axis: set `x` or `y` to a number state key (no \"=\"), e.g. \"x\": \"x0\"",
                    );
                }
                self.color("color", color);
                self.opt_template("label", label, 60);
                self.opt_handler_ref("onChange", on_change);
            }
        }
    }

    fn shapes(&mut self, shapes: &mut [Shape], depth: usize) {
        for (i, shape) in shapes.iter_mut().enumerate() {
            self.push("shapes");
            self.push(i);
            self.shape(shape, depth);
            self.pop();
            self.pop();
        }
    }

    fn shape(&mut self, shape: &mut Shape, depth: usize) {
        self.nodes += 1;
        match shape {
            Shape::Circle {
                at,
                r,
                fill,
                stroke,
            } => {
                self.point("at", at);
                self.num("r", r);
                self.fill_or_stroke(fill, stroke);
            }
            Shape::Rect {
                at,
                size,
                fill,
                stroke,
            } => {
                self.point("at", at);
                self.point("size", size);
                self.fill_or_stroke(fill, stroke);
            }
            Shape::Line {
                from, to, color, ..
            }
            | Shape::Arrow {
                from, to, color, ..
            } => {
                self.point("from", from);
                self.point("to", to);
                self.color("color", color);
            }
            Shape::Polyline {
                points,
                color,
                fill,
                ..
            } => {
                self.points("points", points);
                self.color("color", color);
                self.opt_color("fill", fill);
            }
            Shape::Text {
                at, text, color, ..
            } => {
                self.point("at", at);
                self.template("text", text, 120, true);
                self.color("color", color);
            }
            Shape::Group {
                shapes,
                translate,
                rotate,
                scale,
                show,
            } => {
                if depth + 1 > self.budget.max_depth {
                    self.issue(
                        "",
                        format!("groups nest deeper than {}", self.budget.max_depth),
                    );
                    return;
                }
                if let Some(t) = translate {
                    self.point("translate", t);
                }
                self.opt_num("rotate", rotate);
                self.opt_num("scale", scale);
                if let Some(s) = show {
                    self.flag("show", s);
                }
                if shapes.is_empty() {
                    self.issue("shapes", "a group needs at least one shape");
                }
                self.shapes(shapes, depth + 1);
            }
        }
    }

    fn fill_or_stroke(&mut self, fill: &Option<ColorVal>, stroke: &Option<ColorVal>) {
        if fill.is_none() && stroke.is_none() {
            self.issue(
                "fill",
                "give `fill`, `stroke` or both, or the shape is invisible",
            );
        }
        self.opt_color("fill", fill);
        self.opt_color("stroke", stroke);
    }

    fn graph(&mut self, nodes: &mut [GraphNode], edges: &mut [GraphEdge]) {
        if nodes.is_empty() || nodes.len() > self.budget.max_graph_nodes {
            self.issue(
                "nodes",
                format!("a graph needs 1..={} nodes", self.budget.max_graph_nodes),
            );
        }
        if edges.len() > self.budget.max_graph_edges {
            self.issue(
                "edges",
                format!(
                    "a graph may have at most {} edges",
                    self.budget.max_graph_edges
                ),
            );
        }
        self.nodes += nodes.len() + edges.len();
        let mut ids = HashSet::new();
        let placed = nodes.iter().filter(|n| n.at.is_some()).count();
        if placed != 0 && placed != nodes.len() {
            self.issue(
                "nodes",
                "give `at` for every node or for none (then the layout is automatic)",
            );
        }
        for (i, n) in nodes.iter_mut().enumerate() {
            self.push("nodes");
            self.push(i);
            if !ids.insert(n.id.clone()) {
                self.issue("id", format!("node id {} is used twice", json(&n.id)));
            }
            self.text("id", &mut n.id, 40);
            self.opt_template("label", &mut n.label, 40);
            if let Some([x, y]) = n.at
                && !((0.0..=1.0).contains(&x) && (0.0..=1.0).contains(&y))
            {
                self.issue("at", "at must be [x, y] with both in 0..=1");
            }
            self.color("color", &n.color);
            self.pop();
            self.pop();
        }
        let node_ids: Vec<String> = nodes.iter().map(|n| n.id.clone()).collect();
        for (i, e) in edges.iter_mut().enumerate() {
            self.push("edges");
            self.push(i);
            for (field, id) in [("from", &e.from), ("to", &e.to)] {
                if !node_ids.contains(id) {
                    self.issue(
                        field,
                        format!(
                            "{} is not a node id; nodes: {}",
                            json(id),
                            expected_list(node_ids.iter())
                        ),
                    );
                }
            }
            self.opt_template("label", &mut e.label, 40);
            self.color("color", &e.color);
            self.pop();
            self.pop();
        }
    }
}

pub(crate) fn all_color_names() -> Vec<String> {
    use crate::tokens::ColorToken as C;
    [
        C::Accent,
        C::AccentSoft,
        C::Ink,
        C::InkSoft,
        C::InkFaint,
        C::Correct,
        C::CorrectSoft,
        C::Wrong,
        C::WrongSoft,
        C::Gold,
        C::Olive,
        C::Cream,
        C::Paper,
        C::Series1,
        C::Series2,
        C::Series3,
        C::Series4,
        C::Series5,
    ]
    .iter()
    .map(|c| {
        serde_json::to_value(c)
            .ok()
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_default()
    })
    .collect()
}

fn is_asset_path(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 200
        && !s.contains("://")
        && !s.starts_with('/')
        && !s
            .split('/')
            .any(|seg| seg.is_empty() || seg == "." || seg == "..")
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./".contains(c))
        && [".png", ".jpg", ".jpeg", ".webp", ".svg", ".gif"]
            .iter()
            .any(|ext| s.to_ascii_lowercase().ends_with(ext))
}

use indexmap::IndexMap;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates() {
        assert_eq!(
            template_parts("a {{x}} b").unwrap(),
            vec![Part::Lit("a "), Part::Expr("x"), Part::Lit(" b")]
        );
        assert!(template_parts("a {{x").is_err());
        assert!(template_parts("{{ }}").is_err());
        assert_eq!(
            template_parts("$\\frac{a}{b}$").unwrap(),
            vec![Part::Lit("$\\frac{a}{b}$")]
        );
    }

    #[test]
    fn statements_detected() {
        let engine = rhai::Engine::new();
        assert!(!has_statements(
            &engine.compile("fn f(x) { x * 2 }").unwrap()
        ));
        assert!(has_statements(
            &engine.compile("fn f(x) { x } let g = 9.8;").unwrap()
        ));
    }

    #[test]
    fn asset_paths() {
        assert!(is_asset_path("diagrams/heart.png"));
        assert!(!is_asset_path("https://x.com/a.png"));
        assert!(!is_asset_path("../secret.png"));
        assert!(!is_asset_path("/etc/a.png"));
        assert!(!is_asset_path("a.exe"));
    }

    #[test]
    fn assignment_scan() {
        let sandbox = Sandbox::new(&Limits::default(), 0);
        let budget = Budget::default();
        let c = Checker::new(&sandbox, &budget);
        assert_eq!(
            c.assigned_names("a = 1; let b = 2; c += 3; if d == 2 { e -= 1 }"),
            ["a", "c", "e"]
        );
    }
}
