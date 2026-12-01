//! Native Markdown with TeX, ported from `packages/ui/src/lib/markdown.ts` and
//! the `.article` rules in `app.css`.
//!
//! Two stages. [`parse`] turns source into [`Block`]s and needs no window, so
//! it is unit-tested. [`markdown`] lays the blocks out. Paragraph text keeps
//! its inline styling (bold, italic, code, links) in one wrapping text run;
//! inline maths flows with the words around it instead of breaking the line.

use crate::style::{self, W600, css};
use camp_theme::{color, font, radius};
use gpui::{
    AnyElement, Div, FontStyle, FontWeight, InteractiveText, SharedString, StrikethroughStyle,
    StyledText, TextRun, UnderlineStyle, div, prelude::*, relative,
};
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

/* ------------------------------------------------------------------ */
/* Model                                                              */
/* ------------------------------------------------------------------ */

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Span {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub strike: bool,
    pub link: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Inline {
    Text(String, Span),
    /// TeX source and whether it was `$$display$$`.
    Math(String, bool),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Paragraph(Vec<Inline>),
    Heading(u8, Vec<Inline>),
    Code(String),
    Quote(Vec<Block>),
    /// `start` is `Some` for an ordered list.
    List {
        start: Option<u64>,
        items: Vec<Vec<Block>>,
    },
    Table {
        head: Vec<Vec<Inline>>,
        rows: Vec<Vec<Vec<Inline>>>,
    },
    Rule,
}

/* ------------------------------------------------------------------ */
/* Maths extraction (same rules as markdown.ts)                       */
/* ------------------------------------------------------------------ */

/// Pulls TeX out before markdown parsing, because markdown would mangle it:
/// underscores become emphasis and backslashes get eaten. Each formula is
/// replaced by ` MATH<n> `, a token markdown leaves alone.
///
/// `$$…$$` first (may span lines), then `$…$` on one line where neither
/// dollar is backslash-escaped, matching the regexes in markdown.ts.
fn stash_math(source: &str) -> (String, Vec<(String, bool)>) {
    let mut slots = Vec::new();
    let mut after_block = String::with_capacity(source.len());
    let mut rest = source;
    while let Some(open) = rest.find("$$") {
        let Some(close) = rest[open + 2..].find("$$").filter(|&c| c > 0) else {
            break;
        };
        after_block.push_str(&rest[..open]);
        after_block.push_str(&format!(" MATH{} ", slots.len()));
        slots.push((rest[open + 2..open + 2 + close].trim().to_owned(), true));
        rest = &rest[open + 2 + close + 2..];
    }
    after_block.push_str(rest);

    let bytes = after_block.as_bytes();
    let mut out = String::with_capacity(after_block.len());
    let mut i = 0;
    let mut copied = 0;
    while i < bytes.len() {
        if bytes[i] == b'$' && (i == 0 || bytes[i - 1] != b'\\') {
            // Lazy: the first unescaped `$` after at least one character, with
            // no newline or `$` in between.
            let mut j = i + 1;
            let mut end = None;
            while j < bytes.len() && bytes[j] != b'\n' {
                if bytes[j] == b'$' {
                    if j > i + 1 && bytes[j - 1] != b'\\' {
                        end = Some(j);
                    }
                    break;
                }
                j += 1;
            }
            if let Some(end) = end {
                out.push_str(&after_block[copied..i]);
                out.push_str(&format!(" MATH{} ", slots.len()));
                slots.push((after_block[i + 1..end].trim().to_owned(), false));
                i = end + 1;
                copied = i;
                continue;
            }
        }
        i += 1;
    }
    out.push_str(&after_block[copied..]);
    (out, slots)
}

/* ------------------------------------------------------------------ */
/* Parser                                                             */
/* ------------------------------------------------------------------ */

enum Frame {
    Blocks(Vec<Block>),
    Quote(Vec<Block>),
    List(Option<u64>, Vec<Vec<Block>>),
    Item(Vec<Block>),
    Table {
        head: Vec<Vec<Inline>>,
        rows: Vec<Vec<Vec<Inline>>>,
        row: Vec<Vec<Inline>>,
    },
}

enum Open {
    Paragraph,
    Heading(u8),
    Cell,
}

struct Builder<'a> {
    slots: &'a [(String, bool)],
    frames: Vec<Frame>,
    open: Option<(Open, Vec<Inline>)>,
    code: Option<String>,
    bold: u32,
    italic: u32,
    strike: u32,
    link: Option<String>,
}

impl Builder<'_> {
    fn push_block(&mut self, block: Block) {
        match self.frames.last_mut() {
            Some(Frame::Blocks(b) | Frame::Quote(b) | Frame::Item(b)) => b.push(block),
            // Blocks never sit directly in a list or table; tolerate it anyway.
            Some(Frame::List(_, items)) => items.push(vec![block]),
            Some(Frame::Table { .. }) | None => {}
        }
    }

    fn close_inline(&mut self) {
        let Some((kind, inlines)) = self.open.take() else {
            return;
        };
        match kind {
            Open::Paragraph if inlines.is_empty() => {}
            Open::Paragraph => self.push_block(Block::Paragraph(inlines)),
            Open::Heading(level) => self.push_block(Block::Heading(level, inlines)),
            Open::Cell => {
                if let Some(Frame::Table { row, .. }) = self.frames.last_mut() {
                    row.push(inlines);
                }
            }
        }
    }

    fn span(&self, code: bool) -> Span {
        Span {
            bold: self.bold > 0,
            italic: self.italic > 0,
            strike: self.strike > 0,
            code,
            link: self.link.clone(),
        }
    }

    fn text(&mut self, text: &str, code: bool) {
        if let Some(buf) = &mut self.code {
            buf.push_str(text);
            return;
        }
        // Tight list items carry text with no paragraph around it.
        if self.open.is_none() {
            self.open = Some((Open::Paragraph, Vec::new()));
        }
        let span = self.span(code);
        let slots = self.slots;
        let inlines = &mut self.open.as_mut().unwrap().1;
        let push = |inlines: &mut Vec<Inline>, piece: &str| {
            if piece.is_empty() {
                return;
            }
            if let Some(Inline::Text(prev, s)) = inlines.last_mut()
                && *s == span
            {
                prev.push_str(piece);
                return;
            }
            inlines.push(Inline::Text(piece.to_owned(), span.clone()));
        };
        let mut rest = text;
        while let Some(at) = rest.find("MATH") {
            let digits = rest[at + 4..]
                .bytes()
                .take_while(u8::is_ascii_digit)
                .count();
            let slot = rest[at + 4..at + 4 + digits]
                .parse::<usize>()
                .ok()
                .and_then(|n| slots.get(n));
            match slot {
                Some((tex, display)) if !code => {
                    // The stash padded the token with a space each side.
                    let before = &rest[..at];
                    push(inlines, before.strip_suffix(' ').unwrap_or(before));
                    inlines.push(Inline::Math(tex.clone(), *display));
                    rest = &rest[at + 4 + digits..];
                    rest = rest.strip_prefix(' ').unwrap_or(rest);
                }
                _ => {
                    push(inlines, &rest[..at + 4]);
                    rest = &rest[at + 4..];
                }
            }
        }
        push(inlines, rest);
    }
}

/// Parse markdown with `$inline$` and `$$display$$` TeX.
pub fn parse(source: &str) -> Vec<Block> {
    let (text, slots) = stash_math(source);
    let mut b = Builder {
        slots: &slots,
        frames: vec![Frame::Blocks(Vec::new())],
        open: None,
        code: None,
        bold: 0,
        italic: 0,
        strike: 0,
        link: None,
    };
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    for event in Parser::new_ext(&text, options) {
        match event {
            Event::Start(Tag::Paragraph) => {
                b.close_inline();
                b.open = Some((Open::Paragraph, Vec::new()));
            }
            Event::Start(Tag::Heading { level, .. }) => {
                b.close_inline();
                let level = match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    _ => 4,
                };
                b.open = Some((Open::Heading(level), Vec::new()));
            }
            Event::End(TagEnd::Paragraph | TagEnd::Heading(_)) => b.close_inline(),
            Event::Start(Tag::CodeBlock(_)) => {
                b.close_inline();
                b.code = Some(String::new());
            }
            Event::End(TagEnd::CodeBlock) => {
                let code = b.code.take().unwrap_or_default();
                // Restore any `$` the stash took out of the code.
                let code = restore_math(&code, &slots);
                b.push_block(Block::Code(code.trim_end_matches('\n').to_owned()));
            }
            Event::Start(Tag::BlockQuote(_)) => {
                b.close_inline();
                b.frames.push(Frame::Quote(Vec::new()));
            }
            Event::End(TagEnd::BlockQuote(_)) => {
                b.close_inline();
                if let Some(Frame::Quote(blocks)) = b.frames.pop() {
                    b.push_block(Block::Quote(blocks));
                }
            }
            Event::Start(Tag::List(start)) => {
                b.close_inline();
                b.frames.push(Frame::List(start, Vec::new()));
            }
            Event::End(TagEnd::List(_)) => {
                b.close_inline();
                if let Some(Frame::List(start, items)) = b.frames.pop() {
                    b.push_block(Block::List { start, items });
                }
            }
            Event::Start(Tag::Item) => {
                b.close_inline();
                b.frames.push(Frame::Item(Vec::new()));
            }
            Event::End(TagEnd::Item) => {
                b.close_inline();
                if let Some(Frame::Item(blocks)) = b.frames.pop()
                    && let Some(Frame::List(_, items)) = b.frames.last_mut()
                {
                    items.push(blocks);
                }
            }
            Event::Start(Tag::Table(_)) => {
                b.close_inline();
                b.frames.push(Frame::Table {
                    head: vec![],
                    rows: vec![],
                    row: vec![],
                });
            }
            Event::Start(Tag::TableCell) => b.open = Some((Open::Cell, Vec::new())),
            Event::End(TagEnd::TableCell) => {
                if b.open.is_none() {
                    b.open = Some((Open::Cell, Vec::new()));
                }
                b.close_inline();
            }
            Event::End(TagEnd::TableHead) => {
                if let Some(Frame::Table { head, row, .. }) = b.frames.last_mut() {
                    *head = std::mem::take(row);
                }
            }
            Event::End(TagEnd::TableRow) => {
                if let Some(Frame::Table { rows, row, .. }) = b.frames.last_mut() {
                    rows.push(std::mem::take(row));
                }
            }
            Event::End(TagEnd::Table) => {
                if let Some(Frame::Table { head, rows, .. }) = b.frames.pop() {
                    b.push_block(Block::Table { head, rows });
                }
            }
            Event::Start(Tag::Emphasis) => b.italic += 1,
            Event::End(TagEnd::Emphasis) => b.italic = b.italic.saturating_sub(1),
            Event::Start(Tag::Strong) => b.bold += 1,
            Event::End(TagEnd::Strong) => b.bold = b.bold.saturating_sub(1),
            Event::Start(Tag::Strikethrough) => b.strike += 1,
            Event::End(TagEnd::Strikethrough) => b.strike = b.strike.saturating_sub(1),
            Event::Start(Tag::Link { dest_url, .. }) => b.link = Some(dest_url.into_string()),
            Event::End(TagEnd::Link) => b.link = None,
            Event::Text(t) => b.text(&t, false),
            Event::Code(t) => {
                let t = restore_math(&t, &slots);
                b.text(&t, true)
            }
            Event::Html(t) | Event::InlineHtml(t) => b.text(&t, false),
            Event::SoftBreak => b.text(" ", false),
            Event::HardBreak => b.text("\n", false),
            Event::TaskListMarker(done) => b.text(if done { "☑ " } else { "☐ " }, false),
            Event::Rule => {
                b.close_inline();
                b.push_block(Block::Rule);
            }
            _ => {}
        }
    }
    b.close_inline();
    match b.frames.into_iter().next() {
        Some(Frame::Blocks(blocks)) => blocks,
        _ => vec![],
    }
}

/// Code is literal: put back any formula the stash lifted out of it.
fn restore_math(text: &str, slots: &[(String, bool)]) -> String {
    if !text.contains("MATH") {
        return text.to_owned();
    }
    let mut out = text.to_owned();
    for (n, (tex, display)) in slots.iter().enumerate().rev() {
        let fence = if *display { "$$" } else { "$" };
        out = out.replace(&format!(" MATH{n} "), &format!("{fence}{tex}{fence}"));
    }
    out
}

/* ------------------------------------------------------------------ */
/* Layout (`.article` in app.css)                                     */
/* ------------------------------------------------------------------ */

/// `.article pre` paints a fixed dark slab in both themes.
const PRE_BG: camp_theme::Rgba = camp_theme::Rgba::rgb(0x1d1b16);
const PRE_INK: camp_theme::Rgba = camp_theme::Rgba::rgb(0xf5f4ef);
const BODY_SIZE: f32 = 15.5;

/// Vertical margins `(top, bottom)` per block, collapsed between neighbours
/// the way CSS collapses sibling margins.
fn margins(block: &Block, compact: bool) -> (f32, f32) {
    if compact && let Block::Heading(level, _) = block {
        return match level {
            1 => (22.0, 10.0),
            2 => (20.0, 8.0),
            3 => (16.0, 6.0),
            _ => (14.0, 5.0),
        };
    }
    match block {
        Block::Heading(1, _) => (0.0, 18.0),
        Block::Heading(2, _) => (26.0, 10.0),
        Block::Heading(3, _) => (22.0, 8.0),
        Block::Heading(..) => (18.0, 6.0),
        Block::Rule => (22.0, 22.0),
        // A paragraph that is only display maths: the .katex-display 1em
        // margin collapses through the paragraph's own.
        Block::Paragraph(i) if matches!(i.as_slice(), [Inline::Math(_, true)]) => {
            (BODY_SIZE, 16.0)
        }
        _ => (0.0, 16.0),
    }
}

pub fn markdown(source: &str) -> Div {
    let blocks = parse(source);
    let mut ids = 0usize;
    let seed = seed(source);
    blocks_column(&blocks, ARTICLE, seed, &mut ids)
        .text_color(style::color(color::INK))
        // `.article, .chat__bubble { min-width: 0 }`
        .min_w_0()
}

/// `.article.article--compact`: markdown in a chat bubble.
pub fn markdown_compact(source: &str) -> Div {
    let blocks = parse(source);
    let mut ids = 0usize;
    let seed = seed(source);
    let ink = Ink {
        compact: true,
        ..ARTICLE
    };
    blocks_column(&blocks, ink, seed, &mut ids)
        .text_color(style::color(color::INK))
        .min_w_0()
}

/// Inline markdown (`code`, **bold**, links, $maths$) outside an `.article`:
/// one flowing paragraph in `text` colour at the parent's font size. Code is
/// only set in mono, as a browser does for a bare `<code>`.
pub fn inline(source: &str, text: camp_theme::Rgba) -> Div {
    let ink = Ink {
        text,
        code_chip: false,
        compact: false,
        heading: false,
    };
    let mut ids = 0usize;
    let seed = seed(source);
    let inlines: Vec<Inline> = parse(source)
        .into_iter()
        .flat_map(|b| match b {
            Block::Paragraph(i) | Block::Heading(_, i) => i,
            _ => vec![],
        })
        .collect();
    paragraph(&inlines, ink, seed, &mut ids).text_color(style::color(text))
}

fn seed(source: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    source.hash(&mut h);
    h.finish()
}

/// Text a reader would see, as `textContent` gives it.
fn plain_text(block: &Block) -> String {
    let inlines = |i: &[Inline]| {
        i.iter()
            .map(|x| match x {
                Inline::Text(t, _) => t.as_str(),
                Inline::Math(t, _) => t.as_str(),
            })
            .collect::<String>()
    };
    match block {
        Block::Paragraph(i) | Block::Heading(_, i) => inlines(i),
        Block::Code(c) => c.clone(),
        Block::Quote(b) => b.iter().map(plain_text).collect::<Vec<_>>().join(" "),
        Block::List { items, .. } => items
            .iter()
            .flat_map(|item| item.iter().map(plain_text))
            .collect::<Vec<_>>()
            .join(" "),
        Block::Table { .. } | Block::Rule => String::new(),
    }
}

/// [`markdown`], with each top-level paragraph and blockquote handed to
/// `decorate` with its plain text, so a caller can mark and link it (the
/// lesson notes' source provenance).
pub fn markdown_with(
    source: &str,
    decorate: impl Fn(usize, &str, gpui::AnyElement) -> gpui::AnyElement,
) -> Div {
    let blocks = parse(source);
    let mut ids = 0usize;
    let seed = seed(source);
    let mut column = div().flex().flex_col().w_full();
    let mut previous_bottom: Option<f32> = None;
    for (i, block) in blocks.iter().enumerate() {
        let (top, bottom) = margins(block, false);
        let gap = previous_bottom.map_or(0.0, |b| b.max(top));
        let mut el = render_block(block, ARTICLE, seed, &mut ids);
        if matches!(block, Block::Paragraph(_) | Block::Quote(_)) {
            el = decorate(i, &plain_text(block), el);
        }
        column = column.child(div().w_full().mt(css(gap)).child(el));
        previous_bottom = Some(bottom);
    }
    column.text_color(style::color(color::INK)).min_w_0()
}

fn blocks_column(blocks: &[Block], ink: Ink, seed: u64, ids: &mut usize) -> Div {
    let mut column = div().flex().flex_col().w_full();
    let mut previous_bottom: Option<f32> = None;
    for block in blocks {
        let (top, bottom) = margins(block, ink.compact);
        // `> :first-child { margin-top: 0 }`, then sibling collapse.
        let gap = previous_bottom.map_or(0.0, |b| b.max(top));
        let el = render_block(block, ink, seed, ids);
        column = column.child(div().w_full().mt(css(gap)).child(el));
        previous_bottom = Some(bottom);
    }
    column
}

fn render_block(block: &Block, ink: Ink, seed: u64, ids: &mut usize) -> AnyElement {
    match block {
        Block::Paragraph(inlines) => paragraph(inlines, ink, seed, ids)
            .text_size(css(if ink.compact { 14.0 } else { BODY_SIZE }))
            .line_height(relative(if ink.compact { 1.65 } else { 1.75 }))
            .into_any_element(),
        Block::Heading(level, inlines) => {
            let size = match (level, ink.compact) {
                (1, false) => 28.0,
                (2, false) => 21.0,
                (3, false) => 17.0,
                (_, false) => 15.0,
                (1, true) => 19.0,
                (2, true) => 17.0,
                (3, true) => 15.0,
                (_, true) => 14.0,
            };
            paragraph(inlines, Ink { heading: true, ..ink }, seed, ids)
                .font_family(font::DISPLAY)
                .font_weight(W600)
                .text_size(css(size))
                .line_height(relative(1.18))
                .into_any_element()
        }
        Block::Code(code) => {
            *ids += 1;
            div()
                .id(("md-pre", (seed as usize).wrapping_add(*ids)))
                .w_full()
                .overflow_x_scroll()
                .bg(style::color(PRE_BG))
                .text_color(style::color(PRE_INK))
                .rounded(style::len(radius::SM))
                .px(css(17.0))
                .py(css(15.0))
                .child(
                    div()
                        .font_family(font::MONO)
                        .text_size(css(13.0))
                        .line_height(relative(1.55))
                        .whitespace_nowrap()
                        .flex()
                        .flex_col()
                        .children(code.lines().map(|l| div().child(l.to_owned()))),
                )
                .into_any_element()
        }
        Block::Quote(blocks) => div()
            .border_l(crate::style::bw(3.0))
            .border_color(style::color(color::BORDER_SOFT))
            .pl(css(14.0))
            .py(css(2.0))
            .text_color(style::color(color::INK_SOFT))
            .child(blocks_column(
                blocks,
                Ink {
                    text: color::INK_SOFT,
                    ..ink
                },
                seed,
                ids,
            ))
            .into_any_element(),
        Block::List { start, items } => {
            let mut list = div().flex().flex_col().gap(css(6.0));
            for (n, item) in items.iter().enumerate() {
                let marker = match start {
                    Some(s) => format!("{}.", s + n as u64),
                    None => "•".to_owned(),
                };
                list = list.child(
                    div()
                        .flex()
                        .text_size(css(if ink.compact { 14.0 } else { BODY_SIZE }))
                        .line_height(relative(if ink.compact { 1.65 } else { 1.75 }))
                        .child(
                            div()
                                .w(css(22.0))
                                .flex_none()
                                .flex()
                                .justify_end()
                                .pr(css(6.0))
                                .child(marker),
                        )
                        .child(div().flex_1().min_w_0().child(blocks_column(item, ink, seed, ids))),
                );
            }
            list.into_any_element()
        }
        Block::Table { head, rows } => {
            let cell = |inlines: &Vec<Inline>, header: bool, ids: &mut usize| {
                let mut c = div()
                    .flex_1()
                    .min_w(css(60.0))
                    .border(crate::style::bw(1.5))
                    .border_color(style::color(color::BORDER_SOFT))
                    .px(css(10.0))
                    .py(css(7.0))
                    .child(paragraph(inlines, ink, seed, ids));
                if header {
                    c = c.font_weight(W600).bg(style::color(color::LOCKED));
                }
                c
            };
            let mut table = div().flex().flex_col().text_size(css(14.0));
            if !head.is_empty() {
                table = table.child(div().flex().children(head.iter().map(|c| cell(c, true, ids))));
            }
            for row in rows {
                table = table.child(div().flex().children(row.iter().map(|c| cell(c, false, ids))));
            }
            *ids += 1;
            div()
                .id(("md-table", (seed as usize).wrapping_add(*ids)))
                .w_full()
                .overflow_x_scroll()
                .child(table)
                .into_any_element()
        }
        Block::Rule => div()
            .w_full()
            .border_t(crate::style::bw(1.5))
            .border_color(style::color(color::BORDER_SOFT))
            .into_any_element(),
    }
}

/// Text colour and whether inline code gets `.article`'s tinted chip.
#[derive(Clone, Copy)]
struct Ink {
    text: camp_theme::Rgba,
    code_chip: bool,
    /// `.article--compact`: chat bubbles' smaller type.
    compact: bool,
    /// Heading text: display face at 600, which every run must carry
    /// because runs name their own font.
    heading: bool,
}

const ARTICLE: Ink = Ink {
    text: color::INK,
    code_chip: true,
    compact: false,
    heading: false,
};

fn run(len: usize, span: &Span, ink: Ink) -> TextRun {
    let family = match (span.code, ink.heading) {
        (true, _) => font::MONO,
        (false, true) => font::DISPLAY,
        (false, false) => font::BODY,
    };
    let mut f = gpui::font(family);
    f.weight = match (span.bold, ink.heading) {
        (true, true) => FontWeight::BOLD,
        (false, true) | (true, false) => W600,
        (false, false) => FontWeight::NORMAL,
    };
    f.style = if span.italic { FontStyle::Italic } else { FontStyle::Normal };
    TextRun {
        len,
        font: f,
        color: style::color(if span.link.is_some() {
            color::ACCENT_TEXT
        } else {
            ink.text
        }),
        background_color: (span.code && ink.code_chip).then(|| style::color(color::LOCKED)),
        underline: span.link.as_ref().map(|_| UnderlineStyle {
            thickness: css(1.0),
            color: Some(style::color(color::ACCENT)),
            wavy: false,
        }),
        strikethrough: span.strike.then(|| StrikethroughStyle {
            thickness: css(1.0),
            color: None,
        }),
    }
}

/// One stretch of styled text as a single wrapping element. Links are
/// clickable ranges; only http(s) URLs open.
fn styled(pieces: &[(&str, &Span)], ink: Ink, seed: u64, ids: &mut usize) -> AnyElement {
    let mut text = String::new();
    let mut runs = Vec::new();
    let mut links: Vec<(std::ops::Range<usize>, String)> = Vec::new();
    for (piece, span) in pieces {
        let start = text.len();
        text.push_str(piece);
        runs.push(run(piece.len(), span, ink));
        if let Some(url) = &span.link
            && (url.starts_with("https://") || url.starts_with("http://"))
        {
            links.push((start..text.len(), url.clone()));
        }
    }
    let styled = StyledText::new(SharedString::from(text)).with_runs(runs);
    if links.is_empty() {
        return styled.into_any_element();
    }
    *ids += 1;
    let (ranges, urls): (Vec<_>, Vec<_>) = links.into_iter().unzip();
    InteractiveText::new(("md-link", (seed as usize).wrapping_add(*ids)), styled)
        .on_click(ranges, move |i, _, cx| cx.open_url(&urls[i]))
        .into_any_element()
}

fn paragraph(inlines: &[Inline], ink: Ink, seed: u64, ids: &mut usize) -> Div {
    let has_math = inlines.iter().any(|i| matches!(i, Inline::Math(..)));
    if !has_math {
        let pieces: Vec<_> = inlines
            .iter()
            .filter_map(|i| match i {
                Inline::Text(t, s) => Some((t.as_str(), s)),
                Inline::Math(..) => None,
            })
            .collect();
        return div().child(styled(&pieces, ink, seed, ids));
    }
    // Formulas are images, so text around them is laid out word by word in a
    // wrapping row; each word keeps its trailing space.
    let mut row = div().flex().flex_wrap().items_center();
    for inline in inlines {
        match inline {
            Inline::Text(t, s) => {
                for word in t.split_inclusive(' ') {
                    row = row.child(styled(&[(word, s)], ink, seed, ids));
                }
            }
            Inline::Math(tex, false) => row = row.child(crate::math::math(tex, false)),
            Inline::Math(tex, true) => {
                row = row.child(
                    div()
                        .w_full()
                        .flex()
                        .justify_center()
                        .py(css(2.0))
                        .child(crate::math::math(tex, true)),
                )
            }
        }
    }
    row
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(t: &str) -> Inline {
        Inline::Text(t.into(), Span::default())
    }

    #[test]
    fn inline_math_stays_in_its_paragraph() {
        assert_eq!(
            parse("The value $x_1$ grows."),
            [Block::Paragraph(vec![
                text("The value "),
                Inline::Math("x_1".into(), false),
                text(" grows."),
            ])]
        );
    }

    #[test]
    fn display_math_and_escaped_dollars() {
        assert_eq!(
            parse("$$\\frac{1}{2}$$"),
            [Block::Paragraph(vec![Inline::Math("\\frac{1}{2}".into(), true)])]
        );
        // Escaped dollars are not maths; markdown then unescapes them.
        assert_eq!(parse("costs \\$5 or \\$6"), [Block::Paragraph(vec![text("costs $5 or $6")])]);
    }

    #[test]
    fn emphasis_and_links_keep_their_styling() {
        let blocks = parse("A **bold** [link](https://x.org) and `code`.");
        let Block::Paragraph(inlines) = &blocks[0] else { panic!() };
        assert!(inlines.contains(&Inline::Text(
            "bold".into(),
            Span { bold: true, ..Default::default() }
        )));
        assert!(inlines.contains(&Inline::Text(
            "link".into(),
            Span { link: Some("https://x.org".into()), ..Default::default() }
        )));
        assert!(inlines.contains(&Inline::Text(
            "code".into(),
            Span { code: true, ..Default::default() }
        )));
    }

    #[test]
    fn lists_quotes_tables_and_code() {
        let blocks = parse(
            "1. one\n2. two\n\n> quoted\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```\nlet x = $y$;\n```",
        );
        assert!(matches!(&blocks[0], Block::List { start: Some(1), items } if items.len() == 2));
        assert!(matches!(&blocks[1], Block::Quote(q) if q.len() == 1));
        assert!(matches!(&blocks[2], Block::Table { head, rows } if head.len() == 2 && rows.len() == 1));
        assert_eq!(blocks[3], Block::Code("let x = $y$;".into()));
    }
}
