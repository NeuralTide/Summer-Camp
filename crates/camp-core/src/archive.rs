//! Source archiving: keeping the material a course was written from, so a claim
//! can be opened and checked rather than merely linked.
//!
//! A citation you cannot open is a citation you cannot check, and a model asked
//! after the fact where a sentence came from will invent an answer that looks
//! right. So the flow is inverted: the source text is captured up front, and a
//! citation is only accepted if its quote can actually be found in it. Locating
//! is done here, mechanically — never by asking the model where it got something.
//!
//! Archiving rather than linking also works offline, survives the page changing
//! underneath the course, and renders in our own viewer.
//!
//! # Offsets
//!
//! Every offset in this module ([`QuoteLocation`], [`BlockProvenance`],
//! [`Passage`]) is a **UTF-8 byte offset** into the Rust `String` it refers to,
//! so `&text[loc.start..loc.end]` is the located span. The TS app reported
//! UTF-16 code-unit offsets; use [`utf16_offset`] / [`QuoteLocation::to_utf16`]
//! when handing offsets to a JS consumer.
//!
//! # Regex semantics
//!
//! The TS code uses JS regexes. `\s` there is ECMAScript whitespace, which is
//! not Rust's `\s` (JS includes U+FEFF, excludes U+0085), so [`JS_WS`] spells it
//! out; `\d` and `\b` are ASCII in JS and are written as ASCII here too.

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

/// One archived document. `ok: false` records a source we could not capture.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchivedSource {
    pub id: String,
    pub url: String,
    pub title: String,
    pub fetched_at: String,
    /// Readable text, whitespace-normalised. Empty when `ok` is false.
    pub text: String,
    /// The page's own HTML, scripts stripped, so the viewer can show the
    /// document rather than a transcript of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub html: Option<String>,
    pub ok: bool,
    /// Learner-facing reason the archive is missing, e.g. a site that blocks bots.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
    /// Stable passage ids over `text`, so claims can cite a passage instead of
    /// repeating it. Optional: the TS app neither writes nor needs it, and an
    /// archive without it is split on demand by [`passages`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passages: Option<Vec<Passage>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CitationKind {
    Verbatim,
    Paraphrase,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct QuoteLocation {
    /// Byte offsets into `ArchivedSource::text`, for the viewer's highlight.
    pub start: usize,
    pub end: usize,
    pub kind: CitationKind,
    /// 1 for an exact hit; the token-overlap fraction for a fuzzy one.
    pub score: f64,
}

impl QuoteLocation {
    /// The same location with UTF-16 code-unit offsets, as the TS app reported them.
    pub fn to_utf16(&self, text: &str) -> QuoteLocation {
        QuoteLocation {
            start: utf16_offset(text, self.start),
            end: utf16_offset(text, self.end),
            ..*self
        }
    }
}

/// Convert a byte offset in `text` to a UTF-16 code-unit offset (JS string index).
pub fn utf16_offset(text: &str, byte: usize) -> usize {
    let byte = byte.min(text.len());
    let mut b = byte;
    while !text.is_char_boundary(b) {
        b -= 1;
    }
    text[..b].encode_utf16().count()
}

/// JS string `.length`.
fn js_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// ECMAScript `\s` as a regex character class body.
pub const JS_WS: &str = r"\t\n\x0B\x0C\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}";

/// ECMAScript `\s` for one character.
pub fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0B}' | '\u{0C}' | '\r' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202F}'
                | '\u{205F}'
                | '\u{3000}'
                | '\u{FEFF}'
    )
}

/// JS `String.prototype.trim`.
pub fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

fn re(pattern: &str) -> Regex {
    // `[\s\S]` is "any character"; other `\s` become the JS class (nested
    // classes are fine inside `[...]` in the regex crate).
    let pattern = pattern
        .replace(r"[\s\S]", "(?s:.)")
        .replace(r"\s", &format!("[{JS_WS}]"));
    Regex::new(&pattern).unwrap_or_else(|e| panic!("bad regex {pattern}: {e}"))
}

macro_rules! regex {
    ($name:ident, $pat:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| re($pat));
    };
}

/* ------------------------------------------------------------------ */
/* Extraction                                                          */
/* ------------------------------------------------------------------ */

// Blocks whose contents are never prose. JS used a `\1` backreference for the
// closing tag; the alternation below is equivalent because the tag name at the
// match position decides which branch can match.
static DROP_ELEMENTS: LazyLock<Regex> = LazyLock::new(|| {
    let branches = [
        "script", "style", "noscript", "svg", "head", "nav", "footer", "form",
    ]
    .map(|t| format!(r"{t}(?-u:\b)[^>]*>[\s\S]*?</{t}>"))
    .join("|");
    re(&format!("(?i)<(?:{branches})"))
});
regex!(COMMENT, r"<!--[\s\S]*?-->");
regex!(WS_RUN, r"\s+");
// Elements that imply a line break once their tags are gone.
regex!(
    BLOCK_ELEMENTS,
    r"(?i)</?(p|div|section|article|h[1-6]|li|tr|br|blockquote|pre)(?-u:\b)[^>]*>"
);
regex!(ANY_TAG, r"<[^>]+>");
regex!(ENTITY, r"(?i)&(#x?[0-9a-f]+|[a-z]+);");
static SPACE_NOT_NL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!("[{}]+", JS_WS.replace(r"\n", ""))).expect("regex"));
regex!(NL_PAD, r" ?\n ?");
regex!(NL_MANY, r"\n{3,}");

fn named_entity(name: &str) -> Option<&'static str> {
    Some(match name {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => " ",
        "mdash" => "—",
        "ndash" => "–",
        "hellip" => "…",
        "rsquo" => "’",
        "lsquo" => "‘",
        "ldquo" => "“",
        "rdquo" => "”",
        _ => return None,
    })
}

/// JS `parseInt(s, radix)`: the longest valid prefix, or None.
fn parse_int_prefix(s: &str, radix: u32) -> Option<u32> {
    let digits: String = s.chars().take_while(|c| c.is_digit(radix)).collect();
    if digits.is_empty() {
        return None;
    }
    Some(u64::from_str_radix(&digits, radix).map_or(u32::MAX, |n| n.min(u32::MAX as u64) as u32))
}

fn decode_entity(whole: &str, body: &str) -> String {
    if let Some(num) = body.strip_prefix('#') {
        let code = match num.strip_prefix(['x', 'X']) {
            Some(hex) => parse_int_prefix(hex, 16),
            None => parse_int_prefix(num, 10),
        };
        // JS would throw on an out-of-range code point; keeping the entity is kinder.
        return code
            .and_then(char::from_u32)
            .map_or_else(|| whole.to_string(), String::from);
    }
    named_entity(&body.to_lowercase()).map_or_else(|| whole.to_string(), str::to_string)
}

fn decode_entities(input: &str) -> String {
    ENTITY
        .replace_all(input, |c: &regex::Captures| decode_entity(&c[0], &c[1]))
        .into_owned()
}

/// Readable text from an HTML page.
///
/// Deliberately a stripper rather than a readability heuristic. Something like
/// Readability guesses at the "main" element and is wrong often enough to drop
/// the paragraph a lesson happens to cite — and a citation that cannot be located
/// is rejected, so a false negative here costs a real source. Keeping the
/// navigation chrome is untidy in the viewer and harmless to the search.
pub fn extract_text(html: &str) -> String {
    let text = DROP_ELEMENTS.replace_all(html, " ");
    let text = COMMENT.replace_all(&text, " ");
    // Flatten the source's own line breaks *before* block elements introduce any.
    // A newline inside a <p> is formatting, not a line break in the document;
    // keeping it would split a quoted span so its offsets no longer select it.
    let text = WS_RUN.replace_all(&text, " ");
    let text = BLOCK_ELEMENTS.replace_all(&text, "\n");
    let text = ANY_TAG.replace_all(&text, " ");
    let text = decode_entities(&text);
    // Tidy, without eating the paragraph breaks just inserted.
    let text = SPACE_NOT_NL.replace_all(&text, " ");
    let text = NL_PAD.replace_all(&text, "\n");
    let text = NL_MANY.replace_all(&text, "\n\n");
    js_trim(&text).to_string()
}

/* ------------------------------------------------------------------ */
/* Locating quotes                                                     */
/* ------------------------------------------------------------------ */

fn fold_quotes(c: char) -> char {
    match c {
        '’' | '‘' => '\'',
        '“' | '”' => '"',
        _ => c,
    }
}

/// Comparison form: case, curly quotes and whitespace flattened.
pub fn canonical(input: &str) -> String {
    let lower: String = input.to_lowercase().chars().map(fold_quotes).collect();
    js_trim(&WS_RUN.replace_all(&lower, " ")).to_string()
}

const STOP: &[&str] = &[
    "the", "a", "an", "of", "to", "in", "is", "are", "and", "or", "that", "this", "it", "as", "by",
    "for", "with", "on", "at", "be", "can", "will", "its", "from", "when", "which", "you", "we",
    "they",
];

fn significant_tokens(input: &str) -> Vec<String> {
    canonical(input)
        .split(|c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit()))
        .filter(|w| w.len() > 2 && !STOP.contains(w))
        .map(str::to_string)
        .collect()
}

/// A canonical copy of `text` plus, for every byte of it, the byte span in the
/// original it came from.
struct Flat {
    flat: String,
    spans: Vec<(usize, usize)>,
}

impl Flat {
    fn new() -> Self {
        Self {
            flat: String::new(),
            spans: Vec::new(),
        }
    }
    fn push(&mut self, c: char, span: (usize, usize)) {
        self.flat.push(c);
        for _ in 0..c.len_utf8() {
            self.spans.push(span);
        }
    }
    fn find(&self, needle: &str) -> Option<(usize, usize)> {
        let at = self.flat.find(needle)?;
        Some((self.spans[at].0, self.spans[at + needle.len() - 1].1))
    }
}

/// Where a quoted passage sits in an archived document, or None if it is not
/// there at all.
///
/// A None is the whole point: it is what lets a citation be *rejected at write
/// time* rather than shown to a reader as questionable. The model supplies the
/// quote; this decides whether it exists.
///
/// Exact matching runs against a canonicalised copy, so a quote that differs
/// only in smart quotes or line wrapping still counts as verbatim — those are
/// artefacts of copying text out of a page, not paraphrase. Offsets are mapped
/// back to the original string so the viewer highlights the real span.
pub fn locate_quote(text: &str, quote: &str, min_score: Option<f64>) -> Option<QuoteLocation> {
    let min_score = min_score.unwrap_or(0.6);
    let needle = canonical(quote);
    if js_len(&needle) < 12 {
        return None;
    }

    let mut flat = Flat::new();
    let mut pending_space = false;
    for (i, ch) in text.char_indices() {
        if is_js_space(ch) {
            pending_space = !flat.flat.is_empty();
            continue;
        }
        if pending_space {
            flat.push(' ', (i, i));
            pending_space = false;
        }
        let span = (i, i + ch.len_utf8());
        for lc in ch.to_lowercase() {
            flat.push(fold_quotes(lc), span);
        }
    }

    if let Some((start, end)) = flat.find(&needle) {
        return Some(QuoteLocation {
            start,
            end,
            kind: CitationKind::Verbatim,
            score: 1.0,
        });
    }

    // No exact hit: find the window with the most overlap with the quote's
    // significant words. A paraphrase still reuses the terms of art it is
    // paraphrasing, which is what makes this findable at all.
    let wanted: std::collections::HashSet<String> = significant_tokens(quote).into_iter().collect();
    if wanted.is_empty() {
        return None;
    }
    let words = ascii_words(text);
    if words.is_empty() {
        return None;
    }

    let window = (wanted.len() * 3).max(24);
    let mut best: Option<QuoteLocation> = None;
    let mut counts: std::collections::HashMap<&str, i32> = std::collections::HashMap::new();
    let mut hits = 0usize;

    for end in 0..words.len() {
        let w = words[end].0.as_str();
        if wanted.contains(w) {
            let n = counts.entry(w).or_default();
            *n += 1;
            if *n == 1 {
                hits += 1;
            }
        }
        if end >= window {
            let w = words[end - window].0.as_str();
            if wanted.contains(w) {
                let n = counts.entry(w).or_default();
                *n -= 1;
                if *n == 0 {
                    hits -= 1;
                }
            }
        }
        let score = hits as f64 / wanted.len() as f64;
        if score >= min_score && best.is_none_or(|b| score > b.score) {
            let start_word = &words[end.saturating_sub(window - 1)];
            best = Some(QuoteLocation {
                start: start_word.1,
                end: words[end].2,
                kind: CitationKind::Paraphrase,
                score: (score * 100.0).round() / 100.0,
            });
        }
    }
    best
}

/// `[A-Za-z0-9]+` matches, lowercased, with byte spans.
fn ascii_words(text: &str) -> Vec<(String, usize, usize)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_alphanumeric() {
            let start = i;
            while i < bytes.len() && bytes[i].is_ascii_alphanumeric() {
                i += 1;
            }
            out.push((text[start..i].to_ascii_lowercase(), start, i));
        } else {
            i += 1;
        }
    }
    out
}

/* ------------------------------------------------------------------ */
/* Locating a lesson's prose in the material it was written from       */
/* ------------------------------------------------------------------ */

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BlockProvenance {
    /// Normalised block text — how the viewer looks a block up.
    pub key: String,
    pub source_id: String,
    pub source_title: String,
    pub source_url: String,
    /// Byte offsets into the source's `text`.
    pub start: usize,
    pub end: usize,
    pub kind: CitationKind,
    pub score: f64,
}

regex!(KEY_STRIP, r"[^a-z0-9\s]");

/// The lookup key for a block of lesson prose.
///
/// The engine splits markdown; the renderer walks its own element tree. Those
/// two never agree on markup, so neither can hand the other an index and be
/// trusted — the first `*emphasis*` or footnote shifts everything after it.
/// They do agree on the words, so the words are the key.
pub fn provenance_key(text: &str) -> String {
    let lower = text.to_lowercase();
    let stripped = KEY_STRIP.replace_all(&lower, " ");
    let collapsed = WS_RUN.replace_all(&stripped, " ");
    // Only ASCII survives the strip (plus JS whitespace, now single spaces), so
    // the TS `.slice(0, 200)` on UTF-16 units is a byte slice here.
    js_trim(&collapsed).chars().take(200).collect()
}

regex!(HEADING_LINE, r"^\s*#{1,6}\s");
regex!(LIST_LINE, r"^\s*([-*+]|[0-9]+\.)\s");

/// Split a paragraph-sized chunk further at headings and list markers.
///
/// Blank lines alone are the wrong unit. A markdown list is one chunk by that
/// measure but renders as one element per item, so keying the whole list
/// produces a key no element will ever carry. Continuation lines stay with the
/// item they belong to.
fn segments(chunk: &str) -> Vec<String> {
    let mut out: Vec<Vec<&str>> = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    for line in chunk.split('\n') {
        let heading = HEADING_LINE.is_match(line);
        // A heading closes on its own line; a list item stays open for the
        // lines that continue it.
        if (heading || LIST_LINE.is_match(line)) && !current.is_empty() {
            out.push(std::mem::take(&mut current));
        }
        current.push(line);
        if heading {
            out.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out.into_iter().map(|lines| lines.join("\n")).collect()
}

regex!(CODE_FENCE, r"```[\s\S]*?```");
regex!(PARA_SPLIT, r"\n\s*\n");
regex!(MD_LEAD, r"(?m)^\s*[#>\-*+]+\s*");
regex!(MD_NUM, r"(?m)^\s*[0-9]+\.\s*");
regex!(MD_LINK, r"!?\[([^\]]*)\]\([^)]*\)");
regex!(MD_EMPH, r"[*_`~]");
regex!(MATH_DISPLAY, r"\$\$[\s\S]*?\$\$");
regex!(MATH_INLINE, r"\$[^$]*\$");

/// Prose blocks of a markdown document, with the syntax taken back off.
pub fn prose_blocks(markdown: &str) -> Vec<String> {
    // Fenced code is not prose and must not be matched against a source.
    let without_code = CODE_FENCE.replace_all(markdown, "\n\n");
    PARA_SPLIT
        .split(&without_code)
        .flat_map(segments)
        .map(|block| {
            let b = MD_LEAD.replace_all(&block, "");
            let b = MD_NUM.replace_all(&b, "");
            let b = MD_LINK.replace_all(&b, "$1");
            let b = MD_EMPH.replace_all(&b, "");
            // Display math before inline, or `$$…$$` is eaten as two empty inline
            // spans and its body survives as prose. A rendered equation matches no
            // source text, so a block of it that slipped through would be counted
            // as traceable and then mark nothing.
            let b = MATH_DISPLAY.replace_all(&b, " ");
            let b = MATH_INLINE.replace_all(&b, " ");
            let b = WS_RUN.replace_all(&b, " ");
            js_trim(&b).to_string()
        })
        .filter(|b| !b.is_empty())
        .collect()
}

/// Where each block of a lesson's notes can be found in the course's sources.
///
/// Run when the lesson is opened rather than when it is written, which makes it
/// retroactive: a course generated before any of this existed gets provenance
/// the moment its sources are archived, with no re-authoring and no model
/// involved. A block the author genuinely wrote themselves finds nothing and is
/// simply not marked — the honest outcome.
///
/// Blocks are attributed to their best-scoring source, so a claim that appears
/// in three of them lands on the one that matches most closely.
pub fn locate_prose(markdown: &str, archives: &[ArchivedSource]) -> Vec<BlockProvenance> {
    let usable: Vec<&ArchivedSource> = archives
        .iter()
        .filter(|a| a.ok && !a.text.is_empty())
        .collect();
    if usable.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for block in prose_blocks(markdown) {
        if js_len(&block) < 40 {
            continue; // A sentence fragment matches everything.
        }
        let mut best: Option<BlockProvenance> = None;
        for source in &usable {
            let Some(hit) = locate_quote(&source.text, &block, None) else {
                continue;
            };
            if best.as_ref().is_none_or(|b| hit.score > b.score) {
                best = Some(BlockProvenance {
                    key: provenance_key(&block),
                    source_id: source.id.clone(),
                    source_title: source.title.clone(),
                    source_url: source.url.clone(),
                    start: hit.start,
                    end: hit.end,
                    kind: hit.kind,
                    score: hit.score,
                });
            }
        }
        out.extend(best);
    }
    out
}

/* ------------------------------------------------------------------ */
/* Showing the archived document itself                                */
/* ------------------------------------------------------------------ */

/// Stretches of text in the HTML — i.e. everything that is not markup.
fn text_runs(html: &str) -> Vec<(usize, usize)> {
    let b = html.as_bytes();
    let mut runs = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'<' {
            let end = html[i..].find('<').map_or(html.len(), |n| i + n);
            if end > i {
                runs.push((i, end));
            }
            i = end;
            continue;
        }
        if html[i..].starts_with("<!--") {
            i = html[i..].find("-->").map_or(html.len(), |n| i + n + 3);
            continue;
        }
        let name = tag_name(&html[i..]);
        let tag_end = html[i..].find('>').map_or(html.len(), |n| i + n + 1);
        // Script and style bodies are text to the parser but not to the reader,
        // and a quote must never be "found" inside one.
        if let Some(name @ ("script" | "style")) = name.as_deref() {
            let close =
                Regex::new(&format!(r"(?i)</[{JS_WS}]*{name}(?-u:\b)[^>]*>")).expect("regex");
            i = close
                .find(&html[tag_end..])
                .map_or(html.len(), |m| tag_end + m.end());
            continue;
        }
        i = tag_end;
    }
    runs
}

/// `/^<\s*\/?\s*([a-zA-Z][\w-]*)/`, lowercased.
fn tag_name(s: &str) -> Option<String> {
    let mut chars = s.char_indices().skip(1).peekable();
    let skip_ws = |chars: &mut std::iter::Peekable<_>| {
        while let Some(&(_, c)) = chars.peek() {
            if is_js_space(c) {
                chars.next();
            } else {
                break;
            }
        }
    };
    skip_ws(&mut chars);
    if let Some(&(_, '/')) = chars.peek() {
        chars.next();
    }
    skip_ws(&mut chars);
    let (start, first) = *chars.peek()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    let mut end = start;
    for (i, c) in chars {
        if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
            end = i + 1;
        } else {
            break;
        }
    }
    Some(s[start..end].to_ascii_lowercase())
}

/// `/^&(#x?[0-9a-fA-F]+|[a-zA-Z]+);/` at the start of `s`: the entity's length.
fn entity_at(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    if b.first() != Some(&b'&') {
        return None;
    }
    let mut i = 1;
    if b.get(1) == Some(&b'#') {
        i = 2;
        if b.get(2) == Some(&b'x') {
            i = 3;
        }
        let digits = b[i..].iter().take_while(|c| c.is_ascii_hexdigit()).count();
        // `x` followed by no hex digit backtracks to `x?` matching nothing, and
        // then `x` itself is not a hex digit, so the match fails either way.
        if digits == 0 {
            return None;
        }
        i += digits;
    } else {
        let letters = b[1..]
            .iter()
            .take_while(|c| c.is_ascii_alphabetic())
            .count();
        if letters == 0 {
            return None;
        }
        i += letters;
    }
    (b.get(i) == Some(&b';')).then_some(i + 1)
}

/// Wrap a quoted passage in `<mark>` inside the page's own HTML.
///
/// Offsets into the extracted text cannot be reused here — extraction throws
/// away the markup those offsets would have to index. So the quote is located
/// again against the document's text nodes, and the span is wrapped run by run:
/// a quote that crosses a `<strong>` or a paragraph break becomes several marks
/// rather than one, because a single pair spanning the tags would not nest.
///
/// Returns None when the quote is not in the document, which the caller should
/// treat as "show the page unhighlighted" — the page may have changed since.
///
/// Differs from the TS version in one way: an entity that does not decode
/// (`&shy;`) is several characters of comparison text, and each now carries
/// its own offset entry. The TS code gave them one between them, which shifted
/// every mark after such an entity.
pub fn inject_quote_mark(html: &str, quote: &str) -> Option<String> {
    let needle = canonical(quote);
    if js_len(&needle) < 12 {
        return None;
    }
    let runs = text_runs(html);
    let mut flat = Flat::new();
    let mut pending_space = false;

    fn emit(flat: &mut Flat, pending: &mut bool, s: &str, from: usize, to: usize) {
        if *pending {
            flat.push(' ', (from, from));
            *pending = false;
        }
        for c in s.chars() {
            flat.push(c, (from, to));
        }
    }

    for &(start, end) in &runs {
        let mut i = start;
        while i < end {
            let rest = &html[i..end];
            let ch = rest.chars().next().expect("non-empty");
            if ch == '&'
                && let Some(len) = entity_at(rest)
            {
                // An entity is one character to the reader and several in the
                // file, so it is emitted decoded while its offsets keep the span.
                let decoded = decode_entities(&rest[..len]);
                if decoded.chars().any(is_js_space) {
                    pending_space = !flat.flat.is_empty();
                } else {
                    let c = canonical(&decoded);
                    let text = if c.is_empty() {
                        decoded.to_lowercase()
                    } else {
                        c
                    };
                    emit(&mut flat, &mut pending_space, &text, i, i + len);
                }
                i += len;
                continue;
            }
            if is_js_space(ch) {
                pending_space = !flat.flat.is_empty();
            } else {
                let lowered: String = ch.to_lowercase().map(fold_quotes).collect();
                emit(
                    &mut flat,
                    &mut pending_space,
                    &lowered,
                    i,
                    i + ch.len_utf8(),
                );
            }
            i += ch.len_utf8();
        }
        // A tag boundary separates words even with no whitespace around it.
        pending_space = !flat.flat.is_empty();
    }

    let (from, to) = flat.find(&needle)?;
    let mut out = String::with_capacity(html.len() + 64);
    let mut cursor = 0;
    let mut first = true;
    for &(start, end) in &runs {
        let s = start.max(from);
        let e = end.min(to);
        if s >= e {
            continue;
        }
        out.push_str(&html[cursor..s]);
        out.push_str(if first {
            r#"<mark id="mh-cited" class="mh-cited">"#
        } else {
            r#"<mark class="mh-cited">"#
        });
        out.push_str(&html[s..e]);
        out.push_str("</mark>");
        cursor = e;
        first = false;
    }
    if first {
        return None;
    }
    out.push_str(&html[cursor..]);
    Some(out)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PreparedDocument {
    pub html: String,
    pub highlighted: bool,
}

regex!(SCRIPT_BLOCK, r"(?i)<script(?-u:\b)[^>]*>[\s\S]*?</script>");
regex!(SCRIPT_TAG, r"(?i)<script(?-u:\b)[^>]*/?>");
regex!(ON_DQ, r#"(?i)\son[a-z]+\s*=\s*"[^"]*""#);
regex!(ON_SQ, r#"(?i)\son[a-z]+\s*=\s*'[^']*'"#);
// JS used `(["'])…\2`; split into one pattern per quote style.
regex!(JS_HREF_DQ, r#"(?i)(href|src)\s*=\s*"\s*javascript:[^"']*""#);
regex!(JS_HREF_SQ, r#"(?i)(href|src)\s*=\s*'\s*javascript:[^"']*'"#);
regex!(BASE_TAG, r"(?i)<base(?-u:\b)[^>]*>");
regex!(HEAD_OPEN, r"(?i)<head[^>]*>");

/// The archived page made safe and self-locating: scripts gone, assets pointed
/// back at the origin, and the cited passage marked.
///
/// Scripts are stripped even though a viewer should sandbox the page as well.
/// The sandbox is the guarantee; this is so that a page which would have
/// rewritten itself on load still shows the reader the document the quote was
/// checked against.
pub fn prepare_document(archive: &ArchivedSource, quote: Option<&str>) -> PreparedDocument {
    let html = archive.html.as_deref().unwrap_or("");
    let html = SCRIPT_BLOCK.replace_all(html, "");
    let html = SCRIPT_TAG.replace_all(&html, "");
    // Inline handlers and javascript: targets, which survive script removal.
    let html = ON_DQ.replace_all(&html, "");
    let html = ON_SQ.replace_all(&html, "");
    let html = JS_HREF_DQ.replace_all(&html, "${1}=\"#\"");
    let html = JS_HREF_SQ.replace_all(&html, "${1}=\"#\"");
    // The page's own <base> would send every relative asset somewhere we did not choose.
    let mut html = BASE_TAG.replace_all(&html, "").into_owned();

    let marked = quote.and_then(|q| inject_quote_mark(&html, q));
    let highlighted = marked.is_some();
    if let Some(m) = marked {
        html = m;
    }

    let head = format!(
        "<base href=\"{}\"><style>mark.mh-cited{{background:#ffe066;color:inherit;box-shadow:0 0 0 3px #ffe066;scroll-margin:40vh}}</style>",
        escape_attr(&archive.url)
    );
    let html = match HEAD_OPEN.find(&html) {
        Some(m) => format!("{}{}{}", &html[..m.end()], head, &html[m.end()..]),
        None => format!("<!doctype html><html><head>{head}</head><body>{html}</body></html>"),
    };
    PreparedDocument { html, highlighted }
}

fn escape_attr(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
}

/* ------------------------------------------------------------------ */
/* Grading the second link: does the lesson's wording follow the claim */
/* ------------------------------------------------------------------ */

pub use crate::schema::SupportLevel;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CitationSupport {
    pub level: SupportLevel,
    /// Fraction of the block's significant words that appear in the claim.
    pub score: f64,
}

/// Below this a block shares too little wording to call it a restatement.
const RESTATED_FLOOR: f64 = 0.5;

/// Grade the link between a lesson block and the claim it cites.
///
/// There are two links in this chain and they are not equally solid. The
/// claim's quote is *verified* against the archived page. But which claim backs
/// which paragraph is the model's assertion, checked by nobody. Shown as one
/// flat "cited", that quietly overstates the weaker half of the chain.
///
/// So this measures the second link the only way it can be measured
/// mechanically: how much of the paragraph's own vocabulary is present in the
/// material it points at. Deliberately asymmetric — the block is searched *for*
/// inside the claim, so a paragraph that adds an unsupported sentence scores
/// lower. A low score is a weak signal, never a verdict; it is reported, not
/// enforced.
pub fn grade_support(block_text: &str, claim_text: &str, claim_quote: &str) -> CitationSupport {
    let block = js_trim(block_text);
    if js_len(block) < 12 {
        return CitationSupport {
            level: SupportLevel::Asserted,
            score: 0.0,
        };
    }
    // The claim's own words plus the passage it rests on: either is a legitimate
    // thing for the lesson to be following.
    let cited = format!("{claim_quote}\n{claim_text}");
    if is_word_run(block, &cited) {
        return CitationSupport {
            level: SupportLevel::Quoted,
            score: 1.0,
        };
    }
    match locate_quote(&cited, block, Some(0.0)) {
        None => CitationSupport {
            level: SupportLevel::Asserted,
            score: 0.0,
        },
        Some(hit) => CitationSupport {
            level: if hit.score >= RESTATED_FLOOR {
                SupportLevel::Restated
            } else {
                SupportLevel::Asserted
            },
            score: hit.score,
        },
    }
}

/// Do `needle`'s words appear in `haystack`, in order and with nothing between?
///
/// Used instead of `locate_quote`'s verbatim test, which compares punctuation.
/// That strictness is right for whether a *citation is valid*; here the question
/// is how closely an author's paragraph follows the claim, and ending a lifted
/// sentence with a full stop where the source had a comma is not paraphrase.
fn is_word_run(needle: &str, haystack: &str) -> bool {
    let words = |input: &str| -> Vec<String> {
        ascii_words(&canonical(input))
            .into_iter()
            .map(|w| w.0)
            .collect()
    };
    let small = words(needle);
    let big = words(haystack);
    if small.len() < 4 || small.len() > big.len() {
        return false;
    }
    big.windows(small.len()).any(|w| w == small.as_slice())
}

/* ------------------------------------------------------------------ */
/* Passages: cite a stable span instead of repeating the text          */
/* ------------------------------------------------------------------ */

/// A stable span of an archive's text that a claim can point at by id.
///
/// Ids are derived from the passage's own words (not its position), so
/// re-archiving a page that gained a paragraph at the top keeps the ids of the
/// paragraphs that did not change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Passage {
    /// `p_` + 8 hex digits of FNV-1a over the canonical passage text,
    /// suffixed `-2`, `-3`… on a repeat within one document.
    pub id: String,
    /// Byte offsets into `ArchivedSource::text`.
    pub start: usize,
    pub end: usize,
}

/// Target passage size in bytes. Paragraphs are merged up to this and long
/// ones split at sentence ends, so a passage is about one citeable thought.
///
/// Sized so a whole passage (at most 1.5× the target) still fits the 600
/// character limit on a claim's quote, which lets a claim cite a passage by id
/// instead of the agent copying the sentence out.
const PASSAGE_TARGET: usize = 400;
const PASSAGE_MIN: usize = 60;

fn fnv1a(s: &str) -> u32 {
    let mut h: u32 = 0x811c_9dc5;
    for b in s.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(0x0100_0193);
    }
    h
}

/// Split an archive's text into passages with stable ids.
pub fn split_passages(text: &str) -> Vec<Passage> {
    // Paragraph spans first (extract_text separates blocks with newlines).
    let mut paras: Vec<(usize, usize)> = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices() {
        if c == '\n' {
            if let Some(s) = start.take() {
                paras.push((s, i));
            }
        } else if start.is_none() && !is_js_space(c) {
            start = Some(i);
        }
    }
    if let Some(s) = start {
        paras.push((s, text.len()));
    }

    // Long paragraphs split at sentence ends near the target size.
    let mut pieces: Vec<(usize, usize)> = Vec::new();
    for (s, e) in paras {
        let mut from = s;
        while e - from > PASSAGE_TARGET * 3 / 2 {
            let window = &text[from..e];
            let ends: Vec<usize> = window.match_indices(". ").map(|(i, _)| i + 1).collect();
            let cut = ends
                .iter()
                .copied()
                .rfind(|&i| (PASSAGE_MIN..=PASSAGE_TARGET).contains(&i))
                .or_else(|| {
                    ends.iter()
                        .copied()
                        .find(|&i| i > PASSAGE_TARGET && i <= PASSAGE_TARGET * 3 / 2)
                })
                .unwrap_or_else(|| {
                    (PASSAGE_TARGET..window.len())
                        .find(|&i| window.is_char_boundary(i))
                        .unwrap_or(window.len())
                });
            pieces.push((from, from + cut));
            from += cut;
            while from < e && text[from..].starts_with(is_js_space) {
                from += text[from..].chars().next().map_or(1, char::len_utf8);
            }
        }
        if from < e {
            pieces.push((from, e));
        }
    }

    // Short neighbours merge, so a heading travels with the paragraph under it.
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (s, e) in pieces {
        match merged.last_mut() {
            Some(last) if last.1 - last.0 < PASSAGE_MIN && e - last.0 <= PASSAGE_TARGET * 3 / 2 => {
                last.1 = e
            }
            _ => merged.push((s, e)),
        }
    }

    let mut seen: std::collections::HashMap<String, u32> = std::collections::HashMap::new();
    merged
        .into_iter()
        .map(|(start, end)| {
            let base = format!("p_{:08x}", fnv1a(&canonical(&text[start..end])));
            let n = seen.entry(base.clone()).or_insert(0);
            *n += 1;
            let id = if *n == 1 { base } else { format!("{base}-{n}") };
            Passage { id, start, end }
        })
        .collect()
}

/// An archive's passages: stored ones if present, else split now.
pub fn passages(archive: &ArchivedSource) -> Vec<Passage> {
    archive
        .passages
        .clone()
        .unwrap_or_else(|| split_passages(&archive.text))
}

/// The passage containing byte offset `at`.
pub fn passage_at(passages: &[Passage], at: usize) -> Option<&Passage> {
    passages.iter().find(|p| p.start <= at && at < p.end)
}

#[cfg(test)]
mod tests {
    use super::*;

    const HTML: &str = "<html><head><title>T</title><script>var x = \"<p>no</p>\";</script></head><body><nav>Menu</nav>\n<h1>Ferro&shy;fluids &amp; magnets</h1><p>A ferrofluid is a liquid that becomes strongly\nmagnetised in the presence of a magnetic field.</p><!-- c --><ul><li>One &#8220;quoted&#8221; item</li><li>Two&nbsp;items&#x21;</li></ul><p>Café — naïve 😀 text.</p></body></html>";

    fn loc(start: usize, end: usize, kind: CitationKind, score: f64) -> Option<QuoteLocation> {
        Some(QuoteLocation {
            start,
            end,
            kind,
            score,
        })
    }

    /// Expected values come from the TS functions run under node on the same
    /// inputs; offsets are compared after converting to UTF-16.
    #[test]
    fn matches_ts_reference() {
        let text = extract_text(HTML);
        assert_eq!(
            text,
            "Ferro&shy;fluids & magnets\n\nA ferrofluid is a liquid that becomes strongly magnetised in the presence of a magnetic field.\n\nOne “quoted” item\n\nTwo items!\n\nCafé — naïve 😀 text."
        );
        let u = |q: &str, min: Option<f64>| locate_quote(&text, q, min).map(|l| l.to_utf16(&text));
        assert_eq!(
            u(
                "a ferrofluid is a LIQUID that becomes strongly magnetised",
                None
            ),
            loc(28, 85, CitationKind::Verbatim, 1.0)
        );
        assert_eq!(
            u(
                "In a magnetic field, the liquid ferrofluid becomes magnetised strongly",
                None
            ),
            loc(0, 121, CitationKind::Paraphrase, 1.0)
        );
        assert_eq!(
            u("Café — naïve 😀 text.", None),
            loc(155, 176, CitationKind::Verbatim, 1.0)
        );
        let byte = locate_quote(&text, "Café — naïve 😀 text.", None).unwrap();
        assert_eq!(&text[byte.start..byte.end], "Café — naïve 😀 text.");
        assert_eq!(u("short", None), None);
        let water = "Water boils at one hundred degrees celsius at sea level pressure.";
        assert_eq!(
            locate_quote(water, "boiling point of water celsius sea level", Some(0.0)),
            loc(0, 55, CitationKind::Paraphrase, 0.67)
        );

        let md = "# Heading here\n\nSome *emphasis* and a [link](http://x.y) with `code` and $x^2$ math.\n\n- item one\n  continues\n- item two\n\n```js\nconst x = 1;\n```\n\n1. numbered thing\n\n> quoted line\n\n$$\\int x$$ after display";
        assert_eq!(
            prose_blocks(md),
            [
                "Heading here",
                "Some emphasis and a link with code and math.",
                "item one continues",
                "item two",
                "numbered thing",
                "quoted line",
                "after display"
            ]
        );
        assert_eq!(
            provenance_key("Some emphasis and a link with code and math."),
            "some emphasis and a link with code and math"
        );
        assert_eq!(
            provenance_key("Héllo, Wörld!  It's 2 o'clock — ok?"),
            "h llo w rld it s 2 o clock ok"
        );

        let (ct, cq) = (
            "Ferrofluids become magnetised in a magnetic field.",
            "A ferrofluid is a liquid that becomes strongly magnetised in the presence of a magnetic field.",
        );
        let g = |b: &str| grade_support(b, ct, cq);
        assert_eq!(
            g(
                "A ferrofluid is a liquid that becomes strongly magnetised, in the presence of a magnetic field!"
            ),
            CitationSupport {
                level: SupportLevel::Quoted,
                score: 1.0
            }
        );
        assert_eq!(
            g("When a magnetic field is present, ferrofluids are strongly magnetised liquids."),
            CitationSupport {
                level: SupportLevel::Restated,
                score: 0.71
            }
        );
        assert_eq!(
            g("Bananas are yellow fruit grown in tropical climates around the world."),
            CitationSupport {
                level: SupportLevel::Asserted,
                score: 0.0
            }
        );
        assert_eq!(g("short").level, SupportLevel::Asserted);
    }

    #[test]
    fn marks_quote_in_html() {
        let marked = inject_quote_mark(HTML, "One “quoted” item Two items!").unwrap();
        assert!(marked.contains(r#"<li><mark id="mh-cited" class="mh-cited">One &#8220;quoted&#8221; item</mark></li><li><mark class="mh-cited">Two&nbsp;items&#x21;</mark></li></ul>"#), "{marked}");
        // With it, the mark still lands on the quote (the TS version drifted here).
        let marked = inject_quote_mark(
            HTML,
            "A ferrofluid is a liquid that becomes strongly magnetised",
        )
        .unwrap();
        assert!(marked.contains(r#"<p><mark id="mh-cited" class="mh-cited">A ferrofluid is a liquid that becomes strongly
magnetised</mark> in the presence"#), "{marked}");
        assert!(
            inject_quote_mark(HTML, "var x no paragraph here").is_none(),
            "script bodies are not text"
        );
    }

    #[test]
    fn prepares_document() {
        let html = HTML.replace(
            "<body>",
            "<body onload=\"evil()\"><a href=\"javascript:alert(1)\">x</a><base href=\"/x\">",
        );
        let archive = ArchivedSource {
            id: "s".into(),
            url: "https://ex.com/a?b=\"c\"".into(),
            title: "t".into(),
            fetched_at: String::new(),
            text: String::new(),
            html: Some(html),
            ok: true,
            failure: None,
            passages: None,
        };
        let doc = prepare_document(&archive, Some("A ferrofluid is a liquid"));
        assert!(doc.highlighted);
        assert!(doc.html.starts_with(
            "<html><head><base href=\"https://ex.com/a?b=&quot;c&quot;\"><style>mark.mh-cited{"
        ));
        assert!(doc.html.contains("<body><a href=\"#\">x</a><nav>"));
        assert!(!doc.html.contains("<script"));
        assert!(
            doc.html.contains(
                r#"<mark id="mh-cited" class="mh-cited">A ferrofluid is a liquid</mark>"#
            )
        );
    }

    #[test]
    fn entities_and_whitespace() {
        assert_eq!(
            extract_text("<p>a&#xZZ;b &#12ab; &#99999999; &AMP; &unknown;</p>"),
            "a&#xZZ;b &#99999999; & &unknown;"
        );
        assert_eq!(
            extract_text("a\u{FEFF}\u{FEFF}b"),
            "a b",
            "JS \\s includes the BOM"
        );
        assert_eq!(utf16_offset("😀a", 4), 2);
    }

    #[test]
    fn passages_are_stable() {
        let text = "Intro\n\nFirst paragraph with enough words to stand on its own as one passage, which matters here.\n\nSecond paragraph, also long enough to be its own passage in the split, for the test.";
        let a = split_passages(text);
        assert_eq!(a.len(), 2, "{a:?}");
        assert!(text[a[0].start..a[0].end].starts_with("Intro\n\nFirst"));
        let shifted = format!(
            "New heading paragraph that is long enough to stand alone as a passage here.\n\n{text}"
        );
        let b = split_passages(&shifted);
        assert_eq!(
            b.last().unwrap().id,
            a.last().unwrap().id,
            "ids follow content, not position"
        );
        let long = "Sentence number one is here. ".repeat(80);
        let parts = split_passages(&long);
        assert!(parts.len() > 2);
        assert!(
            parts
                .iter()
                .all(|p| p.end - p.start <= PASSAGE_TARGET * 3 / 2)
        );
        assert_eq!(passage_at(&parts, parts[1].start).unwrap().id, parts[1].id);
    }
}
