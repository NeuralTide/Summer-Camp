//! Split streamed reply text into sentences as it arrives.
//!
//! The TTS server is sent one sentence at a time, so the first one can play
//! while the model is still writing the rest. A boundary is a `.`, `!` or `?`
//! followed by whitespace, or a newline, but never:
//! - after an abbreviation (`Dr.`, `e.g.`, `vs.`) or before a lowercase word,
//! - inside a number (`3.14`) or a numbered-list marker (`1. `),
//! - inside inline code, a code fence, or maths (`$...$`, `$$...$$`, `\(...\)`),
//!   so a fence or display equation reaches [`crate::speakable`] whole.
//!
//! Chunks come out as raw markdown; the caller shows that text and speaks
//! `speakable(chunk)`.

const ABBREVIATIONS: &[&str] = &[
    "mr", "mrs", "ms", "dr", "prof", "sr", "jr", "st", "vs", "approx", "fig", "figs", "eq", "eqs",
    "no", "nos", "vol", "cf", "al", "inc", "ltd", "dept", "est", "min", "max", "sec", "ch", "pp",
    "ref", "refs", "jan", "feb", "mar", "apr", "jun", "jul", "aug", "sep", "sept", "oct", "nov",
    "dec",
];

#[derive(Debug, Clone)]
pub struct SentenceChunker {
    buf: String,
    carry: String,
    /// Chunks shorter than this are held and joined to the next one.
    pub min_chars: usize,
    /// A run with no boundary is split (at a comma, else a space) past this.
    pub max_chars: usize,
}

impl Default for SentenceChunker {
    fn default() -> Self {
        Self::new()
    }
}

impl SentenceChunker {
    pub fn new() -> Self {
        Self {
            buf: String::new(),
            carry: String::new(),
            min_chars: 8,
            max_chars: 280,
        }
    }

    /// Add streamed text; returns every sentence that is now complete.
    pub fn push(&mut self, text: &str) -> Vec<String> {
        self.buf.push_str(text);
        self.drain(false)
    }

    /// The stream ended: return whatever is left.
    pub fn finish(&mut self) -> Vec<String> {
        let mut out = self.drain(true);
        let rest = std::mem::take(&mut self.buf);
        let rest = rest.trim();
        let mut tail = std::mem::take(&mut self.carry);
        if !rest.is_empty() {
            if !tail.is_empty() {
                tail.push(' ');
            }
            tail.push_str(rest);
        }
        if !tail.is_empty() {
            out.push(tail);
        }
        out
    }

    /// Discard everything buffered (the reply was interrupted).
    pub fn reset(&mut self) {
        self.buf.clear();
        self.carry.clear();
    }

    fn drain(&mut self, final_: bool) -> Vec<String> {
        let mut out = Vec::new();
        loop {
            let end = match find_boundary(&self.buf, final_) {
                Some(e) => e,
                None if self.buf.len() > self.max_chars => {
                    match soft_split(&self.buf, self.max_chars) {
                        Some(e) => e,
                        None => break,
                    }
                }
                None => break,
            };
            let chunk: String = self.buf.drain(..end).collect();
            let chunk = chunk.trim();
            if chunk.is_empty() {
                continue;
            }
            if chunk.starts_with("```") && !self.carry.is_empty() {
                // A code block is never glued onto prose.
                out.push(std::mem::take(&mut self.carry));
            }
            if !self.carry.is_empty() {
                self.carry.push(' ');
            }
            self.carry.push_str(chunk);
            if self.carry.chars().count() >= self.min_chars || chunk.starts_with("```") {
                out.push(std::mem::take(&mut self.carry));
            }
        }
        out
    }
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Mode {
    #[default]
    Text,
    InlineCode,
    InlineMath,
    DisplayMath, // $$ ... $$
    ParenMath,   // \( ... \)
    BracketMath, // \[ ... \]
    Fence,
}

fn is_closer(c: char) -> bool {
    matches!(c, '"' | '\'' | ')' | ']' | '”' | '’' | '*' | '_')
}

fn word_before(s: &str, end: usize) -> &str {
    let start = s[..end]
        .rfind(|c: char| c.is_whitespace() || c == '(')
        .map(|i| i + 1)
        .unwrap_or(0);
    &s[start..end]
}

fn at_line_start(s: &str, idx: usize) -> bool {
    s[..idx]
        .chars()
        .rev()
        .find(|c| *c != ' ' && *c != '\t')
        .is_none_or(|c| c == '\n')
}

/// Byte offset just past the first complete sentence, if there is one.
fn find_boundary(s: &str, final_: bool) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut mode = Mode::Text;
    let mut iter = s.char_indices().peekable();
    while let Some((i, c)) = iter.next() {
        let rest = &s[i..];
        // Code fences, at line start only.
        if rest.starts_with("```") && at_line_start(s, i) {
            if mode == Mode::Fence {
                // Boundary at the end of the closing fence line.
                return match rest.find('\n') {
                    Some(nl) => Some(i + nl + 1),
                    None if final_ => Some(s.len()),
                    None => None,
                };
            }
            if mode == Mode::Text {
                if !s[..i].trim().is_empty() {
                    return Some(i);
                }
                mode = Mode::Fence;
                iter.next();
                iter.next();
                continue;
            }
        }
        match mode {
            Mode::Fence => continue,
            Mode::InlineCode => {
                if c == '`' {
                    mode = Mode::Text;
                }
                if c == '\n' {
                    mode = Mode::Text;
                }
                continue;
            }
            Mode::InlineMath => {
                if c == '$' && !s[..i].ends_with('\\') {
                    mode = Mode::Text;
                }
                if c == '\n' {
                    mode = Mode::Text; // inline maths never spans lines
                }
                continue;
            }
            Mode::DisplayMath => {
                if rest.starts_with("$$") {
                    mode = Mode::Text;
                    iter.next();
                }
                continue;
            }
            Mode::ParenMath => {
                if rest.starts_with("\\)") {
                    mode = Mode::Text;
                    iter.next();
                }
                continue;
            }
            Mode::BracketMath => {
                if rest.starts_with("\\]") {
                    mode = Mode::Text;
                    iter.next();
                }
                continue;
            }
            Mode::Text => {}
        }
        match c {
            '`' => mode = Mode::InlineCode,
            '$' => {
                if rest.starts_with("$$") {
                    mode = Mode::DisplayMath;
                    iter.next();
                } else if rest[1..].starts_with(|n: char| !n.is_whitespace()) {
                    mode = Mode::InlineMath;
                }
            }
            '\\' if rest.starts_with("\\(") => {
                mode = Mode::ParenMath;
                iter.next();
            }
            '\\' if rest.starts_with("\\[") => {
                mode = Mode::BracketMath;
                iter.next();
            }
            '\n' => {
                if !s[..i].trim().is_empty() {
                    return Some(i + 1);
                }
            }
            '.' | '!' | '?' | '…' => {
                let mut j = i + c.len_utf8();
                while let Some(n) = s[j..].chars().next() {
                    if matches!(n, '.' | '!' | '?') || is_closer(n) {
                        j += n.len_utf8();
                    } else {
                        break;
                    }
                }
                if j >= s.len() {
                    return if final_ { Some(s.len()) } else { None };
                }
                if !bytes[j].is_ascii_whitespace() {
                    continue; // 3.14, e.g.x, file.rs
                }
                let next = s[j..].trim_start().chars().next();
                let Some(next) = next else {
                    return if final_ { Some(s.len()) } else { None };
                };
                if c == '.' {
                    let word = word_before(s, i);
                    let bare = word
                        .trim_start_matches(['(', '"', '\''])
                        .to_ascii_lowercase();
                    if bare.contains('.') || ABBREVIATIONS.contains(&bare.as_str()) {
                        continue; // e.g. / i.e. / Dr.
                    }
                    if next.is_lowercase() {
                        continue;
                    }
                    if !bare.is_empty()
                        && bare.chars().all(|c| c.is_ascii_digit())
                        && at_line_start(s, i - word.len())
                    {
                        continue; // "1. " list marker
                    }
                    if bare.len() == 1
                        && bare.chars().all(|c| c.is_ascii_alphabetic())
                        && word.chars().all(char::is_uppercase)
                        && next.is_uppercase()
                        && s[j..].trim_start().chars().nth(1) == Some('.')
                    {
                        continue; // initials: "J. K. Rowling"
                    }
                }
                return Some(j);
            }
            _ => {}
        }
    }
    None
}

/// Split a long run with no sentence boundary at the last clause break
/// before `max`, else the last space. Never inside maths or code.
fn soft_split(s: &str, max: usize) -> Option<usize> {
    let mut limit = max.min(s.len());
    while !s.is_char_boundary(limit) {
        limit -= 1;
    }
    let head = &s[..limit];
    let safe = |idx: usize| {
        let before = &s[..idx];
        before.matches('$').count().is_multiple_of(2)
            && before.matches('`').count().is_multiple_of(2)
    };
    for pat in [", ", "; ", ": ", " — ", " - "] {
        let mut search = head;
        while let Some(p) = search.rfind(pat) {
            let idx = p + pat.len();
            if idx > max / 3 && safe(idx) {
                return Some(idx);
            }
            search = &search[..p];
        }
    }
    let mut search = head;
    while let Some(p) = search.rfind(' ') {
        if p > 0 && safe(p + 1) {
            return Some(p + 1);
        }
        search = &search[..p];
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk_all(parts: &[&str]) -> Vec<String> {
        let mut c = SentenceChunker::new();
        let mut out = vec![];
        for p in parts {
            out.extend(c.push(p));
        }
        out.extend(c.finish());
        out
    }

    fn chunk_chars(text: &str) -> Vec<String> {
        let parts: Vec<String> = text.chars().map(String::from).collect();
        let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
        chunk_all(&refs)
    }

    #[test]
    fn splits_sentences_streamed_char_by_char() {
        assert_eq!(
            chunk_chars("Hello there. How are you? I'm fine!"),
            vec!["Hello there.", "How are you?", "I'm fine!"]
        );
    }

    #[test]
    fn emits_before_the_stream_ends() {
        let mut c = SentenceChunker::new();
        assert!(c.push("The first sentence is here.").is_empty()); // might be "Dr." etc.: wait
        assert_eq!(c.push(" Next"), vec!["The first sentence is here."]);
    }

    #[test]
    fn abbreviations_numbers_and_initials() {
        assert_eq!(
            chunk_chars("Dr. Smith measured 3.14 m, e.g. on Jan. 5. J. K. Rowling wrote it. Done."),
            vec![
                "Dr. Smith measured 3.14 m, e.g. on Jan. 5.",
                "J. K. Rowling wrote it.",
                "Done."
            ]
        );
    }

    #[test]
    fn keeps_maths_and_code_whole() {
        assert_eq!(
            chunk_chars("Take $x = 2. Y$ as given. Then $$a. B$$ holds. Use `f. G` now."),
            vec![
                "Take $x = 2. Y$ as given.",
                "Then $$a. B$$ holds.",
                "Use `f. G` now."
            ]
        );
        assert_eq!(
            chunk_chars("Look:\n```\nx = 1. Y = 2.\n```\nThat is it."),
            vec!["Look:", "```\nx = 1. Y = 2.\n```", "That is it."]
        );
    }

    #[test]
    fn lists_and_newlines() {
        assert_eq!(
            chunk_chars("Steps:\n1. Mix it\n2. Bake it\n\nEnjoy."),
            vec!["Steps: 1. Mix it", "2. Bake it", "Enjoy."]
        );
    }

    #[test]
    fn short_chunks_are_merged() {
        assert_eq!(
            chunk_chars("Yes. That is right."),
            vec!["Yes. That is right."]
        );
    }

    #[test]
    fn long_runs_split_at_commas() {
        let long = "word ".repeat(40) + ", and then " + &"more ".repeat(40);
        let out = chunk_all(&[&long]);
        assert!(out.len() >= 2);
        assert!(out.iter().all(|c| c.len() <= 300));
    }
}
