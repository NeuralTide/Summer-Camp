//! Native TeX layout to self-contained SVG glyph paths; no JS or webview.
use crate::style::css;
use gpui::{Div, Image, ImageFormat, div, img, prelude::*};
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, OnceLock},
};
type Rendered = (Arc<Image>, f32, f32);
static CACHE: OnceLock<Mutex<BTreeMap<(String, bool), Rendered>>> = OnceLock::new();
/// Unsupported TeX stays visible with its original source and a useful error.
pub fn math(source: &str, display: bool) -> Div {
    match render(source, display) {
        Ok((image, width, height)) => div()
            .flex()
            .items_center()
            .child(img(image).w(css(width)).h(css(height)).flex_none()),
        Err(error) => div().child(source.to_owned()).child(
            div()
                .text_size(css(12.0))
                .child(format!("Formula: {error}")),
        ),
    }
}
fn render(source: &str, display: bool) -> Result<Rendered, String> {
    let key = (source.to_owned(), display);
    let cache = CACHE.get_or_init(Default::default);
    if let Some(value) = cache.lock().unwrap().get(&key).cloned() {
        return Ok(value);
    }
    if source.len() > 12000 {
        return Err("formula is too long".into());
    }
    let font = latex_rust::MathFont::stix_two_math().map_err(|e| e.to_string())?;
    let mut options = latex_rust::SvgOptions::new();
    options.display = display;
    options.color = latex_rust::Color::rgb(
        camp_theme::color::INK.r(),
        camp_theme::color::INK.g(),
        camp_theme::color::INK.b(),
    );
    // KaTeX's displayMode sets the formula in \displaystyle (full-size
    // fractions and limits); say so explicitly.
    let source = if display { format!("\\displaystyle {source}") } else { source.to_owned() };
    let svg = latex_rust::latex_to_svg(&source, &font, &options).map_err(|e| e.to_string())?;
    let bounds = svg
        .split("viewBox=\"")
        .nth(1)
        .and_then(|v| v.split('"').next())
        .ok_or("formula has no bounds")?;
    let bounds: Vec<f32> = bounds
        .split_whitespace()
        .filter_map(|s| s.parse().ok())
        .collect();
    if bounds.len() != 4 {
        return Err("formula has invalid bounds".into());
    }
    // latex_rust's em is 12pt (16px); KaTeX sets `.katex` at 1.21em of the
    // 15.5px article text, 18.755px. Scale the drawing to match.
    const KATEX: f32 = 1.21 * 15.5 / 16.0;
    let value = (
        Arc::new(Image::from_bytes(ImageFormat::Svg, svg.as_bytes().to_vec())),
        (bounds[2] * 4.0 / 3.0 * KATEX).max(1.0),
        (bounds[3] * 4.0 / 3.0 * KATEX).max(1.0),
    );
    let mut cache = cache.lock().unwrap();
    if cache.len() >= 256 {
        cache.clear();
    }
    cache.insert(key, value.clone());
    Ok(value)
}
/// Speech/text fallbacks retain the original TeX rather than changing its meaning.
pub fn plain_math(source: &str) -> String {
    source.to_owned()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fractions_and_matrices_render_without_a_browser() {
        for tex in [
            r"\frac{1}{2}",
            r"e^{i\pi}+1=0",
            r"\begin{pmatrix}1&2\\3&4\end{pmatrix}",
        ] {
            let (_, w, h) = render(tex, true).unwrap();
            assert!(w > 0.0 && h > 0.0);
        }
        assert!(render(r"\notacommand", false).is_err());
    }
}
