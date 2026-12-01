//! The widget format: what an agent writes.
//!
//! A widget is a tree of design-system primitives plus a little behaviour:
//! typed state, derived values, named handlers written in Rhai, and pure
//! functions for plots. The agent never writes UI code and never names a
//! colour or a size outside [`crate::tokens`], so every widget draws with the
//! app's own components.
//!
//! Dynamic values are strings starting with `=`: `"value": "=a*2"`. Text
//! fields interpolate `{{expr}}`. Everything else is a literal.
//!
//! JSON field names are camelCase and type tags snake_case, like the course
//! schema in `camp-core`.

use camp_core::Exercise;
use indexmap::IndexMap;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::tokens::{Align, ColorToken, Height, SoundCue, Space, Stroke, TextSize, Tone};

/// The format version this crate reads and writes. Bump on any breaking change.
pub const WIDGET_FORMAT_VERSION: u32 = 1;

/// A number: a literal, or an expression string starting with `=`.
///
/// In a plot `handle`, a bare state key (no `=`) makes that axis draggable.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Num {
    Lit(f64),
    Expr(String),
}

impl From<f64> for Num {
    fn from(v: f64) -> Self {
        Self::Lit(v)
    }
}

/// A boolean: a literal, or an expression string starting with `=`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Flag {
    Lit(bool),
    Expr(String),
}

/// A colour token, or an expression starting with `=` that returns a token name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ColorVal {
    Token(ColorToken),
    Expr(String),
}

impl Default for ColorVal {
    fn default() -> Self {
        Self::Token(ColorToken::Series1)
    }
}

/// An `[x, y]` pair.
pub type Point = [Num; 2];

/// A list of points: literal pairs, or an expression returning an array of `[x, y]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum PointList {
    Lit(Vec<Point>),
    Expr(String),
}

/// A list of numbers: literal, or an expression returning an array.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum NumList {
    Lit(Vec<Num>),
    Expr(String),
}

/// A list of strings: literal, or an expression returning an array of strings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum TextList {
    Lit(Vec<String>),
    Expr(String),
}

/* ------------------------------------------------------------------ */
/* Root                                                                */
/* ------------------------------------------------------------------ */

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct WidgetSpec {
    /// Always [`WIDGET_FORMAT_VERSION`].
    pub version: u32,
    pub title: String,
    /// One or two sentences on what the widget shows, read by screen readers
    /// and by the tutor when it refers back to the widget.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Typed, mutable state. Controls bind to these keys; handlers assign them.
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub state: IndexMap<String, StateDecl>,
    /// Read-only values computed from state, in order; later ones may use earlier ones.
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub derived: IndexMap<String, String>,
    /// Rhai function definitions only (`fn f(x) { a*sin(b*x) }`). Functions
    /// read state and derived values by name but cannot assign them.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub script: String,
    /// Named Rhai statement blocks that may assign state: `"reset": "t = 0; v = 0;"`.
    #[serde(default, skip_serializing_if = "IndexMap::is_empty")]
    pub handlers: IndexMap<String, String>,
    /// Handler run once when the widget is created.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub init: Option<String>,
    /// Fixed-step animation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tick: Option<Tick>,
    /// Seed for `rand()`. The same seed replays the same widget.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u64>,
    pub root: Element,
}

/// One state variable and its type.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum StateDecl {
    Number {
        init: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max: Option<f64>,
    },
    Int {
        init: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max: Option<i64>,
    },
    Bool {
        init: bool,
    },
    Text {
        #[serde(default)]
        init: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_len: Option<u32>,
    },
    /// One of a fixed set of strings.
    Choice {
        init: String,
        options: Vec<String>,
    },
    /// A list of numbers, e.g. histogram counts or an array being sorted.
    List {
        #[serde(default)]
        init: Vec<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_len: Option<u32>,
    },
    /// A list of `[x, y]` points, e.g. a trajectory trail.
    Points {
        #[serde(default)]
        init: Vec<[f64; 2]>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_len: Option<u32>,
    },
}

impl StateDecl {
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Number { .. } => "number",
            Self::Int { .. } => "int",
            Self::Bool { .. } => "bool",
            Self::Text { .. } => "text",
            Self::Choice { .. } => "choice",
            Self::List { .. } => "list",
            Self::Points { .. } => "points",
        }
    }

    pub fn is_numeric(&self) -> bool {
        matches!(self, Self::Number { .. } | Self::Int { .. })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Tick {
    /// Handler run every step, with `dt` (seconds) in scope.
    pub run: String,
    /// Steps only while this is true, e.g. `"=playing"`.
    #[serde(default = "flag_true")]
    pub running: Flag,
    /// Fixed step in seconds, 0.005..=0.1.
    #[serde(default = "default_dt")]
    pub dt: f64,
}

fn flag_true() -> Flag {
    Flag::Lit(true)
}
fn default_dt() -> f64 {
    1.0 / 60.0
}
fn yes() -> bool {
    true
}
fn is_true(b: &bool) -> bool {
    *b
}
fn is_false(b: &bool) -> bool {
    !*b
}
fn accent_tone() -> Tone {
    Tone::Accent
}
fn zero() -> Num {
    Num::Lit(0.0)
}

/* ------------------------------------------------------------------ */
/* Tree                                                                */
/* ------------------------------------------------------------------ */

/// A node plus the fields every node may carry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Element {
    /// Needed on `exercise` and `prediction`; optional elsewhere. Unique per widget.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Hide the node while this is false.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show: Option<Flag>,
    #[serde(flatten)]
    pub node: Node,
}

impl From<Node> for Element {
    fn from(node: Node) -> Self {
        Self {
            id: None,
            show: None,
            node,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum Node {
    /* layout */
    /// Children top to bottom.
    Stack {
        children: Vec<Element>,
        #[serde(default)]
        gap: Space,
        #[serde(default)]
        align: Align,
    },
    /// Children left to right.
    Row {
        children: Vec<Element>,
        #[serde(default)]
        gap: Space,
        #[serde(default)]
        align: Align,
        #[serde(default, skip_serializing_if = "is_false")]
        wrap: bool,
    },
    /// Children in 1..=4 equal columns.
    Grid {
        children: Vec<Element>,
        columns: u8,
        #[serde(default)]
        gap: Space,
    },
    /// A raised plank.
    Card {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default)]
        tone: Tone,
        children: Vec<Element>,
    },
    /// A titled group, optionally collapsible.
    Section {
        title: String,
        children: Vec<Element>,
        #[serde(default, skip_serializing_if = "is_false")]
        collapsed: bool,
    },

    /* text */
    /// Markdown with `$math$`; `{{expr}}` is replaced by its value.
    Markdown { text: String },
    /// A TeX formula; `{{expr}}` interpolates.
    Math {
        tex: String,
        #[serde(default = "yes", skip_serializing_if = "is_true")]
        display: bool,
    },

    /* controls */
    Slider {
        bind: String,
        label: String,
        min: Num,
        max: Num,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<Num>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        format: Option<Format>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_change: Option<String>,
    },
    /// − value + buttons.
    Stepper {
        bind: String,
        label: String,
        min: Num,
        max: Num,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<Num>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_change: Option<String>,
    },
    Toggle {
        bind: String,
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_change: Option<String>,
    },
    /// Segmented control over a `choice` state's options.
    Choice {
        bind: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_change: Option<String>,
    },
    TextInput {
        bind: String,
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        placeholder: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_change: Option<String>,
    },
    NumberInput {
        bind: String,
        label: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min: Option<Num>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max: Option<Num>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<Num>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_change: Option<String>,
    },
    /// Runs handler `on` when pressed. `label` interpolates.
    Button {
        label: String,
        on: String,
        #[serde(default = "accent_tone")]
        tone: Tone,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        enabled: Option<Flag>,
    },

    /* data display */
    /// A labelled, formatted number.
    Readout {
        label: String,
        value: Num,
        #[serde(default)]
        format: Format,
        #[serde(default)]
        tone: Tone,
    },
    /// Cells interpolate `{{expr}}`.
    Table {
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
        /// 0-based row to emphasise.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        highlight_row: Option<Num>,
    },
    Meter {
        label: String,
        value: Num,
        #[serde(default = "zero")]
        min: Num,
        max: Num,
        #[serde(default)]
        tone: Tone,
        #[serde(default)]
        format: Format,
    },
    /// `text` interpolates.
    Badge {
        text: String,
        #[serde(default)]
        tone: Tone,
    },

    /* visualisation */
    /// Cartesian plot in data units.
    Plot {
        x: Axis,
        y: Axis,
        layers: Vec<Layer>,
        #[serde(default)]
        height: Height,
        /// One x unit is as long as one y unit.
        #[serde(default, skip_serializing_if = "is_false")]
        equal_aspect: bool,
    },
    /// A scene of shapes in world units, y pointing up.
    Canvas {
        view: View,
        shapes: Vec<Shape>,
        #[serde(default)]
        height: Height,
    },
    /// Nodes and edges. Positions in 0..1 (y down) or laid out automatically.
    Graph {
        nodes: Vec<GraphNode>,
        edges: Vec<GraphEdge>,
        #[serde(default, skip_serializing_if = "is_false")]
        directed: bool,
        #[serde(default)]
        height: Height,
    },
    Timeline {
        events: Vec<TimelineEvent>,
        /// 0-based index of the event to emphasise.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        current: Option<Num>,
    },
    BarChart {
        values: NumList,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        labels: Option<TextList>,
        /// Top of the value axis; defaults to the largest value.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max: Option<Num>,
        #[serde(default)]
        color: ColorVal,
        /// 0-based indices drawn in the accent colour.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        highlight: Option<NumList>,
        #[serde(default)]
        format: Format,
        #[serde(default)]
        height: Height,
    },

    /* media */
    /// An image from the course's trusted asset store (a relative path, never a URL).
    Image {
        asset: String,
        alt: String,
        #[serde(default)]
        height: Height,
    },
    /// A button that plays one of the app's sound cues.
    Sound { cue: SoundCue, label: String },

    /* assessment */
    /// An exercise from the course schema, graded by the app. Needs an `id`.
    Exercise {
        #[schemars(schema_with = "crate::schema::exercise_schema")]
        exercise: Exercise,
    },
    /// Learner commits a prediction before seeing the result. Needs an `id`.
    Prediction {
        prompt: String,
        check: PredictionCheck,
        /// State key that receives the committed answer.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bind: Option<String>,
        /// Handler run after the learner commits, e.g. to start the simulation.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_commit: Option<String>,
        /// Shown after committing; interpolates.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        explain: Option<String>,
    },
}

impl Node {
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Stack { .. } => "stack",
            Self::Row { .. } => "row",
            Self::Grid { .. } => "grid",
            Self::Card { .. } => "card",
            Self::Section { .. } => "section",
            Self::Markdown { .. } => "markdown",
            Self::Math { .. } => "math",
            Self::Slider { .. } => "slider",
            Self::Stepper { .. } => "stepper",
            Self::Toggle { .. } => "toggle",
            Self::Choice { .. } => "choice",
            Self::TextInput { .. } => "text_input",
            Self::NumberInput { .. } => "number_input",
            Self::Button { .. } => "button",
            Self::Readout { .. } => "readout",
            Self::Table { .. } => "table",
            Self::Meter { .. } => "meter",
            Self::Badge { .. } => "badge",
            Self::Plot { .. } => "plot",
            Self::Canvas { .. } => "canvas",
            Self::Graph { .. } => "graph",
            Self::Timeline { .. } => "timeline",
            Self::BarChart { .. } => "bar_chart",
            Self::Image { .. } => "image",
            Self::Sound { .. } => "sound",
            Self::Exercise { .. } => "exercise",
            Self::Prediction { .. } => "prediction",
        }
    }

    /// Child elements of a layout node.
    pub fn children(&self) -> &[Element] {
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

/// How a number is shown.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Format {
    /// Digits after the point (fixed/percent) or significant digits (sig), 0..=6.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decimals: Option<u8>,
    #[serde(default)]
    pub style: FormatStyle,
    /// Appended after a thin space, e.g. `m/s`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FormatStyle {
    #[default]
    Fixed,
    /// Significant digits.
    Sig,
    /// 0.25 shows as 25%.
    Percent,
    /// Scientific, e.g. 6.02×10^23.
    Sci,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Axis {
    pub min: Num,
    pub max: Num,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub grid: bool,
}

/// One layer of a plot, drawn in order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum Layer {
    /// `y = fn(x)` for a one-parameter script function.
    Function {
        #[serde(rename = "fn")]
        func: String,
        #[serde(default)]
        color: ColorVal,
        #[serde(default)]
        stroke: Stroke,
        #[serde(default, skip_serializing_if = "is_false")]
        dashed: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        /// Restrict x to `[from, to]`; defaults to the axis range.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        domain: Option<[Num; 2]>,
        /// Sample count, 2..=1000. Default 160.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        samples: Option<u32>,
    },
    /// A polyline through points.
    Line {
        points: PointList,
        #[serde(default)]
        color: ColorVal,
        #[serde(default)]
        stroke: Stroke,
        #[serde(default, skip_serializing_if = "is_false")]
        dashed: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    /// Dots.
    Points {
        points: PointList,
        #[serde(default)]
        color: ColorVal,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    /// A segment, or with `extend` the whole line through both points.
    Segment {
        from: Point,
        to: Point,
        #[serde(default)]
        color: ColorVal,
        #[serde(default)]
        stroke: Stroke,
        #[serde(default, skip_serializing_if = "is_false")]
        dashed: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        extend: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    /// An arrow from `from` (default origin) to `to`.
    Vector {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<Point>,
        to: Point,
        #[serde(default)]
        color: ColorVal,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
    },
    /// Shaded region between `fn` and y=0 for x in `[from, to]`.
    Area {
        #[serde(rename = "fn")]
        func: String,
        from: Num,
        to: Num,
        #[serde(default)]
        color: ColorVal,
    },
    /// Text at a data point; interpolates.
    Label {
        at: Point,
        text: String,
        #[serde(default = "ink")]
        color: ColorVal,
        #[serde(default)]
        size: TextSize,
    },
    /// A draggable point. An axis given as a bare number-state key is
    /// draggable and writes that key; an `=expr` or literal axis is fixed.
    Handle {
        x: Num,
        y: Num,
        #[serde(default = "accent")]
        color: ColorVal,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        label: Option<String>,
        /// Handler run after each drag update.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        on_change: Option<String>,
    },
}

fn ink() -> ColorVal {
    ColorVal::Token(ColorToken::Ink)
}
fn accent() -> ColorVal {
    ColorVal::Token(ColorToken::Accent)
}

/// The world rectangle a canvas shows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct View {
    /// `[min, max]` along x.
    pub x: [f64; 2],
    /// `[min, max]` along y (y points up).
    pub y: [f64; 2],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum Shape {
    Circle {
        at: Point,
        r: Num,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fill: Option<ColorVal>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stroke: Option<ColorVal>,
    },
    /// Axis-aligned; `at` is the lower-left corner.
    Rect {
        at: Point,
        size: Point,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fill: Option<ColorVal>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stroke: Option<ColorVal>,
    },
    Line {
        from: Point,
        to: Point,
        #[serde(default = "ink")]
        color: ColorVal,
        #[serde(default)]
        stroke: Stroke,
        #[serde(default, skip_serializing_if = "is_false")]
        dashed: bool,
    },
    Arrow {
        from: Point,
        to: Point,
        #[serde(default = "ink")]
        color: ColorVal,
        #[serde(default)]
        stroke: Stroke,
    },
    Polyline {
        points: PointList,
        #[serde(default = "ink")]
        color: ColorVal,
        #[serde(default)]
        stroke: Stroke,
        #[serde(default, skip_serializing_if = "is_false")]
        closed: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fill: Option<ColorVal>,
    },
    /// Interpolates.
    Text {
        at: Point,
        text: String,
        #[serde(default = "ink")]
        color: ColorVal,
        #[serde(default)]
        size: TextSize,
    },
    /// Shapes under a transform: scale, then rotate (degrees, counter-clockwise), then translate.
    Group {
        shapes: Vec<Shape>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        translate: Option<Point>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rotate: Option<Num>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scale: Option<Num>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        show: Option<Flag>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GraphNode {
    pub id: String,
    /// Interpolates; defaults to the id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Position in 0..1, y down. Give it for every node or for none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<[f64; 2]>,
    #[serde(default = "cream")]
    pub color: ColorVal,
}

fn cream() -> ColorVal {
    ColorVal::Token(ColorToken::Cream)
}
fn ink_faint() -> ColorVal {
    ColorVal::Token(ColorToken::InkFaint)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct GraphEdge {
    pub from: String,
    pub to: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default = "ink_faint")]
    pub color: ColorVal,
    #[serde(default, skip_serializing_if = "is_false")]
    pub dashed: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TimelineEvent {
    /// The date or step label, e.g. `1687`.
    pub at: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// What a prediction asks for and how it is checked.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(
    tag = "kind",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum PredictionCheck {
    /// Pick one option; `answer` is the literal correct option.
    Choice {
        options: Vec<String>,
        answer: String,
    },
    /// Enter a number; right when within `tolerance` of `answer`.
    Number {
        answer: Num,
        tolerance: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        unit: Option<String>,
    },
}
