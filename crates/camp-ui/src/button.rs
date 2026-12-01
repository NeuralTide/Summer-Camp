//! `.btn` and its modifiers, and `.tab-btn`.

use camp_theme::{Rgba, color, radius};
use gpui::{
    AnyElement, App, ClickEvent, ElementId, IntoElement, ParentElement, RenderOnce, SharedString,
    Window, div, prelude::*, px, relative,
};
use smallvec::SmallVec;

use crate::icon::{Icon, icon};
use crate::pressable::{Forced, Physics, pressable};
use crate::style::{self, W500, W600, css, ledge_of, len};
use crate::text::{Tracked, label};

type ClickHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>;

/// `.btn--primary`, `--correct`, `--wrong`, `--ghost`, `--flat`, or none.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Variant {
    #[default]
    Default,
    Primary,
    Correct,
    Wrong,
    Ghost,
    Flat,
}

/// `.btn--lg`, `.btn--sm`, `.btn--icon`, `.btn--round`, or the base size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Size {
    #[default]
    Md,
    Lg,
    Sm,
    /// 38×38, plank radius.
    Icon,
    /// 44×44 circle.
    Round,
    /// `.composer__send`: a 38×38 circle.
    RoundSm,
}

impl Variant {
    /// The physics for this variant. `accent` is `--accent`, which a course
    /// overrides with its own colour.
    pub fn physics(self, accent: Rgba) -> Physics {
        let base = Physics::default();
        match self {
            // `.btn:hover` warms the white face to cream.
            Variant::Default => Physics {
                hover_fill: color::CREAM,
                ..base
            },
            Variant::Primary => Physics {
                fill: accent,
                // `.btn--primary:hover { background: #ffb370 }`: a step lighter
                // than ember. With a course accent there is no authored hover,
                // so it takes the same 30% step toward white.
                hover_fill: if accent == color::ACCENT {
                    Rgba::rgb(0xffb370)
                } else {
                    accent.mix(color::PAPER, 0.7)
                },
                ledge: ledge_of(accent, 0.7),
                text: color::ACCENT_TEXT,
                hover_text: color::ACCENT_TEXT,
                ..base
            },
            Variant::Correct => Physics {
                fill: color::CORRECT,
                hover_fill: color::CORRECT,
                ledge: ledge_of(color::CORRECT, 0.7),
                ..base
            },
            Variant::Wrong => Physics {
                fill: color::WRONG,
                hover_fill: color::WRONG,
                ledge: ledge_of(color::WRONG, 0.7),
                text: color::PAPER,
                hover_text: color::PAPER,
                ..base
            },
            Variant::Ghost => Physics {
                fill: style::TRANSPARENT,
                hover_fill: color::CREAM,
                hover_lift: 0.0,
                sinks: false,
                shadow: false,
                ..base
            },
            Variant::Flat => Physics {
                fill: color::CREAM_DEEP,
                hover_fill: color::CREAM_DEEPER,
                ledge: color::CREAM_DEEPER,
                text: color::INK_SOFT,
                hover_text: color::INK_SOFT,
                ..base
            },
        }
    }
}

/// A `.btn`.
///
/// ```ignore
/// Button::new("start", "Start").variant(Variant::Primary).size(Size::Lg).on_click(|_, _, _| {})
/// ```
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: Option<SharedString>,
    icon: Option<(Icon, f32)>,
    variant: Variant,
    size: Size,
    disabled: bool,
    accent: Rgba,
    physics: Option<Physics>,
    text_color: Option<Rgba>,
    surface: Option<Rgba>,
    full_width: Option<bool>,
    forced: Forced,
    on_click: Option<ClickHandler>,
    children: SmallVec<[AnyElement; 2]>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self::bare(id).label(label)
    }

    /// A button with no label, for icon buttons and custom content.
    pub fn bare(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            label: None,
            icon: None,
            variant: Variant::Default,
            size: Size::Md,
            disabled: false,
            accent: color::ACCENT,
            physics: None,
            text_color: None,
            surface: None,
            full_width: None,
            forced: Forced::None,
            on_click: None,
            children: SmallVec::new(),
        }
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// A leading icon at a CSS size.
    pub fn icon(mut self, which: Icon, size: f32) -> Self {
        self.icon = Some((which, size));
        self
    }
    /// The colour the button sits on, when it is not a card's cream (the
    /// player's white page); the disabled look is mixed against it.
    pub fn surface(mut self, c: Rgba) -> Self {
        self.surface = Some(c);
        self
    }
    pub fn variant(mut self, v: Variant) -> Self {
        self.variant = v;
        self
    }
    pub fn size(mut self, s: Size) -> Self {
        self.size = s;
        self
    }
    pub fn disabled(mut self, d: bool) -> Self {
        self.disabled = d;
        self
    }
    /// Override `--accent` (a course's own colour) for `Primary`.
    pub fn accent(mut self, accent: Rgba) -> Self {
        self.accent = accent;
        self
    }
    /// Replace the physics outright, for one-off members like `.node-panel__action`.
    pub fn physics(mut self, p: Physics) -> Self {
        self.physics = Some(p);
        self
    }
    /// Label colour override (`.node-panel__action`'s tinted ink).
    pub fn text_color(mut self, c: Rgba) -> Self {
        self.text_color = Some(c);
        self
    }
    /// Stretch to the container. `Size::Lg` does this by default (`width: 100%`).
    pub fn full_width(mut self, w: bool) -> Self {
        self.full_width = Some(w);
        self
    }
    /// Pin the hover or active look (gallery, parity captures).
    pub fn forced(mut self, f: Forced) -> Self {
        self.forced = f;
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(f));
        self
    }
}

impl ParentElement for Button {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.children.extend(elements)
    }
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut p = self
            .physics
            .unwrap_or_else(|| self.variant.physics(self.accent));
        if let Some(c) = self.text_color {
            p.text = c;
            p.hover_text = c;
        }
        if let Some(c) = self.surface {
            p.surface = c;
        }
        let (pad_y, pad_x, font, ledge_h) = match self.size {
            Size::Md => (12.0, 20.0, 12.5, 4.0),
            Size::Lg => (15.0, 28.0, 13.0, 5.0),
            Size::Sm => (8.0, 14.0, 11.0, 3.0),
            Size::Icon | Size::Round | Size::RoundSm => (0.0, 0.0, 12.5, 4.0),
        };
        if self.physics.is_none() {
            p.ledge_h = ledge_h;
        }

        let mut el = pressable(self.id, p, self.disabled, self.forced, window, cx)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(css(8.0))
            .whitespace_nowrap();
        el = match self.size {
            Size::Icon => el.size(css(38.0)).rounded(len(radius::SM)),
            Size::Round => el.size(css(44.0)).rounded_full(),
            Size::RoundSm => el.size(css(38.0)).rounded_full().text_size(css(15.0)),
            _ => el.py(css(pad_y)).px(css(pad_x)).rounded(len(radius::PILL)),
        };
        if self.full_width.unwrap_or(self.size == Size::Lg) {
            el = el.w(relative(1.0)).flex_shrink();
        }
        if let Some((i, s)) = self.icon {
            el = el.child(icon(i, s));
        }
        if let Some(l) = self.label {
            el = el.child(label(l, font, W600, 0.06));
        }
        el = el.children(self.children);
        if let (Some(f), false) = (self.on_click, self.disabled) {
            el = el.on_click(f);
        }
        el
    }
}

/// A `.tab-btn`: the Path/About tabs in the course header.
#[derive(IntoElement)]
pub struct TabButton {
    id: ElementId,
    label: SharedString,
    icon: Option<(Icon, f32)>,
    /// An inline `color` override, e.g. the library's red "Delete course".
    text: Option<Rgba>,
    full_width: bool,
    selected: bool,
    disabled: bool,
    forced: Forced,
    on_click: Option<ClickHandler>,
}

impl TabButton {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            text: None,
            full_width: false,
            selected: false,
            disabled: false,
            forced: Forced::None,
            on_click: None,
        }
    }
    pub fn icon(mut self, which: Icon, size: f32) -> Self {
        self.icon = Some((which, size));
        self
    }
    /// Override the label colour at rest and on hover.
    pub fn text_color(mut self, c: Rgba) -> Self {
        self.text = Some(c);
        self
    }
    /// `width: 100%`.
    pub fn full_width(mut self, w: bool) -> Self {
        self.full_width = w;
        self
    }
    /// `aria-pressed="true"`.
    pub fn selected(mut self, s: bool) -> Self {
        self.selected = s;
        self
    }
    pub fn disabled(mut self, d: bool) -> Self {
        self.disabled = d;
        self
    }
    pub fn forced(mut self, f: Forced) -> Self {
        self.forced = f;
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(f));
        self
    }

    pub fn physics(selected: bool) -> Physics {
        let base = Physics {
            ledge_h: 3.0,
            disabled_opacity: 0.4,
            disabled_drops_cast: false,
            ..Physics::default()
        };
        if selected {
            let ink = color::INK;
            Physics {
                fill: ink,
                hover_fill: ink,
                ledge: ledge_of(ink, 0.55),
                text: color::PAPER,
                hover_text: color::PAPER,
                ..base
            }
        } else {
            Physics {
                fill: color::PAPER,
                hover_fill: color::CREAM_DEEP,
                text: color::INK_SOFT,
                hover_text: color::INK,
                ..base
            }
        }
    }
}

impl RenderOnce for TabButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let mut physics = Self::physics(self.selected);
        if let Some(c) = self.text {
            physics.text = c;
            physics.hover_text = c;
        }
        let mut el = pressable(
            self.id,
            physics,
            self.disabled,
            self.forced,
            window,
            cx,
        )
        .flex()
        .flex_none()
        .items_center()
        .gap(css(6.0))
        .py(css(8.0))
        .px(css(14.0))
        .rounded(len(radius::PILL))
        .text_size(css(13.0))
        .font_weight(W500)
        .whitespace_nowrap();
        if self.full_width {
            el = el.w_full();
        }
        if self.disabled {
            el = el.cursor_default();
        }
        if let Some((i, s)) = self.icon {
            el = el.child(icon(i, s));
        }
        el = el.child(self.label);
        if let (Some(f), false) = (self.on_click, self.disabled) {
            el = el.on_click(f);
        }
        el
    }
}

/// `.icon-btn`: a 30px square outline button (order-item moves, outline rows).
#[derive(IntoElement)]
pub struct IconButton {
    id: ElementId,
    icon: Icon,
    size: f32,
    disabled: bool,
    forced: Forced,
    on_click: Option<ClickHandler>,
}

impl IconButton {
    pub fn new(id: impl Into<ElementId>, which: Icon) -> Self {
        Self {
            id: id.into(),
            icon: which,
            size: 16.0,
            disabled: false,
            forced: Forced::None,
            on_click: None,
        }
    }
    pub fn icon_size(mut self, s: f32) -> Self {
        self.size = s;
        self
    }
    pub fn disabled(mut self, d: bool) -> Self {
        self.disabled = d;
        self
    }
    pub fn forced(mut self, f: Forced) -> Self {
        self.forced = f;
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(f));
        self
    }
}

impl RenderOnce for IconButton {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let hover = self.forced == Forced::Hover && !self.disabled;
        let mut el = div()
            .id(self.id)
            .size(css(30.0))
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded(css(8.0))
            .border(crate::style::bw(1.5))
            .border_color(style::color(color::BORDER_SOFT))
            .text_color(style::color(if hover {
                color::INK
            } else {
                color::INK_FAINT
            }))
            .when(hover, |d| d.bg(style::color(color::LOCKED)))
            .child(icon(self.icon, self.size));
        if self.disabled {
            el = el.opacity(0.3).cursor_not_allowed();
        } else {
            el = el.cursor_pointer().hover(|s| {
                s.text_color(style::color(color::INK))
                    .bg(style::color(color::LOCKED))
            });
            if let Some(f) = self.on_click {
                el = el.on_click(f);
            }
        }
        el
    }
}

/// The ghost icon button holding the hearts count in the lesson player's top bar.
pub fn hearts(id: impl Into<ElementId>, count: u32) -> Button {
    Button::bare(id)
        .variant(Variant::Ghost)
        .size(Size::Icon)
        .text_color(color::FLAME)
        .child(icon(Icon::Heart, 15.0))
        .child(
            div()
                .ml(css(4.0))
                .text_size(css(13.0))
                .font_family(camp_theme::font::BODY)
                .child(Tracked::new(count.to_string(), 0.0)),
        )
}

#[allow(dead_code)]
fn _assert_px(_: gpui::Pixels) -> gpui::Pixels {
    px(0.0)
}
