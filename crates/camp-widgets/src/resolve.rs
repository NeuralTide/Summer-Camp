//! The resolved tree: what the renderer draws.
//!
//! Every expression is evaluated, every template filled, every colour a
//! token, every function sampled, every number formatted, hidden nodes
//! dropped. The renderer maps these one-to-one onto app components and never
//! runs script.

use std::collections::HashMap;

use camp_core::Exercise;
use rhai::Dynamic;
use serde::Serialize;

use crate::instance::{
    HandleBinding, PredictionStatus, Value, WidgetInstance, number, point, type_error,
};
use crate::sandbox::ScriptError;
use crate::spec::*;
use crate::tokens::{Align, ColorToken, Height, SoundCue, Space, Stroke, TextSize, Tone};
use crate::validate::{DEFAULT_SAMPLES, Part, template_parts};

/// A resolved node. `path` is its spec path (`root.children.2`): stable
/// across re-resolves, so the renderer can key view state on it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RElement {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub node: RNode,
}

impl RElement {
    pub(crate) fn placeholder() -> Self {
        Self {
            path: "root".into(),
            id: None,
            node: RNode::Stack {
                children: vec![],
                gap: Space::Md,
                align: Align::Start,
            },
        }
    }

    /// Depth-first search by element id.
    pub fn find(&self, id: &str) -> Option<&RElement> {
        if self.id.as_deref() == Some(id) {
            return Some(self);
        }
        self.node.children().iter().find_map(|c| c.find(id))
    }

    /// Depth-first search by spec path.
    pub fn at_path(&self, path: &str) -> Option<&RElement> {
        if self.path == path {
            return Some(self);
        }
        self.node.children().iter().find_map(|c| c.at_path(path))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RNode {
    Stack {
        children: Vec<RElement>,
        gap: Space,
        align: Align,
    },
    Row {
        children: Vec<RElement>,
        gap: Space,
        align: Align,
        wrap: bool,
    },
    Grid {
        children: Vec<RElement>,
        columns: u8,
        gap: Space,
    },
    Card {
        title: Option<String>,
        tone: Tone,
        children: Vec<RElement>,
    },
    Section {
        title: String,
        children: Vec<RElement>,
        collapsed: bool,
    },
    Markdown {
        text: String,
    },
    Math {
        tex: String,
        display: bool,
    },
    Slider {
        bind: String,
        label: String,
        value: f64,
        min: f64,
        max: f64,
        step: Option<f64>,
        text: String,
    },
    Stepper {
        bind: String,
        label: String,
        value: f64,
        min: f64,
        max: f64,
        step: f64,
        text: String,
    },
    Toggle {
        bind: String,
        label: String,
        value: bool,
    },
    Choice {
        bind: String,
        label: Option<String>,
        options: Vec<String>,
        value: String,
    },
    TextInput {
        bind: String,
        label: String,
        placeholder: Option<String>,
        value: String,
    },
    NumberInput {
        bind: String,
        label: String,
        value: f64,
        min: Option<f64>,
        max: Option<f64>,
        step: Option<f64>,
    },
    /// Dispatch `Event::Press { handler }` when pressed.
    Button {
        label: String,
        handler: String,
        tone: Tone,
        enabled: bool,
    },
    Readout {
        label: String,
        value: f64,
        text: String,
        tone: Tone,
    },
    Table {
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
        highlight_row: Option<usize>,
    },
    Meter {
        label: String,
        value: f64,
        min: f64,
        max: f64,
        fraction: f64,
        text: String,
        tone: Tone,
    },
    Badge {
        text: String,
        tone: Tone,
    },
    Plot {
        x: RAxis,
        y: RAxis,
        layers: Vec<RLayer>,
        height: Height,
        equal_aspect: bool,
    },
    Canvas {
        view: View,
        shapes: Vec<RShape>,
        height: Height,
    },
    Graph {
        nodes: Vec<RGraphNode>,
        edges: Vec<RGraphEdge>,
        directed: bool,
        height: Height,
    },
    Timeline {
        events: Vec<RTimelineEvent>,
        current: Option<usize>,
    },
    BarChart {
        bars: Vec<RBar>,
        max: f64,
        height: Height,
    },
    Image {
        asset: String,
        alt: String,
        height: Height,
    },
    Sound {
        cue: SoundCue,
        label: String,
    },
    Exercise {
        exercise: Exercise,
    },
    Prediction {
        prompt: String,
        check: RPredictionCheck,
        /// `None` until the learner commits.
        status: Option<PredictionStatus>,
        /// Present only after committing.
        explain: Option<String>,
    },
}

impl RNode {
    pub fn children(&self) -> &[RElement] {
        match self {
            Self::Stack { children, .. }
            | Self::Row { children, .. }
            | Self::Grid { children, .. }
            | Self::Card { children, .. }
            | Self::Section { children, .. } => children,
            _ => &[],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RAxis {
    pub min: f64,
    pub max: f64,
    pub label: Option<String>,
    pub grid: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RLayer {
    /// Polyline runs; a gap (non-finite value) starts a new run. `func` is
    /// set for sampled functions, so a renderer may resample it at its own
    /// resolution with [`WidgetInstance::sample_function`].
    Curve {
        runs: Vec<Vec<[f64; 2]>>,
        func: Option<String>,
        color: ColorToken,
        stroke: Stroke,
        dashed: bool,
        label: Option<String>,
    },
    Points {
        points: Vec<[f64; 2]>,
        color: ColorToken,
        label: Option<String>,
    },
    Segment {
        from: [f64; 2],
        to: [f64; 2],
        color: ColorToken,
        stroke: Stroke,
        dashed: bool,
        extend: bool,
        label: Option<String>,
    },
    Vector {
        from: [f64; 2],
        to: [f64; 2],
        color: ColorToken,
        label: Option<String>,
    },
    /// A closed polygon (the curve, then back along y = 0).
    Area {
        polygon: Vec<[f64; 2]>,
        color: ColorToken,
    },
    Label {
        at: [f64; 2],
        text: String,
        color: ColorToken,
        size: TextSize,
    },
    /// Dispatch `Event::Drag { handle, x, y }` while dragging; only the
    /// flagged axes move.
    Handle {
        handle: String,
        at: [f64; 2],
        drag_x: bool,
        drag_y: bool,
        color: ColorToken,
        label: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Transform {
    pub translate: [f64; 2],
    /// Degrees, counter-clockwise.
    pub rotate: f64,
    pub scale: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RShape {
    Circle {
        at: [f64; 2],
        r: f64,
        fill: Option<ColorToken>,
        stroke: Option<ColorToken>,
    },
    Rect {
        at: [f64; 2],
        size: [f64; 2],
        fill: Option<ColorToken>,
        stroke: Option<ColorToken>,
    },
    Line {
        from: [f64; 2],
        to: [f64; 2],
        color: ColorToken,
        stroke: Stroke,
        dashed: bool,
    },
    Arrow {
        from: [f64; 2],
        to: [f64; 2],
        color: ColorToken,
        stroke: Stroke,
    },
    Polyline {
        points: Vec<[f64; 2]>,
        color: ColorToken,
        stroke: Stroke,
        closed: bool,
        fill: Option<ColorToken>,
    },
    Text {
        at: [f64; 2],
        text: String,
        color: ColorToken,
        size: TextSize,
    },
    Group {
        transform: Transform,
        shapes: Vec<RShape>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RGraphNode {
    pub id: String,
    pub label: String,
    /// 0..1, y down.
    pub at: [f64; 2],
    pub color: ColorToken,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RGraphEdge {
    pub from: String,
    pub to: String,
    pub label: Option<String>,
    pub color: ColorToken,
    pub dashed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RTimelineEvent {
    pub at: String,
    pub title: String,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RBar {
    pub label: String,
    pub value: f64,
    pub text: String,
    pub color: ColorToken,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RPredictionCheck {
    Choice { options: Vec<String> },
    Number { unit: Option<String> },
}

/// Format a number for display.
pub fn format_number(x: f64, f: &Format) -> String {
    if !x.is_finite() {
        return "—".into();
    }
    let d = f.decimals.map(|d| d.min(6) as usize);
    let body = match f.style {
        FormatStyle::Fixed => format!("{:.*}", d.unwrap_or(2), x),
        FormatStyle::Percent => format!("{:.*}%", d.unwrap_or(0), x * 100.0),
        FormatStyle::Sig => {
            let sig = d.unwrap_or(3).max(1);
            if x == 0.0 {
                "0".into()
            } else {
                let mag = x.abs().log10().floor() as i32;
                let places = sig as i32 - 1 - mag;
                if places < 0 {
                    let scale = 10f64.powi(-places);
                    format!("{:.0}", (x / scale).round() * scale)
                } else {
                    format!("{:.*}", places as usize, x)
                }
            }
        }
        FormatStyle::Sci => {
            if x == 0.0 {
                "0".into()
            } else {
                let exp = x.abs().log10().floor() as i32;
                let mant = x / 10f64.powi(exp);
                format!("{:.*}×10^{}", d.unwrap_or(2), mant, exp)
            }
        }
    };
    let body = if body.starts_with('-') && body.trim_start_matches(['-', '0', '.', '%']).is_empty()
    {
        body.trim_start_matches('-').to_string()
    } else {
        body.replacen('-', "−", 1)
    };
    match &f.unit {
        Some(u) if !u.is_empty() => format!("{body}\u{2009}{u}"),
        _ => body,
    }
}

pub(crate) fn resolve(
    inst: &WidgetInstance,
) -> Result<(RElement, HashMap<String, HandleBinding>), ScriptError> {
    let mut r = Resolver {
        inst,
        handles: HashMap::new(),
        points: 0,
    };
    let root = r
        .element(&inst.spec.root, "root".into())?
        .unwrap_or_else(RElement::placeholder);
    Ok((root, r.handles))
}

struct Resolver<'a> {
    inst: &'a WidgetInstance,
    handles: HashMap<String, HandleBinding>,
    points: usize,
}

fn display_text(d: &Dynamic) -> String {
    if let Ok(x) = d.as_float() {
        // Interpolated floats read best trimmed: 2.5 not 2.500000.
        let s = format!("{:.4}", x);
        let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
        if s == "-0" {
            "0".into()
        } else {
            s.replacen('-', "−", 1)
        }
    } else {
        d.to_string()
    }
}

impl Resolver<'_> {
    fn num(&self, n: &Num, at: &str) -> Result<f64, ScriptError> {
        self.inst.num_value(n, at)
    }

    fn opt_num(&self, n: &Option<Num>, at: &str) -> Result<Option<f64>, ScriptError> {
        n.as_ref().map(|n| self.num(n, at)).transpose()
    }

    fn flag(&self, f: &Flag, at: &str) -> Result<bool, ScriptError> {
        match f {
            Flag::Lit(b) => Ok(*b),
            Flag::Expr(s) => {
                let d = self.inst.eval_src(s.trim_start_matches('='), at)?;
                d.as_bool()
                    .map_err(|t| type_error(at, format!("expected true or false, got {t}")))
            }
        }
    }

    fn color(&self, c: &ColorVal, at: &str) -> Result<ColorToken, ScriptError> {
        match c {
            ColorVal::Token(t) => Ok(*t),
            ColorVal::Expr(s) => {
                let d = self.inst.eval_src(s.trim_start_matches('='), at)?;
                let name = d.clone().into_string().map_err(|t| {
                    type_error(at, format!("expected a colour token name, got {t}"))
                })?;
                serde_json::from_value(serde_json::Value::String(name.clone())).map_err(|_| {
                    type_error(
                        at,
                        format!(
                            "{name:?} is not a colour token; return one of {}",
                            crate::validate::all_color_names().join(", ")
                        ),
                    )
                })
            }
        }
    }

    fn opt_color(&self, c: &Option<ColorVal>, at: &str) -> Result<Option<ColorToken>, ScriptError> {
        c.as_ref().map(|c| self.color(c, at)).transpose()
    }

    fn text(&self, s: &str, at: &str) -> Result<String, ScriptError> {
        let parts = template_parts(s).map_err(|m| type_error(at, m))?;
        let mut out = String::with_capacity(s.len());
        for p in parts {
            match p {
                Part::Lit(l) => out.push_str(l),
                Part::Expr(e) => out.push_str(&display_text(&self.inst.eval_src(e, at)?)),
            }
        }
        Ok(out)
    }

    fn opt_text(&self, s: &Option<String>, at: &str) -> Result<Option<String>, ScriptError> {
        s.as_ref().map(|s| self.text(s, at)).transpose()
    }

    fn point(&self, p: &Point, at: &str) -> Result<[f64; 2], ScriptError> {
        Ok([
            self.num(&p[0], &format!("{at}.0"))?,
            self.num(&p[1], &format!("{at}.1"))?,
        ])
    }

    fn count(&mut self, n: usize, at: &str) -> Result<(), ScriptError> {
        self.points += n;
        let max = self.inst.budget.max_points * 2;
        if self.points > max {
            return Err(ScriptError {
                at: at.into(),
                kind: crate::sandbox::ScriptErrorKind::TooLarge,
                message: format!(
                    "the widget would draw more than {max} points; cap the list (e.g. keep the last 300)"
                ),
            });
        }
        Ok(())
    }

    fn points(&mut self, p: &PointList, at: &str) -> Result<Vec<[f64; 2]>, ScriptError> {
        let out: Vec<[f64; 2]> = match p {
            PointList::Lit(items) => items
                .iter()
                .enumerate()
                .map(|(i, pt)| self.point(pt, &format!("{at}.{i}")))
                .collect::<Result<_, _>>()?,
            PointList::Expr(s) => {
                let d = self.inst.eval_src(s.trim_start_matches('='), at)?;
                let arr = d
                    .into_array()
                    .map_err(|t| type_error(at, format!("expected a list of [x, y], got {t}")))?;
                arr.iter()
                    .map(|e| point(e).map_err(|m| type_error(at, m)))
                    .collect::<Result<_, _>>()?
            }
        };
        self.count(out.len(), at)?;
        Ok(out)
    }

    fn num_list(&mut self, l: &NumList, at: &str) -> Result<Vec<f64>, ScriptError> {
        let out: Vec<f64> = match l {
            NumList::Lit(items) => items
                .iter()
                .enumerate()
                .map(|(i, n)| self.num(n, &format!("{at}.{i}")))
                .collect::<Result<_, _>>()?,
            NumList::Expr(s) => {
                let d = self.inst.eval_src(s.trim_start_matches('='), at)?;
                let arr = d
                    .into_array()
                    .map_err(|t| type_error(at, format!("expected a list of numbers, got {t}")))?;
                arr.iter()
                    .map(|e| {
                        number(e).ok_or_else(|| {
                            type_error(at, format!("list holds {}, not a number", e.type_name()))
                        })
                    })
                    .collect::<Result<_, _>>()?
            }
        };
        self.count(out.len(), at)?;
        Ok(out)
    }

    fn text_list(&self, l: &TextList, at: &str) -> Result<Vec<String>, ScriptError> {
        match l {
            TextList::Lit(items) => Ok(items.clone()),
            TextList::Expr(s) => {
                let d = self.inst.eval_src(s.trim_start_matches('='), at)?;
                let arr = d
                    .into_array()
                    .map_err(|t| type_error(at, format!("expected a list of strings, got {t}")))?;
                Ok(arr.iter().map(display_text).collect())
            }
        }
    }

    fn state_f64(&self, key: &str) -> f64 {
        self.inst
            .state
            .get(key)
            .and_then(Value::as_f64)
            .unwrap_or(0.0)
    }

    fn children(&mut self, children: &[Element], path: &str) -> Result<Vec<RElement>, ScriptError> {
        let mut out = Vec::with_capacity(children.len());
        for (i, c) in children.iter().enumerate() {
            if let Some(el) = self.element(c, format!("{path}.children.{i}"))? {
                out.push(el);
            }
        }
        Ok(out)
    }

    fn element(&mut self, el: &Element, path: String) -> Result<Option<RElement>, ScriptError> {
        if let Some(show) = &el.show
            && !self.flag(show, &format!("{path}.show"))?
        {
            return Ok(None);
        }
        let p = |f: &str| format!("{path}.{f}");
        let node = match &el.node {
            Node::Stack {
                children,
                gap,
                align,
            } => RNode::Stack {
                children: self.children(children, &path)?,
                gap: *gap,
                align: *align,
            },
            Node::Row {
                children,
                gap,
                align,
                wrap,
            } => RNode::Row {
                children: self.children(children, &path)?,
                gap: *gap,
                align: *align,
                wrap: *wrap,
            },
            Node::Grid {
                children,
                columns,
                gap,
            } => RNode::Grid {
                children: self.children(children, &path)?,
                columns: *columns,
                gap: *gap,
            },
            Node::Card {
                title,
                tone,
                children,
            } => RNode::Card {
                title: self.opt_text(title, &p("title"))?,
                tone: *tone,
                children: self.children(children, &path)?,
            },
            Node::Section {
                title,
                children,
                collapsed,
            } => RNode::Section {
                title: self.text(title, &p("title"))?,
                children: self.children(children, &path)?,
                collapsed: *collapsed,
            },
            Node::Markdown { text } => RNode::Markdown {
                text: self.text(text, &p("text"))?,
            },
            Node::Math { tex, display } => RNode::Math {
                tex: self.text(tex, &p("tex"))?,
                display: *display,
            },
            Node::Slider {
                bind,
                label,
                min,
                max,
                step,
                format,
                ..
            } => {
                let value = self.state_f64(bind);
                let int = matches!(self.inst.spec.state.get(bind), Some(StateDecl::Int { .. }));
                let default_fmt = Format {
                    decimals: Some(if int { 0 } else { 2 }),
                    ..Format::default()
                };
                RNode::Slider {
                    bind: bind.clone(),
                    label: label.clone(),
                    value,
                    min: self.num(min, &p("min"))?,
                    max: self.num(max, &p("max"))?,
                    step: self.opt_num(step, &p("step"))?.or(int.then_some(1.0)),
                    text: format_number(value, format.as_ref().unwrap_or(&default_fmt)),
                }
            }
            Node::Stepper {
                bind,
                label,
                min,
                max,
                step,
                ..
            } => {
                let value = self.state_f64(bind);
                let step = self.opt_num(step, &p("step"))?.unwrap_or(1.0);
                let decimals = if step.fract() == 0.0 { 0 } else { 2 };
                RNode::Stepper {
                    bind: bind.clone(),
                    label: label.clone(),
                    value,
                    min: self.num(min, &p("min"))?,
                    max: self.num(max, &p("max"))?,
                    step,
                    text: format_number(
                        value,
                        &Format {
                            decimals: Some(decimals),
                            ..Format::default()
                        },
                    ),
                }
            }
            Node::Toggle { bind, label, .. } => RNode::Toggle {
                bind: bind.clone(),
                label: label.clone(),
                value: self
                    .inst
                    .state
                    .get(bind)
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            },
            Node::Choice { bind, label, .. } => {
                let options = match self.inst.spec.state.get(bind) {
                    Some(StateDecl::Choice { options, .. }) => options.clone(),
                    _ => vec![],
                };
                RNode::Choice {
                    bind: bind.clone(),
                    label: label.clone(),
                    options,
                    value: self
                        .inst
                        .state
                        .get(bind)
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                }
            }
            Node::TextInput {
                bind,
                label,
                placeholder,
                ..
            } => RNode::TextInput {
                bind: bind.clone(),
                label: label.clone(),
                placeholder: placeholder.clone(),
                value: self
                    .inst
                    .state
                    .get(bind)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
            },
            Node::NumberInput {
                bind,
                label,
                min,
                max,
                step,
                ..
            } => RNode::NumberInput {
                bind: bind.clone(),
                label: label.clone(),
                value: self.state_f64(bind),
                min: self.opt_num(min, &p("min"))?,
                max: self.opt_num(max, &p("max"))?,
                step: self.opt_num(step, &p("step"))?,
            },
            Node::Button {
                label,
                on,
                tone,
                enabled,
            } => RNode::Button {
                label: self.text(label, &p("label"))?,
                handler: on.clone(),
                tone: *tone,
                enabled: enabled
                    .as_ref()
                    .map(|f| self.flag(f, &p("enabled")))
                    .transpose()?
                    .unwrap_or(true),
            },
            Node::Readout {
                label,
                value,
                format,
                tone,
            } => {
                let v = self.num(value, &p("value"))?;
                RNode::Readout {
                    label: label.clone(),
                    value: v,
                    text: format_number(v, format),
                    tone: *tone,
                }
            }
            Node::Table {
                columns,
                rows,
                highlight_row,
            } => {
                let mut out = Vec::with_capacity(rows.len());
                for (i, row) in rows.iter().enumerate() {
                    let mut cells = Vec::with_capacity(row.len());
                    for (j, cell) in row.iter().enumerate() {
                        cells.push(self.text(cell, &format!("{path}.rows.{i}.{j}"))?);
                    }
                    out.push(cells);
                }
                let hl = self.opt_num(highlight_row, &p("highlightRow"))?;
                RNode::Table {
                    columns: columns.clone(),
                    rows: out,
                    highlight_row: hl
                        .filter(|h| *h >= 0.0 && (*h as usize) < rows.len())
                        .map(|h| h as usize),
                }
            }
            Node::Meter {
                label,
                value,
                min,
                max,
                tone,
                format,
            } => {
                let (v, lo, hi) = (
                    self.num(value, &p("value"))?,
                    self.num(min, &p("min"))?,
                    self.num(max, &p("max"))?,
                );
                let fraction = if hi > lo {
                    ((v - lo) / (hi - lo)).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                RNode::Meter {
                    label: label.clone(),
                    value: v,
                    min: lo,
                    max: hi,
                    fraction,
                    text: format_number(v, format),
                    tone: *tone,
                }
            }
            Node::Badge { text, tone } => RNode::Badge {
                text: self.text(text, &p("text"))?,
                tone: *tone,
            },
            Node::Plot {
                x,
                y,
                layers,
                height,
                equal_aspect,
            } => {
                let x = self.axis(x, &p("x"))?;
                let y = self.axis(y, &p("y"))?;
                let mut out = Vec::with_capacity(layers.len());
                for (i, layer) in layers.iter().enumerate() {
                    out.push(self.layer(layer, &x, &format!("{path}.layers.{i}"))?);
                }
                RNode::Plot {
                    x,
                    y,
                    layers: out,
                    height: *height,
                    equal_aspect: *equal_aspect,
                }
            }
            Node::Canvas {
                view,
                shapes,
                height,
            } => RNode::Canvas {
                view: view.clone(),
                shapes: self.shapes(shapes, &path)?,
                height: *height,
            },
            Node::Graph {
                nodes,
                edges,
                directed,
                height,
            } => {
                let n = nodes.len().max(1) as f64;
                let mut out = Vec::with_capacity(nodes.len());
                for (i, node) in nodes.iter().enumerate() {
                    let at = node.at.unwrap_or_else(|| {
                        // Automatic: evenly round a circle, first node at the top.
                        let a = std::f64::consts::TAU * i as f64 / n - std::f64::consts::FRAC_PI_2;
                        [0.5 + 0.4 * a.cos(), 0.5 + 0.4 * a.sin()]
                    });
                    let np = format!("{path}.nodes.{i}");
                    out.push(RGraphNode {
                        id: node.id.clone(),
                        label: self
                            .opt_text(&node.label, &format!("{np}.label"))?
                            .unwrap_or_else(|| node.id.clone()),
                        at,
                        color: self.color(&node.color, &format!("{np}.color"))?,
                    });
                }
                let mut es = Vec::with_capacity(edges.len());
                for (i, e) in edges.iter().enumerate() {
                    let ep = format!("{path}.edges.{i}");
                    es.push(RGraphEdge {
                        from: e.from.clone(),
                        to: e.to.clone(),
                        label: self.opt_text(&e.label, &format!("{ep}.label"))?,
                        color: self.color(&e.color, &format!("{ep}.color"))?,
                        dashed: e.dashed,
                    });
                }
                RNode::Graph {
                    nodes: out,
                    edges: es,
                    directed: *directed,
                    height: *height,
                }
            }
            Node::Timeline { events, current } => {
                let mut out = Vec::with_capacity(events.len());
                for (i, e) in events.iter().enumerate() {
                    out.push(RTimelineEvent {
                        at: e.at.clone(),
                        title: e.title.clone(),
                        detail: self.opt_text(&e.detail, &format!("{path}.events.{i}.detail"))?,
                    });
                }
                let cur = self.opt_num(current, &p("current"))?;
                RNode::Timeline {
                    current: cur
                        .filter(|c| *c >= 0.0 && (*c as usize) < events.len())
                        .map(|c| c as usize),
                    events: out,
                }
            }
            Node::BarChart {
                values,
                labels,
                max,
                color,
                highlight,
                format,
                height,
            } => {
                let values = self.num_list(values, &p("values"))?;
                let labels = labels
                    .as_ref()
                    .map(|l| self.text_list(l, &p("labels")))
                    .transpose()?
                    .unwrap_or_default();
                let hl = highlight
                    .as_ref()
                    .map(|h| self.num_list(h, &p("highlight")))
                    .transpose()?
                    .unwrap_or_default();
                let base = self.color(color, &p("color"))?;
                let max = match self.opt_num(max, &p("max"))? {
                    Some(m) => m,
                    None => values.iter().copied().fold(0.0, f64::max),
                };
                let bars = values
                    .iter()
                    .enumerate()
                    .map(|(i, v)| RBar {
                        label: labels.get(i).cloned().unwrap_or_default(),
                        value: *v,
                        text: format_number(*v, format),
                        color: if hl.iter().any(|h| *h as usize == i && *h >= 0.0) {
                            ColorToken::Accent
                        } else {
                            base
                        },
                    })
                    .collect();
                RNode::BarChart {
                    bars,
                    max: if max > 0.0 { max } else { 1.0 },
                    height: *height,
                }
            }
            Node::Image { asset, alt, height } => RNode::Image {
                asset: asset.clone(),
                alt: alt.clone(),
                height: *height,
            },
            Node::Sound { cue, label } => RNode::Sound {
                cue: *cue,
                label: label.clone(),
            },
            Node::Exercise { exercise } => RNode::Exercise {
                exercise: exercise.clone(),
            },
            Node::Prediction {
                prompt,
                check,
                explain,
                ..
            } => {
                let status = el
                    .id
                    .as_ref()
                    .and_then(|id| self.inst.predictions.get(id))
                    .cloned();
                let explain = if status.is_some() {
                    self.opt_text(explain, &p("explain"))?
                } else {
                    None
                };
                RNode::Prediction {
                    prompt: self.text(prompt, &p("prompt"))?,
                    check: match check {
                        PredictionCheck::Choice { options, .. } => RPredictionCheck::Choice {
                            options: options.clone(),
                        },
                        PredictionCheck::Number { unit, .. } => {
                            RPredictionCheck::Number { unit: unit.clone() }
                        }
                    },
                    status,
                    explain,
                }
            }
        };
        Ok(Some(RElement {
            path,
            id: el.id.clone(),
            node,
        }))
    }

    fn axis(&self, a: &Axis, at: &str) -> Result<RAxis, ScriptError> {
        let (min, max) = (
            self.num(&a.min, &format!("{at}.min"))?,
            self.num(&a.max, &format!("{at}.max"))?,
        );
        if !(min.is_finite() && max.is_finite() && min < max) {
            return Err(type_error(
                at,
                format!("axis range [{min}, {max}] is empty; min must be below max"),
            ));
        }
        Ok(RAxis {
            min,
            max,
            label: a.label.clone(),
            grid: a.grid,
        })
    }

    fn sample(
        &mut self,
        func: &str,
        lo: f64,
        hi: f64,
        n: u32,
        at: &str,
    ) -> Result<Vec<[f64; 2]>, ScriptError> {
        let n = n.clamp(2, 1000) as usize;
        let xs: Vec<f64> = (0..n)
            .map(|i| lo + (hi - lo) * i as f64 / (n - 1) as f64)
            .collect();
        let ys = self.inst.sample_function(func, &xs).map_err(|mut e| {
            e.at = format!("{at} ({})", e.at);
            e
        })?;
        self.count(n, at)?;
        Ok(xs.into_iter().zip(ys).map(|(x, y)| [x, y]).collect())
    }

    fn layer(&mut self, layer: &Layer, x: &RAxis, path: &str) -> Result<RLayer, ScriptError> {
        let p = |f: &str| format!("{path}.{f}");
        Ok(match layer {
            Layer::Function {
                func,
                color,
                stroke,
                dashed,
                label,
                domain,
                samples,
            } => {
                let (lo, hi) = match domain {
                    Some([a, b]) => (
                        self.num(a, &p("domain.0"))?.max(x.min),
                        self.num(b, &p("domain.1"))?.min(x.max),
                    ),
                    None => (x.min, x.max),
                };
                let pts = if lo < hi {
                    self.sample(func, lo, hi, samples.unwrap_or(DEFAULT_SAMPLES), path)?
                } else {
                    vec![]
                };
                let mut runs: Vec<Vec<[f64; 2]>> = vec![];
                let mut cur = vec![];
                for pt in pts {
                    if pt[1].is_finite() {
                        cur.push(pt);
                    } else if !cur.is_empty() {
                        runs.push(std::mem::take(&mut cur));
                    }
                }
                if !cur.is_empty() {
                    runs.push(cur);
                }
                RLayer::Curve {
                    runs,
                    func: Some(func.clone()),
                    color: self.color(color, &p("color"))?,
                    stroke: *stroke,
                    dashed: *dashed,
                    label: label.clone(),
                }
            }
            Layer::Line {
                points,
                color,
                stroke,
                dashed,
                label,
            } => RLayer::Curve {
                runs: vec![self.points(points, &p("points"))?],
                func: None,
                color: self.color(color, &p("color"))?,
                stroke: *stroke,
                dashed: *dashed,
                label: label.clone(),
            },
            Layer::Points {
                points,
                color,
                label,
            } => RLayer::Points {
                points: self.points(points, &p("points"))?,
                color: self.color(color, &p("color"))?,
                label: label.clone(),
            },
            Layer::Segment {
                from,
                to,
                color,
                stroke,
                dashed,
                extend,
                label,
            } => RLayer::Segment {
                from: self.point(from, &p("from"))?,
                to: self.point(to, &p("to"))?,
                color: self.color(color, &p("color"))?,
                stroke: *stroke,
                dashed: *dashed,
                extend: *extend,
                label: label.clone(),
            },
            Layer::Vector {
                from,
                to,
                color,
                label,
            } => RLayer::Vector {
                from: match from {
                    Some(f) => self.point(f, &p("from"))?,
                    None => [0.0, 0.0],
                },
                to: self.point(to, &p("to"))?,
                color: self.color(color, &p("color"))?,
                label: self.opt_text(label, &p("label"))?,
            },
            Layer::Area {
                func,
                from,
                to,
                color,
            } => {
                let (lo, hi) = (self.num(from, &p("from"))?, self.num(to, &p("to"))?);
                let (lo, hi) = (lo.min(hi).max(x.min), hi.max(lo).min(x.max));
                let mut polygon = if lo < hi {
                    self.sample(func, lo, hi, DEFAULT_SAMPLES, path)?
                } else {
                    vec![]
                };
                polygon.retain(|pt| pt[1].is_finite());
                if !polygon.is_empty() {
                    polygon.push([hi, 0.0]);
                    polygon.push([lo, 0.0]);
                }
                RLayer::Area {
                    polygon,
                    color: self.color(color, &p("color"))?,
                }
            }
            Layer::Label {
                at,
                text,
                color,
                size,
            } => RLayer::Label {
                at: self.point(at, &p("at"))?,
                text: self.text(text, &p("text"))?,
                color: self.color(color, &p("color"))?,
                size: *size,
            },
            Layer::Handle {
                x,
                y,
                color,
                label,
                on_change,
            } => {
                let bound = |n: &Num| match n {
                    Num::Expr(s) if !s.starts_with('=') => Some(s.clone()),
                    _ => None,
                };
                let (bx, by) = (bound(x), bound(y));
                self.handles.insert(
                    path.to_string(),
                    HandleBinding {
                        x: bx.clone(),
                        y: by.clone(),
                        on_change: on_change.clone(),
                    },
                );
                RLayer::Handle {
                    handle: path.to_string(),
                    at: [self.num(x, &p("x"))?, self.num(y, &p("y"))?],
                    drag_x: bx.is_some(),
                    drag_y: by.is_some(),
                    color: self.color(color, &p("color"))?,
                    label: self.opt_text(label, &p("label"))?,
                }
            }
        })
    }

    fn shapes(&mut self, shapes: &[Shape], path: &str) -> Result<Vec<RShape>, ScriptError> {
        let mut out = Vec::with_capacity(shapes.len());
        for (i, s) in shapes.iter().enumerate() {
            if let Some(s) = self.shape(s, &format!("{path}.shapes.{i}"))? {
                out.push(s);
            }
        }
        Ok(out)
    }

    fn shape(&mut self, shape: &Shape, path: &str) -> Result<Option<RShape>, ScriptError> {
        let p = |f: &str| format!("{path}.{f}");
        Ok(Some(match shape {
            Shape::Circle {
                at,
                r,
                fill,
                stroke,
            } => RShape::Circle {
                at: self.point(at, &p("at"))?,
                r: self.num(r, &p("r"))?.abs(),
                fill: self.opt_color(fill, &p("fill"))?,
                stroke: self.opt_color(stroke, &p("stroke"))?,
            },
            Shape::Rect {
                at,
                size,
                fill,
                stroke,
            } => RShape::Rect {
                at: self.point(at, &p("at"))?,
                size: self.point(size, &p("size"))?,
                fill: self.opt_color(fill, &p("fill"))?,
                stroke: self.opt_color(stroke, &p("stroke"))?,
            },
            Shape::Line {
                from,
                to,
                color,
                stroke,
                dashed,
            } => RShape::Line {
                from: self.point(from, &p("from"))?,
                to: self.point(to, &p("to"))?,
                color: self.color(color, &p("color"))?,
                stroke: *stroke,
                dashed: *dashed,
            },
            Shape::Arrow {
                from,
                to,
                color,
                stroke,
            } => RShape::Arrow {
                from: self.point(from, &p("from"))?,
                to: self.point(to, &p("to"))?,
                color: self.color(color, &p("color"))?,
                stroke: *stroke,
            },
            Shape::Polyline {
                points,
                color,
                stroke,
                closed,
                fill,
            } => RShape::Polyline {
                points: self.points(points, &p("points"))?,
                color: self.color(color, &p("color"))?,
                stroke: *stroke,
                closed: *closed,
                fill: self.opt_color(fill, &p("fill"))?,
            },
            Shape::Text {
                at,
                text,
                color,
                size,
            } => RShape::Text {
                at: self.point(at, &p("at"))?,
                text: self.text(text, &p("text"))?,
                color: self.color(color, &p("color"))?,
                size: *size,
            },
            Shape::Group {
                shapes,
                translate,
                rotate,
                scale,
                show,
            } => {
                if let Some(show) = show
                    && !self.flag(show, &p("show"))?
                {
                    return Ok(None);
                }
                RShape::Group {
                    transform: Transform {
                        translate: match translate {
                            Some(t) => self.point(t, &p("translate"))?,
                            None => [0.0, 0.0],
                        },
                        rotate: self.opt_num(rotate, &p("rotate"))?.unwrap_or(0.0),
                        scale: self.opt_num(scale, &p("scale"))?.unwrap_or(1.0),
                    },
                    shapes: self.shapes(shapes, path)?,
                }
            }
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats() {
        let f = |decimals, style| Format {
            decimals,
            style,
            unit: None,
        };
        assert_eq!(
            format_number(std::f64::consts::PI, &f(Some(2), FormatStyle::Fixed)),
            "3.14"
        );
        assert_eq!(format_number(0.256, &f(None, FormatStyle::Percent)), "26%");
        assert_eq!(format_number(1234.5, &f(Some(3), FormatStyle::Sig)), "1230");
        assert_eq!(
            format_number(0.0012345, &f(Some(2), FormatStyle::Sig)),
            "0.0012"
        );
        assert_eq!(
            format_number(6.02e23, &f(Some(2), FormatStyle::Sci)),
            "6.02×10^23"
        );
        assert_eq!(
            format_number(-0.0001, &f(Some(2), FormatStyle::Fixed)),
            "0.00"
        );
        assert_eq!(format_number(-2.5, &f(Some(1), FormatStyle::Fixed)), "−2.5");
        assert_eq!(
            format_number(
                9.81,
                &Format {
                    decimals: Some(1),
                    style: FormatStyle::Fixed,
                    unit: Some("m/s²".into())
                }
            ),
            "9.8\u{2009}m/s²"
        );
        assert_eq!(format_number(f64::NAN, &Format::default()), "—");
    }
}
