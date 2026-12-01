//! Embedded assets: fonts, icon SVGs and the course-map scenery.
//!
//! Everything under `crates/camp-ui/assets` is compiled into the binary, so the
//! app has no install-time asset directory. GPUI's `svg()` and `img()` resolve
//! paths through [`Assets`]: `"icons/home.svg"`, `"scenery/pine.svg"`.

use std::borrow::Cow;

use gpui::{App, AssetSource, SharedString};
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "assets"]
struct Embedded;

/// The [`AssetSource`] for every camp-ui asset. Pass it to
/// `Application::new().with_assets(Assets)`.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        Ok(Embedded::get(path).map(|f| f.data))
    }

    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(Embedded::iter()
            .filter(|p| p.starts_with(path))
            .map(|p| SharedString::from(p.into_owned()))
            .collect())
    }
}

/// Raw bytes of an embedded asset, for callers that render outside GPUI's
/// asset pipeline (the parity tool, tests).
pub fn bytes(path: &str) -> Option<Cow<'static, [u8]>> {
    Embedded::get(path).map(|f| f.data)
}

/// Register every bundled face with GPUI's text system.
///
/// Static instances only: GPUI's Linux text stack ignores a variable font's
/// weight axis, so Instrument Sans ships as four cuts of the web's variable
/// file, and IBM Plex as IBM's own per-weight files (the same outlines the web
/// build serves as woff2, see `packages/ui/src/styles/fonts.css`).
pub fn register_fonts(cx: &mut App) {
    let fonts: Vec<Cow<'static, [u8]>> = Embedded::iter()
        .filter(|p| p.starts_with("fonts/") && p.ends_with(".ttf"))
        .filter_map(|p| Embedded::get(&p))
        .map(|f| f.data)
        .collect();
    cx.text_system()
        .add_fonts(fonts)
        .expect("bundled font failed to load");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tutor_label_is_embedded() {
        assert!(bytes("icons/ask-label.svg").is_some());
    }

    #[test]
    fn every_font_weight_is_embedded() {
        for f in [
            "IBMPlexSans-Regular",
            "IBMPlexSans-Italic",
            "IBMPlexSans-Medium",
            "IBMPlexSans-SemiBold",
            "IBMPlexSans-Bold",
            "IBMPlexMono-Regular",
            "IBMPlexMono-Medium",
            "IBMPlexMono-SemiBold",
            "IBMPlexMono-Bold",
            "instrument-sans-400",
            "instrument-sans-500",
            "instrument-sans-600",
            "instrument-sans-700",
        ] {
            assert!(bytes(&format!("fonts/{f}.ttf")).is_some(), "{f} missing");
        }
    }
}
