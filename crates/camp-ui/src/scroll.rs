//! Scroll-linked effects the web gets from the document scroll:
//! `position: sticky` and the headers that fade as they scroll away.
//!
//! GPUI has neither sticky positioning nor scroll events a view can watch,
//! so a screen tracks its scroll container with a [`ScrollHandle`], re-renders
//! on wheel events, and places things from measurements. Boxes are measured in
//! content coordinates, which do not change as the content scrolls, so the
//! placement uses this frame's offset and never lags a frame behind it.

use std::{cell::Cell, rc::Rc};

use gpui::{IntoElement, ScrollHandle, Styled, canvas};

/// A box's top and bottom in the scrolled content, in pixels.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Span {
    pub top: f32,
    pub bottom: f32,
}

impl Span {
    pub fn height(self) -> f32 {
        self.bottom - self.top
    }
}

/// A slot a measured span is written into.
pub type SpanCell = Rc<Cell<Span>>;

/// The main scroll container, as the effects need it.
#[derive(Clone, Default)]
pub struct Scroll {
    handle: ScrollHandle,
}

impl Scroll {
    pub fn new(handle: ScrollHandle) -> Self {
        Self { handle }
    }

    /// How far the content has scrolled (`window.scrollY`).
    pub fn y(&self) -> f32 {
        -f32::from(self.handle.offset().y)
    }

    /// A child that records its parent's span into `into` each frame. The
    /// parent must not itself be shifted by a scroll effect, or the shift
    /// feeds back into the input.
    pub fn measure(&self, into: SpanCell) -> impl IntoElement {
        let handle = self.handle.clone();
        canvas(
            move |bounds, _, _| {
                let viewport = f32::from(handle.bounds().origin.y);
                let top = f32::from(bounds.origin.y) - viewport - f32::from(handle.offset().y);
                into.set(Span {
                    top,
                    bottom: top + f32::from(bounds.size.height),
                });
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full()
    }
}

/// `position: sticky; top: <top>`: how far down to shift a box whose margin
/// box is `item` so it stays `top` below the viewport's top edge, without
/// leaving `container`.
pub fn sticky_shift(scroll_y: f32, top: f32, item: Span, container: Span) -> f32 {
    let want = scroll_y + top - item.top;
    let room = container.bottom - item.bottom;
    want.min(room).max(0.0)
}

/// `--head-fade`: 0 at rest, 1 once `distance` has been spent.
pub fn fade(spent: f32, distance: f32) -> f32 {
    if distance <= 0.0 {
        return 0.0;
    }
    (spent / distance).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sticks_then_is_pushed_by_its_container() {
        let item = Span { top: 100.0, bottom: 150.0 };
        let section = Span { top: 100.0, bottom: 400.0 };
        // Not yet reached.
        assert_eq!(sticky_shift(50.0, 12.0, item, section), 0.0);
        // Stuck 12px below the top.
        assert_eq!(sticky_shift(200.0, 12.0, item, section), 112.0);
        // The section's end pushes it no further than its own bottom.
        assert_eq!(sticky_shift(1000.0, 12.0, item, section), 250.0);
    }

    #[test]
    fn fade_is_clamped() {
        assert_eq!(fade(-5.0, 10.0), 0.0);
        assert_eq!(fade(5.0, 10.0), 0.5);
        assert_eq!(fade(50.0, 10.0), 1.0);
        assert_eq!(fade(5.0, 0.0), 0.0);
    }
}
