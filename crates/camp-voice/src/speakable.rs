//! Turn markdown and LaTeX into text a TTS voice can read aloud.
//!
//! Lessons and tutor replies are written for the screen: `**bold**`, lists,
//! code fences, `$x^2$`. Sent to a TTS engine as-is, it reads "dollar x caret
//! two". [`speakable`] strips the formatting and says the maths in words
//! (`$x^2$` → "x squared", `\frac{a}{b}` → "a over b").

/// Plain spoken text for `text`, which may contain markdown and LaTeX.
pub fn speakable(text: &str) -> String {
    let mut lines_out: Vec<String> = Vec::new();
    let mut in_fence = false;
    let mut fence_had_code = false;
    let mut display_math: Option<(String, &'static str)> = None;

    for raw in text.lines() {
        let line = raw.trim();
        if let Some((buf, close)) = display_math.as_mut() {
            if let Some(end) = line.find(*close) {
                buf.push(' ');
                buf.push_str(&line[..end]);
                let spoken = speak_math(buf);
                let rest = line[end + close.len()..].to_string();
                display_math = None;
                lines_out.push(format!("{spoken}. {}", inline(&rest)));
            } else {
                buf.push(' ');
                buf.push_str(line);
            }
            continue;
        }
        if line.starts_with("```") || line.starts_with("~~~") {
            if in_fence {
                if fence_had_code {
                    lines_out.push("See the code on screen.".into());
                }
                in_fence = false;
            } else {
                in_fence = true;
                fence_had_code = false;
            }
            continue;
        }
        if in_fence {
            fence_had_code |= !line.is_empty();
            continue;
        }
        // Display maths opened on this line but closed later.
        for (open, close) in [("$$", "$$"), ("\\[", "\\]")] {
            if let Some(rest) = line.strip_prefix(open)
                && !rest.contains(close)
            {
                display_math = Some((rest.to_string(), close));
            }
        }
        if display_math.is_some() {
            continue;
        }
        if line.is_empty() {
            lines_out.push(String::new());
            continue;
        }
        // Horizontal rules and table separators.
        if line
            .chars()
            .all(|c| matches!(c, '-' | '*' | '_' | '=' | ' ' | '|' | ':'))
        {
            continue;
        }
        let mut body = line;
        let mut is_item = false;
        let hashes = body.chars().take_while(|&c| c == '#').count();
        if hashes > 0 && body[hashes..].starts_with(' ') {
            body = body[hashes..].trim_start();
            is_item = true;
        }
        while let Some(rest) = body.strip_prefix('>') {
            body = rest.trim_start();
        }
        for bullet in ["- [ ] ", "- [x] ", "- ", "* ", "+ ", "• "] {
            if let Some(rest) = body.strip_prefix(bullet) {
                body = rest;
                is_item = true;
                break;
            }
        }
        let digits = body.chars().take_while(char::is_ascii_digit).count();
        if digits > 0 && (body[digits..].starts_with(". ") || body[digits..].starts_with(") ")) {
            body = body[digits + 2..].trim_start();
            is_item = true;
        }
        let mut spoken = if body.starts_with('|') {
            body.trim_matches('|')
                .split('|')
                .map(|c| inline(c.trim()))
                .filter(|c| !c.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        } else {
            inline(body)
        };
        if (is_item || body.starts_with('|')) && !spoken.is_empty() && !ends_sentence(&spoken) {
            spoken.push('.');
        }
        lines_out.push(spoken);
    }
    if let Some((buf, _)) = display_math {
        lines_out.push(speak_math(&buf));
    }
    tidy(&lines_out.join(" "))
}

fn ends_sentence(s: &str) -> bool {
    s.trim_end().ends_with(['.', '!', '?', ':', ';'])
}

/// Collapse whitespace and clean up punctuation left by removed markup.
fn tidy(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for word in s.split_whitespace() {
        if !out.is_empty() {
            let starts_punct = word.starts_with([',', '.', ';', ':', '!', '?', ')']);
            if !starts_punct {
                out.push(' ');
            }
        }
        out.push_str(word);
    }
    // Doubled punctuation from joins like "squared,." or ". .".
    let mut cleaned = String::with_capacity(out.len());
    for c in out.chars() {
        let last = cleaned.chars().last();
        match (last, c) {
            (Some(',' | '.' | ';' | ':'), '.') => {
                cleaned.pop();
                cleaned.push('.');
            }
            (Some(',' | '.'), ',') => {}
            _ => cleaned.push(c),
        }
    }
    cleaned
        .trim()
        .trim_start_matches([',', '.', ' '])
        .to_string()
}

/// Inline markdown and maths within one line.
fn inline(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    let rest_from = |i: usize| -> String { chars[i..].iter().collect() };
    while i < chars.len() {
        let c = chars[i];
        // Inline code: read the content plainly.
        if c == '`' {
            let ticks = chars[i..].iter().take_while(|&&c| c == '`').count();
            let fence: String = "`".repeat(ticks);
            let rest = rest_from(i + ticks);
            if let Some(end) = rest.find(&fence) {
                out.push_str(&say_symbols(&rest[..end].trim().replace('_', " ")));
                i += ticks + rest[..end].chars().count() + ticks;
                continue;
            }
            i += ticks;
            continue;
        }
        // Maths: $$..$$, $..$, \(..\), \[..\]
        if c == '$' || (c == '\\' && matches!(chars.get(i + 1), Some('(') | Some('['))) {
            if let Some((math, used)) = take_math(&chars[i..]) {
                out.push(' ');
                out.push_str(&speak_math(&math));
                out.push(' ');
                i += used;
                continue;
            }
            out.push(c);
            i += 1;
            continue;
        }
        // Images and links: keep the visible text.
        if c == '!'
            && chars.get(i + 1) == Some(&'[')
            && let Some((text, used)) = take_link(&chars[i + 1..])
        {
            out.push_str(&inline(&text));
            i += 1 + used;
            continue;
        }
        if c == '['
            && let Some((text, used)) = take_link(&chars[i..])
        {
            out.push_str(&inline(&text));
            i += used;
            continue;
        }
        // Bare URLs.
        if (c == 'h' || c == 'w')
            && (rest_starts(&chars[i..], "http://")
                || rest_starts(&chars[i..], "https://")
                || rest_starts(&chars[i..], "www."))
            && (i == 0 || chars[i - 1].is_whitespace() || chars[i - 1] == '(')
        {
            let len = chars[i..]
                .iter()
                .take_while(|c| !c.is_whitespace() && **c != ')')
                .count();
            out.push_str("a link");
            // Keep a sentence-ending full stop that followed the URL.
            if chars[i + len - 1] == '.' {
                out.push('.');
            }
            i += len;
            continue;
        }
        // HTML tags.
        if c == '<'
            && let Some(end) = chars[i..].iter().position(|&c| c == '>')
            && chars
                .get(i + 1)
                .is_some_and(|n| n.is_ascii_alphabetic() || *n == '/')
        {
            let tag: String = chars[i + 1..i + end].iter().collect();
            if tag.starts_with("br") {
                out.push_str(". ");
            }
            i += end + 1;
            continue;
        }
        // Emphasis markers.
        if c == '*' || c == '~' {
            i += 1;
            continue;
        }
        if c == '_' {
            let prev_word = i > 0 && chars[i - 1].is_alphanumeric();
            let next_word = chars.get(i + 1).is_some_and(|n| n.is_alphanumeric());
            if prev_word && next_word {
                out.push(' '); // snake_case reads as two words
            }
            i += 1;
            continue;
        }
        if c == '\\' && chars.get(i + 1).is_some_and(|n| n.is_ascii_punctuation()) {
            out.push(chars[i + 1]);
            i += 2;
            continue;
        }
        out.push(c);
        i += 1;
    }
    say_symbols(&out)
}

fn rest_starts(chars: &[char], pat: &str) -> bool {
    let mut it = chars.iter();
    pat.chars().all(|p| it.next() == Some(&p))
}

/// `[text](url)` at the start of `chars`: returns the text and chars consumed.
fn take_link(chars: &[char]) -> Option<(String, usize)> {
    let close = chars.iter().position(|&c| c == ']')?;
    if chars.get(close + 1) != Some(&'(') {
        return None;
    }
    let end = chars[close + 1..].iter().position(|&c| c == ')')? + close + 1;
    Some((chars[1..close].iter().collect(), end + 1))
}

/// Maths at the start of `chars`. Returns the LaTeX source and chars consumed.
/// A single `$` only opens maths when followed by a non-space and closed by
/// a `$` preceded by a non-space and not followed by a digit, so "$5 and
/// $10" stays money.
fn take_math(chars: &[char]) -> Option<(String, usize)> {
    let s: String = chars.iter().collect();
    for (open, close) in [("$$", "$$"), ("\\(", "\\)"), ("\\[", "\\]")] {
        if let Some(rest) = s.strip_prefix(open) {
            let end = rest.find(close)?;
            let used = open.len() + end + close.len();
            return Some((rest[..end].to_string(), s[..used].chars().count()));
        }
    }
    if chars.first() != Some(&'$') || chars.get(1).is_none_or(|c| c.is_whitespace()) {
        return None;
    }
    let mut j = 1;
    while j < chars.len() {
        if chars[j] == '$'
            && !chars[j - 1].is_whitespace()
            && chars[j - 1] != '\\'
            && !chars.get(j + 1).is_some_and(|c| c.is_ascii_digit())
        {
            return Some((chars[1..j].iter().collect(), j + 1));
        }
        j += 1;
    }
    None
}

/// Unicode maths symbols and common abbreviations in running text.
fn say_symbols(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let two: String = chars[i..chars.len().min(i + 2)].iter().collect();
        let rep: Option<(&str, usize)> = match c {
            '→' | '⟶' => Some((" to ", 1)),
            '←' => Some((" from ", 1)),
            '⇒' => Some((" implies ", 1)),
            '⇔' => Some((" if and only if ", 1)),
            '≤' => Some((" is less than or equal to ", 1)),
            '≥' => Some((" is greater than or equal to ", 1)),
            '≠' => Some((" is not equal to ", 1)),
            '≈' => Some((" is approximately ", 1)),
            '×' => Some((" times ", 1)),
            '÷' => Some((" divided by ", 1)),
            '±' => Some((" plus or minus ", 1)),
            '√' => Some((" the square root of ", 1)),
            '∞' => Some((" infinity ", 1)),
            '°' => Some((" degrees", 1)),
            'π' => Some((" pi ", 1)),
            '∑' => Some((" the sum of ", 1)),
            '∫' => Some((" the integral of ", 1)),
            '∈' => Some((" in ", 1)),
            '²' => Some((" squared", 1)),
            '³' => Some((" cubed", 1)),
            '…' => Some(("...", 1)),
            '&' => Some((" and ", 1)),
            _ => None,
        };
        if let Some((r, n)) = rep {
            out.push_str(r);
            i += n;
            continue;
        }
        if two == "->" || two == "=>" {
            out.push_str(if two == "->" { " to " } else { " implies " });
            i += 2;
            continue;
        }
        out.push(c);
        i += 1;
    }
    let mut words: Vec<String> = Vec::new();
    for w in out.split_whitespace() {
        let lower = w.to_ascii_lowercase();
        let (core, tail) = match lower.strip_suffix(',') {
            Some(c) => (c.to_string(), ","),
            None => (lower.clone(), ""),
        };
        let spoken = match core.as_str() {
            "e.g." => Some("for example"),
            "i.e." => Some("that is"),
            "etc." => Some("et cetera."),
            "vs." | "vs" => Some("versus"),
            "approx." => Some("approximately"),
            _ => None,
        };
        match spoken {
            Some(s) => words.push(format!("{s}{tail}")),
            None => words.push(w.to_string()),
        }
    }
    words.join(" ")
}

// ---------------------------------------------------------------------------
// LaTeX to words

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Cmd(String),
    Ch(char),
    Num(String),
    Open,
    Close,
    Sup,
    Sub,
}

fn tokenize(src: &str) -> Vec<Tok> {
    let chars: Vec<char> = src.chars().collect();
    let mut toks = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '\\' => {
                let name: String = chars[i + 1..]
                    .iter()
                    .take_while(|c| c.is_ascii_alphabetic())
                    .collect();
                if name.is_empty() {
                    // \, \; \! \{ \} \\ and friends
                    if let Some(&n) = chars.get(i + 1) {
                        match n {
                            '{' => toks.push(Tok::Ch('{')),
                            '}' => toks.push(Tok::Ch('}')),
                            '|' => toks.push(Tok::Ch('|')),
                            '%' => toks.push(Tok::Ch('%')),
                            '\\' => toks.push(Tok::Ch(',')),
                            _ => {}
                        }
                    }
                    i += 2;
                } else {
                    i += 1 + name.len();
                    toks.push(Tok::Cmd(name));
                }
            }
            '{' => {
                toks.push(Tok::Open);
                i += 1;
            }
            '}' => {
                toks.push(Tok::Close);
                i += 1;
            }
            '^' => {
                toks.push(Tok::Sup);
                i += 1;
            }
            '_' => {
                toks.push(Tok::Sub);
                i += 1;
            }
            c if c.is_ascii_digit()
                || (c == '.' && chars.get(i + 1).is_some_and(char::is_ascii_digit)) =>
            {
                let n: String = chars[i..]
                    .iter()
                    .take_while(|c| c.is_ascii_digit() || **c == '.')
                    .collect();
                let n = n.trim_end_matches('.').to_string();
                i += n.chars().count();
                toks.push(Tok::Num(n));
            }
            c if c.is_whitespace() || c == '&' => i += 1,
            c => {
                toks.push(Tok::Ch(c));
                i += 1;
            }
        }
    }
    toks
}

struct MathParser {
    toks: Vec<Tok>,
    pos: usize,
    /// Inside a `\lim` subscript, `\to` reads "approaches".
    in_limit: bool,
}

/// Words for a LaTeX maths expression (without its `$` delimiters).
pub fn speak_math(src: &str) -> String {
    let mut p = MathParser {
        toks: tokenize(src),
        pos: 0,
        in_limit: false,
    };
    let words = p.expr(false);
    tidy(&words.join(" "))
        .trim_end_matches([',', ' '])
        .to_string()
}

fn greek(name: &str) -> Option<&'static str> {
    const G: &[&str] = &[
        "alpha", "beta", "gamma", "delta", "epsilon", "zeta", "eta", "theta", "iota", "kappa",
        "lambda", "mu", "nu", "xi", "omicron", "pi", "rho", "sigma", "tau", "upsilon", "phi",
        "chi", "psi", "omega",
    ];
    let lower = name.to_ascii_lowercase();
    let lower = lower.strip_prefix("var").unwrap_or(&lower);
    G.iter().find(|g| **g == lower).copied()
}

fn command_word(name: &str, in_limit: bool) -> Option<&'static str> {
    Some(match name {
        "cdot" | "times" | "ast" => "times",
        "div" => "divided by",
        "pm" => "plus or minus",
        "mp" => "minus or plus",
        "le" | "leq" | "leqslant" => "is less than or equal to",
        "ge" | "geq" | "geqslant" => "is greater than or equal to",
        "ne" | "neq" => "is not equal to",
        "lt" => "is less than",
        "gt" => "is greater than",
        "approx" => "is approximately",
        "equiv" => "is equivalent to",
        "sim" => "is similar to",
        "cong" => "is congruent to",
        "propto" => "is proportional to",
        "infty" => "infinity",
        "in" => "in",
        "notin" => "not in",
        "subset" | "subseteq" => "is a subset of",
        "cup" => "union",
        "cap" => "intersection",
        "emptyset" | "varnothing" => "the empty set",
        "forall" => "for all",
        "exists" => "there exists",
        "neg" | "lnot" => "not",
        "land" | "wedge" => "and",
        "lor" | "vee" => "or",
        "to" | "rightarrow" if in_limit => "approaches",
        "to" | "rightarrow" | "longrightarrow" | "mapsto" => "to",
        "Rightarrow" | "implies" => "implies",
        "Leftrightarrow" | "iff" => "if and only if",
        "leftarrow" | "gets" => "gets",
        "partial" => "partial",
        "nabla" => "del",
        "degree" | "circ" => "degrees",
        "ldots" | "cdots" | "dots" => "and so on",
        "angle" => "angle",
        "perp" => "is perpendicular to",
        "parallel" => "is parallel to",
        "sin" => "sine",
        "cos" => "cosine",
        "tan" => "tangent",
        "sec" => "secant",
        "csc" => "cosecant",
        "cot" => "cotangent",
        "arcsin" => "arc sine",
        "arccos" => "arc cosine",
        "arctan" => "arc tangent",
        "log" => "log",
        "ln" => "natural log",
        "exp" => "exp",
        "det" => "the determinant of",
        "max" => "the maximum of",
        "min" => "the minimum of",
        "gcd" => "the greatest common divisor of",
        "mod" | "bmod" => "mod",
        "prime" => "prime",
        _ => return None,
    })
}

/// Commands that only affect layout.
fn is_layout(name: &str) -> bool {
    matches!(
        name,
        "left"
            | "right"
            | "big"
            | "Big"
            | "bigg"
            | "Bigg"
            | "bigl"
            | "bigr"
            | "Bigl"
            | "Bigr"
            | "quad"
            | "qquad"
            | "displaystyle"
            | "textstyle"
            | "limits"
            | "nolimits"
            | "middle"
            | "label"
            | "nonumber"
            | "notag"
            | "begin"
            | "end"
    )
}

fn ordinal_root(n: &str) -> String {
    match n {
        "2" => "square".into(),
        "3" => "cube".into(),
        n => format!("{n}th"),
    }
}

fn fraction_word(num: &str, den: &str) -> Option<String> {
    let name = match den {
        "2" => ("half", "halves"),
        "3" => ("third", "thirds"),
        "4" => ("quarter", "quarters"),
        "5" => ("fifth", "fifths"),
        "8" => ("eighth", "eighths"),
        "10" => ("tenth", "tenths"),
        _ => return None,
    };
    let count = match num {
        "1" => return Some(format!("one {}", name.0)),
        "2" => "two",
        "3" => "three",
        "4" => "four",
        "5" => "five",
        "7" => "seven",
        "9" => "nine",
        _ => return None,
    };
    Some(format!("{count} {}", name.1))
}

impl MathParser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).cloned();
        self.pos += 1;
        t
    }

    /// Parse until end of input (or the matching `}` when `in_group`).
    fn expr(&mut self, in_group: bool) -> Vec<String> {
        let mut words: Vec<String> = Vec::new();
        while let Some(t) = self.peek().cloned() {
            if t == Tok::Close {
                if in_group {
                    self.pos += 1;
                    return words;
                }
                self.pos += 1;
                continue;
            }
            let atom = self.atom(&words);
            let mut atom = atom;
            // Postfix sub/superscripts.
            loop {
                match self.peek() {
                    Some(Tok::Sub) => {
                        self.pos += 1;
                        let sub = self.arg();
                        if !sub.is_empty() {
                            atom.push("sub".into());
                            atom.extend(sub);
                        }
                    }
                    Some(Tok::Sup) => {
                        self.pos += 1;
                        let sup = self.arg();
                        atom.extend(power_words(&sup));
                    }
                    Some(Tok::Ch('\'')) => {
                        self.pos += 1;
                        atom.push("prime".into());
                    }
                    _ => break,
                }
            }
            words.extend(atom);
        }
        words
    }

    /// One argument: a `{group}` or a single token.
    fn arg(&mut self) -> Vec<String> {
        match self.peek() {
            Some(Tok::Open) => {
                self.pos += 1;
                self.expr(true)
            }
            Some(_) => self.atom(&[]),
            None => vec![],
        }
    }

    /// Raw text of a `{group}` (for `\text{...}`), with nested groups flattened.
    fn text_arg(&mut self) -> String {
        if self.peek() != Some(&Tok::Open) {
            return self.atom(&[]).join(" ");
        }
        self.pos += 1;
        let mut depth = 1;
        let mut s = String::new();
        while let Some(t) = self.next() {
            match t {
                Tok::Open => depth += 1,
                Tok::Close => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                Tok::Ch(c) => s.push(c),
                Tok::Num(n) => s.push_str(&n),
                Tok::Cmd(c) => {
                    s.push(' ');
                    s.push_str(&c);
                    s.push(' ');
                }
                Tok::Sup => s.push('^'),
                Tok::Sub => s.push('_'),
            }
        }
        s.trim().to_string()
    }

    /// Optional `_{a}^{b}` limits after a big operator.
    fn limits(&mut self) -> (Vec<String>, Vec<String>) {
        let (mut lo, mut hi) = (vec![], vec![]);
        for _ in 0..2 {
            match self.peek() {
                Some(Tok::Sub) => {
                    self.pos += 1;
                    lo = self.arg();
                }
                Some(Tok::Sup) => {
                    self.pos += 1;
                    hi = self.arg();
                }
                _ => {}
            }
        }
        (lo, hi)
    }

    fn atom(&mut self, before: &[String]) -> Vec<String> {
        let Some(t) = self.next() else { return vec![] };
        let w = |s: &str| vec![s.to_string()];
        match t {
            Tok::Open => self.expr(true),
            Tok::Close | Tok::Sup | Tok::Sub => vec![],
            Tok::Num(n) => w(&n),
            Tok::Ch(c) => match c {
                '+' => w("plus"),
                '-' => {
                    let unary = before.is_empty()
                        || before.last().is_some_and(|l| {
                            matches!(
                                l.as_str(),
                                "equals" | "plus" | "minus" | "times" | "over" | "," | "of"
                            ) || l.starts_with("is ")
                        });
                    w(if unary { "negative" } else { "minus" })
                }
                '=' => w("equals"),
                '<' => w("is less than"),
                '>' => w("is greater than"),
                '*' => w("times"),
                '/' => w("over"),
                '!' => w("factorial"),
                ',' | ';' => w(","),
                ':' => w("such that"),
                '|' => vec![],
                '(' | '[' => {
                    let is_fn = before.last().is_some_and(|l| {
                        (l.len() == 1 && "fghpqFGHPQ".contains(l.as_str()))
                            || matches!(
                                l.as_str(),
                                "sine"
                                    | "cosine"
                                    | "tangent"
                                    | "log"
                                    | "natural log"
                                    | "exp"
                                    | "prime"
                                    | "inverse"
                            )
                    });
                    if is_fn { w("of") } else { vec![] }
                }
                ')' | ']' => vec![],
                '{' | '}' => vec![],
                '%' => w("percent"),
                '.' => vec![],
                c if c.is_alphanumeric() => w(&c.to_string()),
                _ => vec![],
            },
            Tok::Cmd(name) => self.command(&name),
        }
    }

    fn command(&mut self, name: &str) -> Vec<String> {
        let w = |s: &str| vec![s.to_string()];
        if is_layout(name) {
            if name == "begin" || name == "end" {
                self.text_arg(); // environment name
            }
            return vec![];
        }
        if let Some(g) = greek(name) {
            return w(g);
        }
        match name {
            "frac" | "dfrac" | "tfrac" => {
                let num = self.arg();
                let den = self.arg();
                if num.len() == 1
                    && den.len() == 1
                    && let Some(f) = fraction_word(&num[0], &den[0])
                {
                    return w(&f);
                }
                let mut out = num.clone();
                if num.len() > 1 || den.len() > 1 {
                    out.insert(0, "the fraction".into());
                    out.push(",".into());
                }
                out.push("over".into());
                out.extend(den.clone());
                if den.len() > 1 {
                    out.push(",".into());
                }
                out
            }
            "sqrt" => {
                // Optional [n] index.
                let mut index = None;
                if self.peek() == Some(&Tok::Ch('[')) {
                    self.pos += 1;
                    let mut idx = String::new();
                    while let Some(t) = self.next() {
                        match t {
                            Tok::Ch(']') => break,
                            Tok::Num(n) => idx.push_str(&n),
                            Tok::Ch(c) => idx.push(c),
                            _ => {}
                        }
                    }
                    index = Some(idx);
                }
                let body = self.arg();
                let mut out = vec![match index {
                    Some(i) => format!("the {} root of", ordinal_root(&i)),
                    None => "the square root of".into(),
                }];
                let long = body.len() > 1;
                out.extend(body);
                if long {
                    out.push(",".into());
                }
                out
            }
            "sum" | "prod" | "int" | "iint" | "oint" | "bigcup" | "bigcap" => {
                let what = match name {
                    "sum" => "the sum",
                    "prod" => "the product",
                    "bigcup" => "the union",
                    "bigcap" => "the intersection",
                    "oint" => "the contour integral",
                    "iint" => "the double integral",
                    _ => "the integral",
                };
                let (lo, hi) = self.limits();
                let mut out = vec![what.to_string()];
                if !lo.is_empty() {
                    out.push("from".into());
                    out.extend(lo);
                }
                if !hi.is_empty() {
                    out.push("to".into());
                    out.extend(hi);
                }
                out.push("of".into());
                out
            }
            "lim" => {
                let was = self.in_limit;
                self.in_limit = true;
                let (lo, _) = self.limits();
                self.in_limit = was;
                let mut out = vec!["the limit".to_string()];
                if !lo.is_empty() {
                    out.push("as".into());
                    out.extend(lo);
                }
                out.push("of".into());
                out
            }
            "text" | "textrm" | "textit" | "textbf" | "mbox" | "operatorname" | "mathrm"
            | "mathit" | "mathbf" | "boldsymbol" | "mathsf" | "mathtt" | "mathcal" | "emph" => {
                let t = self.text_arg();
                vec![t]
            }
            "mathbb" => {
                let t = self.text_arg();
                w(match t.as_str() {
                    "R" => "the real numbers",
                    "N" => "the natural numbers",
                    "Z" => "the integers",
                    "Q" => "the rationals",
                    "C" => "the complex numbers",
                    other => return vec![other.to_string()],
                })
            }
            "hat" | "bar" | "overline" | "vec" | "dot" | "ddot" | "tilde" | "widehat"
            | "overrightarrow" => {
                let body = self.arg();
                let mark = match name {
                    "hat" | "widehat" => "hat",
                    "bar" | "overline" => "bar",
                    "dot" => "dot",
                    "ddot" => "double dot",
                    "tilde" => "tilde",
                    _ => {
                        let mut out = vec!["vector".to_string()];
                        out.extend(body);
                        return out;
                    }
                };
                let mut out = body;
                out.push(mark.into());
                out
            }
            "binom" | "choose" => {
                let n = self.arg();
                let k = self.arg();
                let mut out = n;
                out.push("choose".into());
                out.extend(k);
                out
            }
            other => match command_word(other, self.in_limit) {
                Some(word) => w(word),
                None => w(other),
            },
        }
    }
}

fn power_words(sup: &[String]) -> Vec<String> {
    let joined = sup.join(" ");
    match joined.as_str() {
        "" => vec![],
        "2" => vec!["squared".into()],
        "3" => vec!["cubed".into()],
        "negative 1" => vec!["inverse".into()],
        "T" => vec!["transpose".into()],
        "degrees" => vec!["degrees".into()],
        "prime" => vec!["prime".into()],
        _ => {
            let mut out = vec!["to the power of".to_string()];
            out.extend(sup.iter().cloned());
            if sup.len() > 1 {
                out.push(",".into());
            }
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simple_powers() {
        assert_eq!(speakable("$x^2$"), "x squared");
        assert_eq!(speakable("$E = mc^2$"), "E equals m c squared");
        assert_eq!(speakable("$a^{n+1}$"), "a to the power of n plus 1");
        assert_eq!(speakable("$f^{-1}(x)$"), "f inverse of x");
    }

    #[test]
    fn fractions_roots_and_sums() {
        assert_eq!(speakable(r"$\frac{1}{2}$"), "one half");
        assert_eq!(speakable(r"$\frac{a}{b}$"), "a over b");
        assert_eq!(
            speakable(r"$\frac{a+b}{c}$"),
            "the fraction a plus b, over c"
        );
        assert_eq!(speakable(r"$\sqrt{x}$"), "the square root of x");
        assert_eq!(speakable(r"$\sqrt[3]{8}$"), "the cube root of 8");
        assert_eq!(
            speakable(r"$$\sum_{i=1}^{n} x_i$$"),
            "the sum from i equals 1 to n of x sub i"
        );
        assert_eq!(
            speakable(r"\(\lim_{x \to 0} \frac{\sin x}{x} = 1\)"),
            "the limit as x approaches 0 of the fraction sine x, over x equals 1"
        );
    }

    #[test]
    fn greek_and_relations() {
        assert_eq!(
            speakable(r"$\alpha \leq \beta$"),
            "alpha is less than or equal to beta"
        );
        assert_eq!(speakable(r"$2\pi r$"), "2 pi r");
        assert_eq!(speakable(r"$x \in \mathbb{R}$"), "x in the real numbers");
        assert_eq!(speakable(r"$-3 + x$"), "negative 3 plus x");
    }

    #[test]
    fn money_is_not_maths() {
        assert_eq!(
            speakable("It costs $5 and $10 now."),
            "It costs $5 and $10 now."
        );
    }

    #[test]
    fn markdown_is_stripped() {
        let md = "## Newton's laws\n\nThe **first** law says _inertia_ matters.\n\n- Objects at rest\n- Objects in motion\n\nSee [the docs](https://example.com) or https://example.com.";
        assert_eq!(
            speakable(md),
            "Newton's laws. The first law says inertia matters. Objects at rest. Objects in motion. See the docs or a link."
        );
    }

    #[test]
    fn code_is_not_read_out() {
        let md = "Try this:\n\n```python\nprint(x**2)\n```\n\nThen call `snake_case` with e.g. 3.";
        assert_eq!(
            speakable(md),
            "Try this: See the code on screen. Then call snake case with for example 3."
        );
    }

    #[test]
    fn multiline_display_math() {
        let md = "So\n$$\nx = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}\n$$\nwhich is the formula.";
        assert_eq!(
            speakable(md),
            "So x equals the fraction negative b plus or minus the square root of b squared minus 4 a c, over 2 a. which is the formula."
        );
    }

    #[test]
    fn unicode_symbols_and_tables() {
        assert_eq!(
            speakable("a → b, x ≤ 3, 90°"),
            "a to b, x is less than or equal to 3, 90 degrees"
        );
        assert_eq!(
            speakable("| Name | Value |\n|---|---|\n| g | 9.8 |"),
            "Name, Value. g, 9.8."
        );
    }
}
