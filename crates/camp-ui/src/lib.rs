//! Summer Camp's native component library.
//!
//! Every screen in the desktop app is built from this crate, and every value in
//! it comes from `packages/ui/src/styles/app.css`: tokens through `camp_theme`,
//! component-level values written inline here with [`style::css`] next to the
//! selector they came from. The web app is the visual spec; the gallery binary
//! and parity capture are planned; their binaries are currently placeholders.
//!
//! Call [`init`] once at startup, and pass [`Assets`] to
//! `Application::new().with_assets(..)` so icons and scenery resolve.

pub mod assets;
pub mod button;
pub mod card;
pub mod confetti;
pub mod controls;
pub mod icon;
pub mod input;
pub mod markdown;
pub mod math;
pub mod motion;
pub mod node;
pub mod overlay;
pub mod pill;
pub mod pressable;
pub mod scroll;
pub mod shell;
pub mod style;
pub mod text;

pub use assets::Assets;
pub use icon::{Icon, icon};

use gpui::App;

/// Register the bundled fonts and the text-input key bindings. Call once,
/// before the first window opens.
pub fn init(cx: &mut App) {
    assets::register_fonts(cx);
    input::bind_keys(cx);
}
