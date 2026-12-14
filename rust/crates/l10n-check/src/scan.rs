//! Finds the `tr` family's calls in Rust source and reads their English string literals.

use cornermark_l10n::CONTEXT_SEPARATOR;

/// A string the code uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Use {
    /// `tr`, `tr_args`, `tr_key`; with a context, `key` is `English##context`.
    Text { key: String },
    /// `tr_plural`, `tr_plural_args`: keyed by the English `other` form.
    Plural { one: String, other: String },
}

impl Use {
    /// The catalog key.
    pub fn key(&self) -> &str {
        match self {
            Use::Text { key } => key,
            Use::Plural { other, .. } => other,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Ident(String),
    Str(String),
    Punct(char),
    /// Any other literal (numbers, chars).
    Other,
}

/// Every call of the `tr` family in `text`, with its 1-based line: the string it uses, or why
/// its English could not be read.
pub fn scan(text: &str) -> Vec<(usize, Result<Use, String>)> {
    let tokens = lex(text);
    let mut out = Vec::new();
    for i in 0..tokens.len() {
        let (line, Token::Ident(name)) = &tokens[i] else { continue };
        let literals = match name.as_str() {
            "tr" | "tr_args" | "tr_key" => 1,
            "tr_ctx" | "tr_ctx_args" | "tr_key_ctx" | "tr_plural" | "tr_plural_args" => 2,
            _ => continue,
        };
        // A call: `name(`, not a definition (`fn tr(`) or a method (`.tr(`).
        if tokens.get(i + 1).map(|t| &t.1) != Some(&Token::Punct('(')) {
            continue;
        }
        if i > 0 && matches!(&tokens[i - 1].1, Token::Ident(k) if k == "fn") || i > 0 && tokens[i - 1].1 == Token::Punct('.') {
            continue;
        }
        let mut args = Vec::new();
        let mut j = i + 2;
        let mut ok = true;
        for n in 0..literals {
            if n > 0 {
                if tokens.get(j).map(|t| &t.1) != Some(&Token::Punct(',')) {
                    ok = false;
                    break;
                }
                j += 1;
            }
            match tokens.get(j).map(|t| &t.1) {
                Some(Token::Str(s)) => args.push(s.clone()),
                _ => {
                    ok = false;
                    break;
                }
            }
            j += 1;
            // The literal must be the whole argument.
            if !matches!(tokens.get(j).map(|t| &t.1), Some(Token::Punct(',' | ')'))) {
                ok = false;
                break;
            }
        }
        if !ok {
            out.push((*line, Err(format!("a {name} call whose English is not a string literal"))));
            continue;
        }
        let found = match name.as_str() {
            "tr" | "tr_args" | "tr_key" => Use::Text { key: args.remove(0) },
            "tr_ctx" | "tr_ctx_args" | "tr_key_ctx" => Use::Text { key: format!("{}{CONTEXT_SEPARATOR}{}", args[0], args[1]) },
            _ => Use::Plural { one: args[0].clone(), other: args[1].clone() },
        };
        out.push((*line, Ok(found)));
    }
    out
}

/// A small Rust lexer: identifiers, string literals (decoded), punctuation; comments skipped.
fn lex(text: &str) -> Vec<(usize, Token)> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut line = 1;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\n' {
            line += 1;
            i += 1;
        } else if c.is_whitespace() {
            i += 1;
        } else if c == '/' && chars.get(i + 1) == Some(&'/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
        } else if c == '/' && chars.get(i + 1) == Some(&'*') {
            let mut depth = 0;
            while i < chars.len() {
                if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
                    depth += 1;
                    i += 2;
                } else if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    if chars[i] == '\n' {
                        line += 1;
                    }
                    i += 1;
                }
            }
        } else if let Some((s, next, lines)) = raw_string(&chars, i) {
            out.push((line, Token::Str(s)));
            line += lines;
            i = next;
        } else if c == '"' || (c == 'b' && chars.get(i + 1) == Some(&'"')) {
            let start_line = line;
            i += if c == 'b' { 2 } else { 1 };
            let mut s = String::new();
            while i < chars.len() && chars[i] != '"' {
                if chars[i] == '\\' {
                    i += 1;
                    match chars.get(i) {
                        Some('n') => s.push('\n'),
                        Some('t') => s.push('\t'),
                        Some('r') => s.push('\r'),
                        Some('0') => s.push('\0'),
                        Some('u') => {
                            let close = chars[i..].iter().position(|&c| c == '}').map_or(chars.len(), |p| i + p);
                            let hex: String = chars[(i + 2).min(close)..close].iter().collect();
                            if let Some(ch) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                                s.push(ch);
                            }
                            i = close;
                        }
                        Some('\n') => {
                            // A line continuation: skip the newline and the next line's indentation.
                            line += 1;
                            while chars.get(i + 1).is_some_and(|c| c.is_whitespace()) {
                                if chars[i + 1] == '\n' {
                                    line += 1;
                                }
                                i += 1;
                            }
                        }
                        Some(&other) => s.push(other),
                        None => {}
                    }
                } else {
                    if chars[i] == '\n' {
                        line += 1;
                    }
                    s.push(chars[i]);
                }
                i += 1;
            }
            i += 1;
            out.push((start_line, Token::Str(s)));
        } else if c == '\'' {
            // A char literal ('a', '\n', '\u{..}') or a lifetime ('a).
            let close = if chars.get(i + 1) == Some(&'\\') {
                chars[i + 2..].iter().position(|&c| c == '\'').map(|p| i + 2 + p)
            } else if chars.get(i + 2) == Some(&'\'') {
                Some(i + 2)
            } else {
                None
            };
            match close {
                Some(end) => {
                    out.push((line, Token::Other));
                    i = end + 1;
                }
                None => i += 1,
            }
        } else if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            out.push((line, Token::Ident(chars[start..i].iter().collect())));
        } else if c.is_ascii_digit() {
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_' || chars[i] == '.') {
                i += 1;
            }
            out.push((line, Token::Other));
        } else {
            out.push((line, Token::Punct(c)));
            i += 1;
        }
    }
    out
}

/// A raw string at `i` (`r"…"`, `r#"…"#`, `br"…"`): its text, the index after it, and the
/// newlines inside.
fn raw_string(chars: &[char], i: usize) -> Option<(String, usize, usize)> {
    let mut j = i;
    if chars.get(j) == Some(&'b') {
        j += 1;
    }
    if chars.get(j) != Some(&'r') {
        return None;
    }
    // Not the tail of an identifier such as `for`.
    if i > 0 && (chars[i - 1].is_alphanumeric() || chars[i - 1] == '_') {
        return None;
    }
    j += 1;
    let mut hashes = 0;
    while chars.get(j) == Some(&'#') {
        hashes += 1;
        j += 1;
    }
    if chars.get(j) != Some(&'"') {
        return None;
    }
    j += 1;
    let start = j;
    while j < chars.len() {
        if chars[j] == '"' && (0..hashes).all(|h| chars.get(j + 1 + h) == Some(&'#')) {
            let s: String = chars[start..j].iter().collect();
            let lines = s.matches('\n').count();
            return Some((s, j + 1 + hashes, lines));
        }
        j += 1;
    }
    None
}
