//! Type: the text styles app.css names, and letter-spaced labels.
//!
//! Three families, each with one job (see the stylesheet's header):
//! Instrument Sans for headings, IBM Plex Sans for reading, IBM Plex Mono in
//! uppercase with tracking for interactive labels. GPUI has no
//! `letter-spacing`, so tracked labels go through [`Tracked`], which shapes the
//! run once and paints each glyph shifted by the accumulated spacing, the way
//! a browser applies `letter-spacing` (after every character, kerning kept).

use std::sync::Arc;

use camp_theme::{color, font};
use gpui::{
    App, Bounds, Div, Element, ElementId, FontFeatures, GlobalElementId, InspectorElementId,
    IntoElement, LayoutId, Pixels, ShapedLine, SharedString, Style, Styled, TextRun, Window, div,
    point, prelude::*, px,
};

use crate::style::{self, W500, W600, css, line};

/// Body text defaults, set on `body` in app.css: Plex Sans 15.5px / 1.6, ink.
pub fn body() -> Div {
    div()
        .font_family(font::BODY)
        .text_size(css(15.5))
        .line_height(line(1.6))
        .text_color(style::color(color::INK))
}

/// Extra text styling GPUI's `Styled` does not carry.
pub trait TextExt: Styled + Sized {
    /// `.tabular`: `font-variant-numeric: tabular-nums`.
    fn tabular(mut self) -> Self {
        self.text_style()
            .get_or_insert_with(Default::default)
            .font_features = Some(FontFeatures(Arc::new(vec![("tnum".into(), 1)])));
        self
    }
    /// `.mono`.
    fn mono(self) -> Self {
        self.font_family(font::MONO)
    }
    /// `.muted`.
    fn muted(self) -> Self {
        self.text_color(style::color(color::INK_SOFT))
    }
    /// `.faint`.
    fn faint(self) -> Self {
        self.text_color(style::color(color::INK_FAINT))
    }
    /// The display face at 600, as `h1`–`h4` and every titled label use it.
    fn display(self) -> Self {
        self.font_family(font::DISPLAY).font_weight(W600)
    }
}

impl<T: Styled> TextExt for T {}

/// Heading level, for [`heading`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum H {
    H1,
    H2,
    H3,
    H4,
}

impl H {
    /// The browser default size (`2em`, `1.5em`, `1.17em`, `1em` of the 15.5px
    /// body) that applies when no rule in app.css sets one.
    pub fn default_size(self) -> f32 {
        match self {
            H::H1 => 31.0,
            H::H2 => 23.25,
            H::H3 => 18.135,
            H::H4 => 15.5,
        }
    }
}

/// `h1`–`h4`: Instrument Sans 600, line-height 1.18, ink, no margin. Set the
/// size the context's rule gives (`.pagehead h1` is 27px, `.article h2` 21px)
/// with `.text_size(css(..))`.
pub fn heading(level: H, text: impl Into<SharedString>) -> Div {
    div()
        .display()
        .text_size(css(level.default_size()))
        .line_height(line(1.18))
        .text_color(style::color(color::INK))
        .child(text.into())
}

/// `.eyebrow`: mono 11px 500, 0.1em tracking, uppercase, faint.
pub fn eyebrow(text: impl Into<SharedString>) -> Div {
    div()
        .font_family(font::MONO)
        .text_size(css(11.0))
        .font_weight(W500)
        .text_color(style::color(color::INK_FAINT))
        .child(Tracked::upper(text, 0.1))
}

/// A stencilled label: mono, uppercase, tracked. The face of every button.
pub fn label(
    text: impl Into<SharedString>,
    size: f32,
    weight: gpui::FontWeight,
    tracking_em: f32,
) -> Div {
    div()
        .font_family(font::MONO)
        .text_size(css(size))
        .font_weight(weight)
        .child(Tracked::upper(text, tracking_em))
}

/// The default `.btn` label: mono 12.5px 600, 0.06em.
pub fn button_label(text: impl Into<SharedString>) -> Div {
    label(text, 12.5, W600, 0.06)
}

/// One line of text with CSS `letter-spacing`, in the inherited text style.
pub struct Tracked {
    text: SharedString,
    em: f32,
}

impl Tracked {
    pub fn new(text: impl Into<SharedString>, em: f32) -> Self {
        Self {
            text: text.into(),
            em,
        }
    }

    /// With `text-transform: uppercase` applied.
    pub fn upper(text: impl Into<SharedString>, em: f32) -> Self {
        let text: SharedString = text.into();
        Self::new(text.to_uppercase(), em)
    }
}

pub struct TrackedLayout {
    line: ShapedLine,
    spacing: Pixels,
    char_starts: Vec<usize>,
}

impl IntoElement for Tracked {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl Element for Tracked {
    type RequestLayoutState = TrackedLayout;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, TrackedLayout) {
        let ts = window.text_style();
        let font_size = ts.font_size.to_pixels(window.rem_size());
        let run = TextRun {
            len: self.text.len(),
            font: ts.font(),
            color: ts.color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let line = window
            .text_system()
            .shape_line(self.text.clone(), font_size, &[run], None);
        let spacing = font_size * self.em;
        let char_starts: Vec<usize> = self.text.char_indices().map(|(i, _)| i).collect();
        let mut style = Style::default();
        style.size.width = (line.width + spacing * char_starts.len() as f32).into();
        style.size.height = window.line_height().into();
        style.flex_shrink = 0.0;
        (
            window.request_layout(style, [], cx),
            TrackedLayout {
                line,
                spacing,
                char_starts,
            },
        )
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        _bounds: Bounds<Pixels>,
        _layout: &mut TrackedLayout,
        _window: &mut Window,
        _cx: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut TrackedLayout,
        _prepaint: &mut (),
        window: &mut Window,
        _cx: &mut App,
    ) {
        let color = window.text_style().color;
        let l = &layout.line;
        let padding_top = (bounds.size.height - l.ascent - l.descent) / 2.0;
        let baseline = bounds.origin.y + padding_top + l.ascent;
        for run in &l.runs {
            for g in &run.glyphs {
                let nth = layout.char_starts.partition_point(|&s| s < g.index);
                let x = bounds.origin.x + g.position.x + layout.spacing * nth as f32;
                let _ =
                    window.paint_glyph(point(x, baseline), run.font_id, g.id, l.font_size, color);
            }
        }
    }
}

/// A plain run of text in the inherited style, for building rich lines.
pub fn span(text: impl Into<SharedString>) -> Div {
    div().child(text.into())
}

/// An explicit zero-size spacer, for `margin` values between siblings.
pub fn gap(h: f32) -> Div {
    div().h(css(h)).w(px(0.0)).flex_none()
}
