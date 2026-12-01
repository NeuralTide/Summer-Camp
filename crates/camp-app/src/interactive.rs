//! Native renderer for agent-authored widget trees and bounded Rhai behaviour.
use crate::style::css;
use camp_ui::{
    button::Button,
    card::card,
    controls::Meter,
    input::{InputEvent, TextInput},
    markdown::markdown,
};
use camp_widgets::{
    WidgetInstance,
    instance::{Event, PredictionAnswer, Value},
    resolve::{RElement, RNode, RPredictionCheck},
    sandbox::Effect,
};
use gpui::{Context, Div, Entity, Image, ImageFormat, Timer, Window, div, img, prelude::*};
use std::{collections::BTreeMap, sync::Arc};
pub struct WidgetView {
    pub instance: WidgetInstance,
    pub asset_dir: Option<std::path::PathBuf>,
    fields: BTreeMap<String, Entity<TextInput>>,
    image_cache: BTreeMap<String, Arc<Image>>,
    exercises: BTreeMap<String, Entity<crate::exercise::ExerciseView>>,
    error: Option<String>,
    sfx: camp_sfx::Sfx,
    pub signals: Vec<String>,
}
impl WidgetView {
    pub fn new(instance: WidgetInstance, cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| {
            loop {
                Timer::after(std::time::Duration::from_millis(33)).await;
                if this
                    .update(cx, |this, cx| {
                        if this.instance.is_animating() {
                            let tick = this.instance.tick(1.0 / 30.0);
                            this.effects(tick.effects);
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Self {
            instance,
            asset_dir: None,
            exercises: BTreeMap::new(),
            fields: BTreeMap::new(),
            image_cache: BTreeMap::new(),
            error: None,
            sfx: camp_sfx::Sfx::new(),
            signals: vec![],
        }
    }
    pub fn dispatch(&mut self, event: Event, cx: &mut Context<Self>) {
        if matches!(event, Event::Reset) {
            self.exercises.clear();
            self.fields.clear();
        }
        match self.instance.dispatch(event) {
            Ok(effects) => {
                self.error = None;
                self.effects(effects);
            }
            Err(e) => self.error = Some(e.to_string()),
        }
        cx.notify();
    }
    pub fn effects(&mut self, effects: Vec<Effect>) {
        for effect in effects {
            match effect {
                Effect::Sound { cue } => {
                    if let Some(cue) = camp_sfx::Cue::from_id(cue.name()) {
                        self.sfx.play(cue);
                    }
                }
                Effect::Emit { name } => self.signals.push(name),
            }
        }
    }
    fn button(&self, id: String, label: String, event: Event, cx: &Context<Self>) -> Button {
        Button::new(gpui::SharedString::from(id), label)
            .on_click(cx.listener(move |this, _, _, cx| this.dispatch(event.clone(), cx)))
    }
    fn numeric(&self, bind: &str, value: f64) -> Value {
        if matches!(self.instance.state().get(bind), Some(Value::Int(_))) {
            Value::Int(value.round() as i64)
        } else {
            Value::Number(value)
        }
    }
    fn field(
        &mut self,
        key: &str,
        value: String,
        numeric: bool,
        cx: &mut Context<Self>,
    ) -> Entity<TextInput> {
        if let Some(field) = self.fields.get(key) {
            return field.clone();
        }
        let input = cx.new(|cx| TextInput::new(cx).with_text(value));
        let bind = key.to_owned();
        cx.subscribe(&input, move |this, input, event, cx| {
            if *event == InputEvent::Changed {
                let text = input.read(cx).text().to_owned();
                let value = if numeric {
                    let Ok(value) = text.parse::<f64>() else {
                        return;
                    };
                    this.numeric(&bind, value)
                } else {
                    Value::Text(text)
                };
                this.dispatch(
                    Event::Input {
                        bind: bind.clone(),
                        value,
                    },
                    cx,
                );
            }
        })
        .detach();
        self.fields.insert(key.into(), input.clone());
        input
    }
    pub fn node(&mut self, element: &RElement, cx: &mut Context<Self>) -> Div {
        let path = element.path.clone();
        match &element.node {
            RNode::Stack { children, gap, .. } | RNode::Grid { children, gap, .. } => {
                let mut root = div().flex().flex_col().gap(css(gap.len().0));
                for child in children {
                    root = root.child(self.node(child, cx));
                }
                root
            }
            RNode::Row { children, gap, .. } => {
                let mut root = div().flex().flex_wrap().gap(css(gap.len().0));
                for child in children {
                    root = root.child(self.node(child, cx));
                }
                root
            }
            RNode::Card { children, .. } | RNode::Section { children, .. } => {
                let title = match &element.node {
                    RNode::Section { title, .. } => Some(title.clone()),
                    RNode::Card { title, .. } => title.clone(),
                    _ => None,
                };
                let mut root = card().flex().flex_col().gap(css(12.0));
                if let Some(title) = title {
                    root = root.child(title);
                }
                for child in children {
                    root = root.child(self.node(child, cx));
                }
                root
            }
            RNode::Markdown { text } => markdown(text),
            RNode::Math { tex, display } => camp_ui::math::math(tex, *display),
            RNode::Slider {
                bind,
                label,
                value,
                min,
                max,
                text,
                ..
            }
            | RNode::Stepper {
                bind,
                label,
                value,
                min,
                max,
                text,
                ..
            } => {
                let step = match &element.node {
                    RNode::Slider { step, .. } => step.unwrap_or((max - min) / 100.0),
                    RNode::Stepper { step, .. } => *step,
                    _ => 1.0,
                };
                let lower = self.numeric(bind, (value - step).max(*min));
                let upper = self.numeric(bind, (value + step).min(*max));
                div()
                    .flex()
                    .flex_col()
                    .gap(css(8.0))
                    .child(format!("{label}: {text}"))
                    .child(Meter::new(
                        gpui::SharedString::from(format!("meter-{path}")),
                        (value - min) as f32,
                        (max - min) as f32,
                    ))
                    .child(
                        div()
                            .flex()
                            .gap(css(12.0))
                            .child(self.button(
                                format!("minus-{path}"),
                                "−".into(),
                                Event::Input {
                                    bind: bind.clone(),
                                    value: lower,
                                },
                                cx,
                            ))
                            .child(self.button(
                                format!("plus-{path}"),
                                "+".into(),
                                Event::Input {
                                    bind: bind.clone(),
                                    value: upper,
                                },
                                cx,
                            )),
                    )
            }
            RNode::Toggle { bind, label, value } => div().child(self.button(
                path,
                format!("{label}: {}", if *value { "on" } else { "off" }),
                Event::Input {
                    bind: bind.clone(),
                    value: Value::Bool(!value),
                },
                cx,
            )),
            RNode::Choice {
                bind,
                label,
                options,
                value,
            } => {
                let mut root = div().flex().flex_wrap().gap(css(8.0));
                if let Some(label) = label {
                    root = root.child(label.clone());
                }
                for (i, option) in options.iter().enumerate() {
                    root = root.child(self.button(
                        format!("{path}-{i}"),
                        format!("{} {option}", if option == value { "●" } else { "○" }),
                        Event::Input {
                            bind: bind.clone(),
                            value: Value::Text(option.clone()),
                        },
                        cx,
                    ));
                }
                root
            }
            RNode::TextInput {
                bind, label, value, ..
            } => div()
                .child(label.clone())
                .child(self.field(bind, value.clone(), false, cx)),
            RNode::NumberInput {
                bind, label, value, ..
            } => div()
                .child(label.clone())
                .child(self.field(bind, value.to_string(), true, cx)),
            RNode::Button {
                label,
                handler,
                enabled,
                ..
            } => div().child(
                self.button(
                    path,
                    label.clone(),
                    Event::Press {
                        handler: handler.clone(),
                    },
                    cx,
                )
                .disabled(!enabled),
            ),
            RNode::Readout { label, text, .. } => card().child(format!("{label}: {text}")),
            RNode::Badge { text, .. } => div().child(text.clone()),
            RNode::Meter {
                label,
                fraction,
                text,
                ..
            } => div().child(format!("{label}: {text}")).child(Meter::new(
                gpui::SharedString::from(path),
                *fraction as f32,
                1.0,
            )),
            RNode::Table { columns, rows, .. } => {
                let mut root = card()
                    .flex()
                    .flex_col()
                    .gap(css(8.0))
                    .child(columns.join("   |   "));
                for row in rows {
                    root = root.child(row.join("   |   "));
                }
                root
            }
            RNode::Plot { height, .. }
            | RNode::Canvas { height, .. }
            | RNode::Graph { height, .. }
            | RNode::BarChart { height, .. } => {
                let svg = crate::widget_svg::svg(&element.node);
                let image = if let Some(image) = self.image_cache.get(&svg) {
                    image.clone()
                } else {
                    if self.image_cache.len() >= 64 {
                        self.image_cache.clear();
                    }
                    let image =
                        Arc::new(Image::from_bytes(ImageFormat::Svg, svg.as_bytes().to_vec()));
                    self.image_cache.insert(svg, image.clone());
                    image
                };
                let mut root = div()
                    .flex()
                    .flex_col()
                    .child(img(image).w(css(640.0)).max_w_full().h(css(height.len().0)));
                if let RNode::Plot { x, y, layers, .. } = &element.node {
                    for layer in layers {
                        if let camp_widgets::resolve::RLayer::Handle {
                            handle,
                            at,
                            drag_x,
                            drag_y,
                            ..
                        } = layer
                        {
                            let mut row = div()
                                .flex()
                                .gap(css(8.0))
                                .child(format!("Handle ({:.2}, {:.2})", at[0], at[1]));
                            for (label, dx, dy) in [
                                ("←", -1.0, 0.0),
                                ("→", 1.0, 0.0),
                                ("↓", 0.0, -1.0),
                                ("↑", 0.0, 1.0),
                            ] {
                                if (*drag_x && dx != 0.0) || (*drag_y && dy != 0.0) {
                                    row = row.child(
                                        self.button(
                                            format!("{path}-{handle}-{label}"),
                                            label.into(),
                                            Event::Drag {
                                                handle: handle.clone(),
                                                x: (at[0] + dx * (x.max - x.min) / 100.0)
                                                    .clamp(x.min, x.max),
                                                y: (at[1] + dy * (y.max - y.min) / 100.0)
                                                    .clamp(y.min, y.max),
                                            },
                                            cx,
                                        ),
                                    );
                                }
                            }
                            root = root.child(row);
                        }
                    }
                }
                root
            }
            RNode::Timeline { events, current } => {
                let mut root = div().flex().flex_col().gap(css(12.0));
                for (i, event) in events.iter().enumerate() {
                    root = root.child(
                        card()
                            .child(format!(
                                "{} {} — {}",
                                if *current == Some(i) { "▶" } else { "" },
                                event.at,
                                event.title
                            ))
                            .children(event.detail.clone()),
                    );
                }
                root
            }
            RNode::Image { asset, alt, height } => {
                let mut root = div().child(alt.clone());
                if camp_ui::assets::bytes(asset).is_some() {
                    root = root.child(
                        img(gpui::ImageSource::Resource(gpui::Resource::Embedded(
                            asset.clone().into(),
                        )))
                        .h(css(height.len().0)),
                    );
                } else if let Some(base) = &self.asset_dir
                    && let (Ok(base), Ok(path)) =
                        (base.canonicalize(), base.join(asset).canonicalize())
                        && path.starts_with(base) {
                            root = root.child(img(path).h(css(height.len().0)));
                        }
                root
            }
            RNode::Sound { cue, label } => {
                let cue = *cue;
                div().child(
                    Button::new(gpui::SharedString::from(path), label.clone()).on_click(
                        cx.listener(move |this, _, _, _| {
                            if let Some(cue) = camp_sfx::Cue::from_id(cue.name()) {
                                this.sfx.play(cue);
                            }
                        }),
                    ),
                )
            }
            RNode::Prediction {
                prompt,
                check,
                status,
                explain,
            } => {
                let id = element.id.clone().unwrap_or_else(|| path.clone());
                let mut root = card().child(prompt.clone());
                if let Some(status) = status {
                    root = root
                        .child((if status.correct {
                                "Correct"
                            } else {
                                "Not quite"
                            }).to_string())
                        .children(explain.as_ref().map(|s| markdown(s)));
                } else {
                    match check {
                        RPredictionCheck::Choice { options } => {
                            for (i, option) in options.iter().enumerate() {
                                root = root.child(self.button(
                                    format!("{path}-{i}"),
                                    option.clone(),
                                    Event::Predict {
                                        id: id.clone(),
                                        answer: PredictionAnswer::Choice(option.clone()),
                                    },
                                    cx,
                                ));
                            }
                        }
                        RPredictionCheck::Number { unit } => {
                            let field = self.prediction_field(&path, cx);
                            let input = field.clone();
                            root = root.child(field).children(unit.clone()).child(
                                Button::new(
                                    gpui::SharedString::from(format!("predict-{path}")),
                                    "Check prediction",
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        if let Ok(value) = input.read(cx).text().parse() {
                                            this.dispatch(
                                                Event::Predict {
                                                    id: id.clone(),
                                                    answer: PredictionAnswer::Number(value),
                                                },
                                                cx,
                                            );
                                        }
                                    },
                                )),
                            );
                        }
                    }
                }
                root
            }
            RNode::Exercise { exercise } => {
                if !self.exercises.contains_key(&path) {
                    let exercise = exercise.clone();
                    let view = cx.new(|cx| crate::exercise::ExerciseView::new(exercise, cx));
                    self.exercises.insert(path.clone(), view);
                }
                div().child(self.exercises[&path].clone())
            }
        }
    }
    fn prediction_field(&mut self, path: &str, cx: &mut Context<Self>) -> Entity<TextInput> {
        let key = format!("prediction:{path}");
        if let Some(field) = self.fields.get(&key) {
            return field.clone();
        }
        let field = cx.new(TextInput::new);
        self.fields.insert(key, field.clone());
        field
    }
}
impl gpui::Render for WidgetView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = self.instance.resolved_tree().clone();
        let mut page = div().flex().flex_col().gap(css(12.0));
        if let Some(error) = &self.error {
            page = page.child(card().child(error.clone()));
        }
        page.child(self.node(&root, cx))
    }
}
