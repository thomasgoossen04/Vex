//! Syntax highlighting for the docs page, driven by the compiler's own lexer so it always matches the
//! language. Comments are not tokens, so the text between tokens is classified by its first characters.

use crate::diagnostics::Diagnostics;
use crate::lexer;
use crate::span::FileId;
use crate::token::TokenKind;

/// A highlighted run of source text: its CSS class (`None` for plain text) and an optional link target.
#[derive(Clone, Debug, PartialEq)]
pub struct Seg {
    pub class: Option<&'static str>,
    pub text: String,
    pub href: Option<String>,
}

/// Identifiers that act as keywords without being reserved by the lexer.
const CONTEXTUAL_KEYWORDS: &[&str] = &["interface", "attribute", "context", "parallel", "scope", "spawn", "reduce", "ctx", "clib", "gc", "safe"];

/// Built-in type names.
const PRIMITIVES: &[&str] = &[
    "void", "bool", "int", "uint", "i8", "i16", "i32", "i64", "u8", "u16", "u32", "u64", "isize", "usize", "f32", "f64", "string", "char", "Arena", "Pool",
    "Handle", "Job", "Mutex", "atomic",
];

/// Splits `text` into highlighted segments. `link` maps a dotted name path (`io.Writer`) to a link target;
/// it is tried for the longest path first, then for shorter prefixes.
pub fn segments(text: &str, link: &dyn Fn(&[&str]) -> Option<String>) -> Vec<Seg> {
    let mut diags = Diagnostics::default();
    let tokens = lexer::lex(FileId(0), text, &mut diags);
    let mut out: Vec<Seg> = Vec::new();
    let mut pos = 0usize;
    let mut i = 0usize;
    let push = |out: &mut Vec<Seg>, class: Option<&'static str>, s: &str, href: Option<String>| {
        if s.is_empty() {
            return;
        }
        if let Some(last) = out.last_mut()
            && last.class == class
            && last.href.is_none()
            && href.is_none()
        {
            last.text.push_str(s);
            return;
        }
        out.push(Seg { class, text: s.to_string(), href });
    };
    let gap = |out: &mut Vec<Seg>, s: &str| {
        // Whitespace and comments between tokens; split so the whitespace stays unclassified.
        let mut rest = s;
        while !rest.is_empty() {
            let ws = rest.len() - rest.trim_start().len();
            push(out, None, &rest[..ws], None);
            rest = &rest[ws..];
            if rest.is_empty() {
                break;
            }
            let end = if rest.starts_with("/*") {
                rest.find("*/").map(|e| e + 2).unwrap_or(rest.len())
            } else {
                rest.find('\n').unwrap_or(rest.len())
            };
            let class = if rest.starts_with("//") || rest.starts_with("/*") { Some("c") } else { None };
            push(out, class, &rest[..end], None);
            rest = &rest[end..];
        }
    };
    while i < tokens.len() {
        let tok = &tokens[i];
        if tok.kind == TokenKind::Eof {
            break;
        }
        let (start, end) = (tok.span.start as usize, tok.span.end as usize);
        if start < pos || end > text.len() {
            i += 1;
            continue;
        }
        gap(&mut out, &text[pos..start]);
        let slice = &text[start..end];
        match &tok.kind {
            TokenKind::Ident(name) => {
                // Gather a dotted path `a.b.C` and link its longest resolvable prefix.
                let mut j = i;
                let mut names = vec![name.as_str()];
                while j + 2 < tokens.len()
                    && tokens[j + 1].kind == TokenKind::Dot
                    && let TokenKind::Ident(n) = &tokens[j + 2].kind
                {
                    names.push(n.as_str());
                    j += 2;
                }
                let mut linked = 0usize;
                for n in (1..=names.len()).rev() {
                    if let Some(href) = link(&names[..n]) {
                        let last = &tokens[i + 2 * (n - 1)];
                        let class = ident_class(names[n - 1], tokens.get(i + 2 * n - 1).map(|t| &t.kind));
                        push(&mut out, class, &text[start..last.span.end as usize], Some(href));
                        pos = last.span.end as usize;
                        i += 2 * (n - 1) + 1;
                        linked = n;
                        break;
                    }
                }
                if linked > 0 {
                    continue;
                }
                push(&mut out, ident_class(name, tokens.get(i + 1).map(|t| &t.kind)), slice, None);
            }
            TokenKind::At => {
                // `@name` (attribute uses and built-ins) as one segment.
                if let Some(next) = tokens.get(i + 1)
                    && matches!(next.kind, TokenKind::Ident(_))
                    && next.span.start as usize == end
                {
                    push(&mut out, Some("a"), &text[start..next.span.end as usize], None);
                    pos = next.span.end as usize;
                    i += 2;
                    continue;
                }
                push(&mut out, Some("a"), slice, None);
            }
            TokenKind::Int(_) | TokenKind::Float(_) => push(&mut out, Some("n"), slice, None),
            TokenKind::Str(_) | TokenKind::Char(_) => push(&mut out, Some("s"), slice, None),
            TokenKind::DocComment(_) => push(&mut out, Some("d"), slice, None),
            TokenKind::KwTrue | TokenKind::KwFalse | TokenKind::KwNull => push(&mut out, Some("l"), slice, None),
            k if is_keyword(k) => push(&mut out, Some("k"), slice, None),
            _ => push(&mut out, Some("p"), slice, None),
        }
        pos = end;
        i += 1;
    }
    if pos < text.len() {
        gap(&mut out, &text[pos..]);
    }
    out
}

/// Every reserved word except the literals `true` / `false` / `null` (highlighted as literals before this
/// check). Derived from the lexer's keyword table, so a new keyword is highlighted without a second list.
fn is_keyword(k: &TokenKind) -> bool {
    !matches!(k, TokenKind::KwTrue | TokenKind::KwFalse | TokenKind::KwNull) && TokenKind::keyword(k.symbol()).as_ref() == Some(k)
}

fn ident_class(name: &str, next: Option<&TokenKind>) -> Option<&'static str> {
    if CONTEXTUAL_KEYWORDS.contains(&name) {
        Some("k")
    } else if PRIMITIVES.contains(&name) || name.starts_with(|c: char| c.is_ascii_uppercase()) {
        Some("t")
    } else if next == Some(&TokenKind::LParen) {
        Some("f")
    } else {
        None
    }
}

/// HTML-escapes `s` for text and attribute values.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

fn seg_html(out: &mut String, class: Option<&str>, text: &str, href: Option<&str>) {
    if text.is_empty() {
        return;
    }
    let text = escape(text);
    match (href, class) {
        (Some(h), Some(c)) => out.push_str(&format!("<a class=\"{c}\" href=\"#{}\">{text}</a>", escape(h))),
        (Some(h), None) => out.push_str(&format!("<a href=\"#{}\">{text}</a>", escape(h))),
        (None, Some(c)) => out.push_str(&format!("<span class=\"{c}\">{text}</span>")),
        (None, None) => out.push_str(&text),
    }
}

/// Highlighted HTML for inline use (signatures, code blocks).
pub fn to_html(segs: &[Seg]) -> String {
    let mut out = String::new();
    for s in segs {
        seg_html(&mut out, s.class, &s.text, s.href.as_deref());
    }
    out
}

/// Highlighted HTML with one `<span class="line" data-n="N">` per source line (for the source view);
/// segments spanning several lines are split so every line is balanced.
pub fn to_html_lines(segs: &[Seg]) -> String {
    let mut out = String::new();
    let mut n = 1u32;
    out.push_str("<span class=\"line\" data-n=\"1\">");
    for s in segs {
        let mut parts = s.text.split('\n').peekable();
        while let Some(part) = parts.next() {
            seg_html(&mut out, s.class, part, s.href.as_deref());
            if parts.peek().is_some() {
                n += 1;
                out.push_str(&format!("</span>\n<span class=\"line\" data-n=\"{n}\">"));
            }
        }
    }
    out.push_str("</span>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every reserved word is highlighted as a keyword (or a literal), including newly added ones.
    #[test]
    fn every_reserved_word_is_highlighted() {
        let words = ["module", "import", "pub", "mut", "struct", "if", "else", "while", "return", "defer", "break", "continue", "as", "var", "self", "enum", "match", "for", "in", "test", "assert", "panic", "fn", "try", "catch"];
        for w in words {
            assert!(TokenKind::keyword(w).is_some(), "`{w}` is not a lexer keyword");
            let segs = segments(w, &|_| None);
            assert_eq!(segs.iter().find(|s| s.text == w).and_then(|s| s.class), Some("k"), "`{w}` not highlighted as a keyword");
        }
        let segs = segments("true", &|_| None);
        assert_eq!(segs.iter().find(|s| s.text == "true").and_then(|s| s.class), Some("l"));
    }
}
