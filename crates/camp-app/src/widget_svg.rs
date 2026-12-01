//! Deterministic SVG for the widget renderer's charts and geometry.
use camp_widgets::resolve::*;
use camp_widgets::tokens::ColorToken;
use std::fmt::Write;
const W: f64 = 640.0;
const H: f64 = 320.0;
fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
fn color(c: ColorToken) -> String {
    let c = c.rgba(None);
    format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())
}
fn optional(c: Option<ColorToken>) -> String {
    c.map(color).unwrap_or_else(|| "none".into())
}
fn pt(p: [f64; 2], x: [f64; 2], y: [f64; 2]) -> [f64; 2] {
    [
        40.0 + (p[0] - x[0]) / (x[1] - x[0]) * 560.0,
        280.0 - (p[1] - y[0]) / (y[1] - y[0]) * 240.0,
    ]
}
fn points(items: &[[f64; 2]], x: [f64; 2], y: [f64; 2]) -> String {
    items
        .iter()
        .map(|p| {
            let p = pt(*p, x, y);
            format!("{},{}", p[0], p[1])
        })
        .collect::<Vec<_>>()
        .join(" ")
}
fn line(out: &mut String, from: [f64; 2], to: [f64; 2], c: ColorToken, width: f32, dashed: bool) {
    let _ = write!(
        out,
        "<line x1='{}' y1='{}' x2='{}' y2='{}' stroke='{}' stroke-width='{width}' {}/>",
        from[0],
        from[1],
        to[0],
        to[1],
        color(c),
        if dashed { "stroke-dasharray='6 4'" } else { "" }
    );
}
fn label(out: &mut String, at: [f64; 2], text: &str, c: ColorToken, size: f32) {
    let _ = write!(
        out,
        "<text x='{}' y='{}' fill='{}' font-size='{size}' font-family='sans-serif'>{}</text>",
        at[0],
        at[1],
        color(c),
        esc(text)
    );
}
fn shapes(out: &mut String, items: &[RShape], x: [f64; 2], y: [f64; 2]) {
    for shape in items {
        match shape {
            RShape::Circle {
                at,
                r,
                fill,
                stroke,
            } => {
                let p = pt(*at, x, y);
                let rx = r / (x[1] - x[0]) * 560.0;
                let ry = r / (y[1] - y[0]) * 240.0;
                let _ = write!(
                    out,
                    "<ellipse cx='{}' cy='{}' rx='{rx}' ry='{ry}' fill='{}' stroke='{}'/>",
                    p[0],
                    p[1],
                    optional(*fill),
                    optional(*stroke)
                );
            }
            RShape::Rect {
                at,
                size,
                fill,
                stroke,
            } => {
                let p = pt(*at, x, y);
                let q = pt([at[0] + size[0], at[1] + size[1]], x, y);
                let _ = write!(
                    out,
                    "<rect x='{}' y='{}' width='{}' height='{}' fill='{}' stroke='{}'/>",
                    p[0].min(q[0]),
                    p[1].min(q[1]),
                    (q[0] - p[0]).abs(),
                    (q[1] - p[1]).abs(),
                    optional(*fill),
                    optional(*stroke)
                );
            }
            RShape::Line {
                from,
                to,
                color,
                stroke,
                dashed,
            } => line(
                out,
                pt(*from, x, y),
                pt(*to, x, y),
                *color,
                stroke.len().0,
                *dashed,
            ),
            RShape::Arrow {
                from,
                to,
                color,
                stroke,
            } => {
                line(
                    out,
                    pt(*from, x, y),
                    pt(*to, x, y),
                    *color,
                    stroke.len().0,
                    false,
                );
                arrow(out, pt(*from, x, y), pt(*to, x, y), *color);
            }
            RShape::Polyline {
                points: p,
                color: c,
                stroke,
                closed,
                fill,
            } => {
                let tag = if *closed { "polygon" } else { "polyline" };
                let _ = write!(
                    out,
                    "<{tag} points='{}' fill='{}' stroke='{}' stroke-width='{}'/>",
                    points(p, x, y),
                    optional(*fill),
                    color(*c),
                    stroke.len().0
                );
            }
            RShape::Text {
                at,
                text,
                color,
                size,
            } => label(out, pt(*at, x, y), text, *color, size.len().0),
            RShape::Group {
                transform,
                shapes: children,
            } => {
                // Convert the authored world transform into SVG space before recursing.
                let angle = -transform.rotate;
                let origin = pt([0.0, 0.0], x, y);
                let tx = transform.translate[0] / (x[1] - x[0]) * 560.0;
                let ty = -transform.translate[1] / (y[1] - y[0]) * 240.0;
                let _ = write!(
                    out,
                    "<g transform='translate({tx} {ty}) translate({} {}) rotate({angle}) scale({}) translate({} {})'>",
                    origin[0], origin[1], transform.scale, -origin[0], -origin[1]
                );
                shapes(out, children, x, y);
                out.push_str("</g>");
            }
        }
    }
}
fn arrow(out: &mut String, from: [f64; 2], to: [f64; 2], c: ColorToken) {
    let angle = (to[1] - from[1]).atan2(to[0] - from[0]);
    for side in [-0.5f64, 0.5] {
        let p = [
            to[0] - 10.0 * (angle + side).cos(),
            to[1] - 10.0 * (angle + side).sin(),
        ];
        line(out, p, to, c, 2.0, false);
    }
}
pub fn svg(node: &RNode) -> String {
    let mut out = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{W}' height='{H}' viewBox='0 0 {W} {H}'><rect width='{W}' height='{H}' fill='#fffdf8'/>"
    );
    match node {
        RNode::Plot { x, y, layers, .. } => {
            let xr = [x.min, x.max];
            let yr = [y.min, y.max];
            for i in 0..=4 {
                let f = i as f64 / 4.0;
                let px = 40.0 + 560.0 * f;
                let py = 280.0 - 240.0 * f;
                if x.grid {
                    line(
                        &mut out,
                        [px, 40.0],
                        [px, 280.0],
                        ColorToken::InkFaint,
                        0.3,
                        false,
                    );
                }
                if y.grid {
                    line(
                        &mut out,
                        [40.0, py],
                        [600.0, py],
                        ColorToken::InkFaint,
                        0.3,
                        false,
                    );
                }
                label(
                    &mut out,
                    [px, 300.0],
                    &format!("{:.2}", x.min + f * (x.max - x.min)),
                    ColorToken::Ink,
                    11.0,
                );
                label(
                    &mut out,
                    [0.0, py],
                    &format!("{:.2}", y.min + f * (y.max - y.min)),
                    ColorToken::Ink,
                    11.0,
                );
            }
            if let Some(text) = &x.label {
                label(&mut out, [310.0, 318.0], text, ColorToken::Ink, 12.0);
            }
            if let Some(text) = &y.label {
                label(&mut out, [42.0, 25.0], text, ColorToken::Ink, 12.0);
            }
            out.push_str("<clipPath id='chart'><rect x='40' y='40' width='560' height='240'/></clipPath><g clip-path='url(#chart)'>");
            for layer in layers {
                match layer {
                    RLayer::Curve {
                        runs,
                        color: c,
                        stroke,
                        dashed,
                        ..
                    } => {
                        for run in runs {
                            let _ = write!(
                                out,
                                "<polyline points='{}' fill='none' stroke='{}' stroke-width='{}' {}/>",
                                points(run, xr, yr),
                                color(*c),
                                stroke.len().0,
                                if *dashed {
                                    "stroke-dasharray='6 4'"
                                } else {
                                    ""
                                }
                            );
                        }
                    }
                    RLayer::Points {
                        points: ps,
                        color: c,
                        ..
                    } => {
                        for p in ps {
                            let p = pt(*p, xr, yr);
                            let _ = write!(
                                out,
                                "<circle cx='{}' cy='{}' r='4' fill='{}'/>",
                                p[0],
                                p[1],
                                color(*c)
                            );
                        }
                    }
                    RLayer::Segment {
                        from,
                        to,
                        color,
                        stroke,
                        dashed,
                        extend,
                        ..
                    } => {
                        let (mut a, mut b) = (*from, *to);
                        if *extend {
                            let dx = b[0] - a[0];
                            let dy = b[1] - a[1];
                            a = [from[0] - 10000.0 * dx, from[1] - 10000.0 * dy];
                            b = [to[0] + 10000.0 * dx, to[1] + 10000.0 * dy];
                        }
                        line(
                            &mut out,
                            pt(a, xr, yr),
                            pt(b, xr, yr),
                            *color,
                            stroke.len().0,
                            *dashed,
                        );
                    }
                    RLayer::Vector {
                        from, to, color, ..
                    } => {
                        let a = pt(*from, xr, yr);
                        let b = pt(*to, xr, yr);
                        line(&mut out, a, b, *color, 2.0, false);
                        arrow(&mut out, a, b, *color);
                    }
                    RLayer::Area { polygon, color: c } => {
                        let _ = write!(
                            out,
                            "<polygon points='{}' fill='{}' opacity='0.25'/>",
                            points(polygon, xr, yr),
                            color(*c)
                        );
                    }
                    RLayer::Label {
                        at,
                        text,
                        color,
                        size,
                    } => label(&mut out, pt(*at, xr, yr), text, *color, size.len().0),
                    RLayer::Handle {
                        at,
                        color: c,
                        label: text,
                        ..
                    } => {
                        let p = pt(*at, xr, yr);
                        let _ = write!(
                            out,
                            "<circle cx='{}' cy='{}' r='7' fill='{}' stroke='#272622' stroke-width='2'/>",
                            p[0],
                            p[1],
                            color(*c)
                        );
                        if let Some(text) = text {
                            label(&mut out, [p[0] + 10.0, p[1] - 10.0], text, *c, 12.0);
                        }
                    }
                }
            }
            out.push_str("</g>");
        }
        RNode::Canvas {
            view,
            shapes: items,
            ..
        } => shapes(&mut out, items, view.x, view.y),
        RNode::Graph {
            nodes,
            edges,
            directed,
            ..
        } => {
            for edge in edges {
                if let (Some(a), Some(b)) = (
                    nodes.iter().find(|n| n.id == edge.from),
                    nodes.iter().find(|n| n.id == edge.to),
                ) {
                    let a = [40.0 + a.at[0] * 560.0, 40.0 + a.at[1] * 240.0];
                    let b = [40.0 + b.at[0] * 560.0, 40.0 + b.at[1] * 240.0];
                    line(&mut out, a, b, edge.color, 2.0, edge.dashed);
                    if *directed {
                        arrow(&mut out, a, b, edge.color);
                    }
                    if let Some(text) = &edge.label {
                        label(
                            &mut out,
                            [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0],
                            text,
                            edge.color,
                            12.0,
                        );
                    }
                }
            }
            for node in nodes {
                let p = [40.0 + node.at[0] * 560.0, 40.0 + node.at[1] * 240.0];
                let _ = write!(
                    out,
                    "<circle cx='{}' cy='{}' r='18' fill='{}' stroke='#272622'/>",
                    p[0],
                    p[1],
                    color(node.color)
                );
                label(
                    &mut out,
                    [p[0] + 20.0, p[1]],
                    &node.label,
                    ColorToken::Ink,
                    13.0,
                );
            }
        }
        RNode::BarChart { bars, max, .. } => {
            for (i, bar) in bars.iter().enumerate() {
                let width = 540.0 / bars.len().max(1) as f64;
                let h = if *max > 0.0 {
                    bar.value / max * 220.0
                } else {
                    0.0
                };
                let x = 50.0 + i as f64 * width;
                let _ = write!(
                    out,
                    "<rect x='{x}' y='{}' width='{}' height='{}' fill='{}'/>",
                    270.0 - h.max(0.0),
                    width * 0.8,
                    h.max(0.0),
                    color(bar.color)
                );
                label(&mut out, [x, 290.0], &bar.label, ColorToken::Ink, 12.0);
                label(
                    &mut out,
                    [x, 260.0 - h.max(0.0)],
                    &bar.text,
                    ColorToken::Ink,
                    12.0,
                );
            }
        }
        _ => {}
    }
    out.push_str("</svg>");
    out
}
