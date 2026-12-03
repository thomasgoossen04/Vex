//! Lossless token-stream formatter for Vex source files (`.vx`).
//!
//! Preserves comments, blank lines (collapsing consecutive blanks to one), and raw literal
//! spellings while normalizing indentation, horizontal spacing, and trailing whitespace.
//! Works on incomplete or syntactically invalid code so LSP `onTypeFormatting` stays reliable
//! mid-edit.

use crate::span::SourceFile;

/// Indentation settings for the Vex source formatter (defaults to 4 spaces).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FormatOptions {
    pub indent_size: usize,
    pub insert_spaces: bool,
}

impl Default for FormatOptions {
    fn default() -> Self {
        Self { indent_size: 4, insert_spaces: true }
    }
}

impl FormatOptions {
    fn indent(&self, level: usize) -> String {
        if self.insert_spaces {
            " ".repeat(level * self.indent_size)
        } else {
            "\t".repeat(level)
        }
    }
}

/// A line-scoped text edit returned by range and on-type formatting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineEdit {
    pub line: u32,
    pub new_text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Punct {
    LParen,
    RParen,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Semi,
    Comma,
    Dot,
    DotDot,
    Colon,
    At,
    FatArrow,
    Arrow,
    Question,
    QuestionQuestion,
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Amp,
    Pipe,
    Caret,
    Tilde,
    Bang,
    Shl,
    Shr,
    AmpAmp,
    PipePipe,
    EqEq,
    BangEq,
    Lt,
    Le,
    Gt,
    Ge,
    Eq,
    PlusEq,
    MinusEq,
    StarEq,
    SlashEq,
    PercentEq,
    AmpEq,
    PipeEq,
    CaretEq,
    ShlEq,
    ShrEq,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ItemKind {
    Ident,
    Literal,
    Punct(Punct),
    LineComment,
    BlockComment,
    Other,
}

#[derive(Clone, Copy, Debug)]
struct Item<'a> {
    kind: ItemKind,
    text: &'a str,
    start: usize,
    end: usize,
}

impl<'a> Item<'a> {
    fn is_comment(&self) -> bool {
        matches!(self.kind, ItemKind::LineComment | ItemKind::BlockComment)
    }

    fn is_punct(&self, p: Punct) -> bool {
        self.kind == ItemKind::Punct(p)
    }

    fn is_kw(&self, kw: &str) -> bool {
        self.kind == ItemKind::Ident && self.text == kw
    }
}

#[derive(Clone, Copy, Debug)]
struct OpenFrame {
    base_indent: usize,
    body_indent: usize,
}

/// Formats an entire Vex source file according to `options`.
pub fn format_source(src: &str, options: FormatOptions) -> String {
    let raw_lines: Vec<&str> = split_lines_lossless(src);
    let (formatted_lines, _) = format_all_lines(&raw_lines, options);

    // Strip leading/trailing blank lines and collapse consecutive blank lines to 1.
    let mut out_lines: Vec<String> = Vec::with_capacity(formatted_lines.len());
    let mut prev_blank = true;
    for line in formatted_lines {
        if line.is_empty() {
            if !prev_blank {
                out_lines.push(String::new());
                prev_blank = true;
            }
        } else {
            out_lines.push(line);
            prev_blank = false;
        }
    }
    while out_lines.last().is_some_and(String::is_empty) {
        out_lines.pop();
    }
    if out_lines.is_empty() {
        return String::new();
    }
    let mut result = out_lines.join("\n");
    result.push('\n');
    result
}

/// Computes per-line replacement edits for lines overlapping `[start_line, end_line]` (inclusive).
pub fn format_range(src: &str, start_line: u32, end_line: u32, options: FormatOptions) -> Vec<LineEdit> {
    let raw_lines: Vec<&str> = split_lines_lossless(src);
    let (formatted_lines, _) = format_all_lines(&raw_lines, options);
    let mut edits = Vec::new();
    let start = (start_line as usize).min(raw_lines.len());
    let end = (end_line as usize).min(raw_lines.len().saturating_sub(1));
    if start > end || raw_lines.is_empty() {
        return edits;
    }
    for i in start..=end {
        let orig = raw_lines[i];
        let fmt = &formatted_lines[i];
        if orig != fmt.as_str() {
            edits.push(LineEdit { line: i as u32, new_text: fmt.clone() });
        }
    }
    edits
}

/// Computes minimal per-line edits when the user types a trigger character (`\n`, `}`, `;`, `)`, `]`).
pub fn format_on_type(src: &str, line: u32, ch: &str, options: FormatOptions) -> Vec<LineEdit> {
    let raw_lines: Vec<&str> = split_lines_lossless(src);
    if raw_lines.is_empty() {
        return Vec::new();
    }
    let (formatted_lines, line_indents) = format_all_lines(&raw_lines, options);
    let line_idx = (line as usize).min(raw_lines.len() - 1);
    let mut targets: Vec<usize> = Vec::new();

    if ch == "\n" {
        if line_idx > 0 {
            targets.push(line_idx - 1);
        }
        targets.push(line_idx);
        if line_idx + 1 < raw_lines.len() && line_starts_with_closer(raw_lines[line_idx + 1]) {
            targets.push(line_idx + 1);
        }
    } else {
        targets.push(line_idx);
    }

    let mut edits = Vec::new();
    for idx in targets {
        let orig = raw_lines[idx];
        let desired = if ch == "\n" && idx == line_idx && orig.trim().is_empty() {
            // Keep the cursor's newly created blank line indented to the block's expected column.
            options.indent(line_indents[idx])
        } else {
            formatted_lines[idx].clone()
        };
        if orig != desired.as_str() {
            edits.push(LineEdit { line: idx as u32, new_text: desired });
        }
    }
    edits
}

/// Returns the LSP range covering the entire document (from `(0, 0)` to EOF).
pub fn full_document_end(src: &str) -> (u32, u32) {
    let sf = SourceFile::new(String::new(), src.to_string());
    sf.offset_to_line_col_utf16(src.len() as u32)
}

fn split_lines_lossless(src: &str) -> Vec<&str> {
    if src.is_empty() {
        return Vec::new();
    }
    src.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect()
}

fn line_starts_with_closer(line: &str) -> bool {
    matches!(line.trim_start().as_bytes().first(), Some(b'}' | b')' | b']'))
}

fn format_all_lines(raw_lines: &[&str], options: FormatOptions) -> (Vec<String>, Vec<usize>) {
    let mut formatted = Vec::with_capacity(raw_lines.len());
    let mut indents = Vec::with_capacity(raw_lines.len());
    let mut stack: Vec<OpenFrame> = Vec::new();
    let mut in_block_comment = false;

    for &raw in raw_lines {
        if in_block_comment {
            let trimmed_end = raw.trim_end_matches([' ', '\t']);
            formatted.push(trimmed_end.to_string());
            indents.push(stack.last().map_or(0, |f| f.body_indent));
            if raw.contains("*/") {
                in_block_comment = false;
            }
            continue;
        }

        let (items, opens_multiline_comment) = scan_line(raw);
        if items.is_empty() {
            let expected = stack.last().map_or(0, |f| f.body_indent);
            formatted.push(String::new());
            indents.push(expected);
            if opens_multiline_comment {
                in_block_comment = true;
            }
            continue;
        }

        // Count leading closing delimiters (`}`, `)`, `]`) on this line.
        let mut leading_closers = 0usize;
        for it in &items {
            if matches!(it.kind, ItemKind::Punct(Punct::RBrace | Punct::RParen | Punct::RBracket)) {
                leading_closers += 1;
            } else {
                break;
            }
        }

        let mut line_indent = stack.last().map_or(0, |f| f.body_indent);
        for _ in 0..leading_closers {
            if let Some(frame) = stack.pop() {
                line_indent = frame.base_indent;
            }
        }

        // Update stack with the remaining tokens on this line.
        for it in &items[leading_closers..] {
            match it.kind {
                ItemKind::Punct(Punct::LBrace | Punct::LParen | Punct::LBracket) => {
                    stack.push(OpenFrame { base_indent: line_indent, body_indent: line_indent + 1 });
                }
                ItemKind::Punct(Punct::RBrace | Punct::RParen | Punct::RBracket) => {
                    stack.pop();
                }
                _ => {}
            }
        }

        let mut line_out = options.indent(line_indent);
        line_out.push_str(&format_line_items(&items));
        formatted.push(line_out);
        indents.push(line_indent);

        if opens_multiline_comment {
            in_block_comment = true;
        }
    }

    (formatted, indents)
}

/// Scans a single source line into lossless items. Returns `(items, unterminated_block_comment)`.
fn scan_line(line: &str) -> (Vec<Item<'_>>, bool) {
    let bytes = line.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut items = Vec::new();
    let mut unterminated_comment = false;

    while i < len {
        let c = bytes[i];
        if c == b' ' || c == b'\t' || c == b'\r' {
            i += 1;
            continue;
        }
        let start = i;
        if c == b'/' && i + 1 < len && bytes[i + 1] == b'/' {
            let text = line[start..].trim_end_matches([' ', '\t']);
            items.push(Item { kind: ItemKind::LineComment, text, start, end: start + text.len() });
            break;
        }
        if c == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            i += 2;
            let mut closed = false;
            while i + 1 < len {
                if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    i += 2;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                i = len;
                unterminated_comment = true;
            }
            let text = line[start..i].trim_end_matches([' ', '\t']);
            items.push(Item { kind: ItemKind::BlockComment, text, start, end: i });
            continue;
        }
        if c.is_ascii_alphabetic() || c == b'_' {
            i += 1;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            items.push(Item { kind: ItemKind::Ident, text: &line[start..i], start, end: i });
            continue;
        }
        if c.is_ascii_digit() {
            if c == b'0' && i + 1 < len && matches!(bytes[i + 1], b'x' | b'X' | b'b' | b'B') {
                i += 2;
                while i < len && (bytes[i].is_ascii_hexdigit() || bytes[i] == b'_') {
                    i += 1;
                }
            } else {
                i += 1;
                while i < len && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
                    i += 1;
                }
                if i + 1 < len && bytes[i] == b'.' && bytes[i + 1] != b'.' && bytes[i + 1].is_ascii_digit() {
                    i += 1;
                    while i < len && (bytes[i].is_ascii_digit() || bytes[i] == b'_') {
                        i += 1;
                    }
                }
                if i + 1 < len
                    && matches!(bytes[i], b'e' | b'E')
                    && (bytes[i + 1].is_ascii_digit()
                        || (i + 2 < len && matches!(bytes[i + 1], b'+' | b'-') && bytes[i + 2].is_ascii_digit()))
                {
                    i += 2;
                    while i < len && bytes[i].is_ascii_digit() {
                        i += 1;
                    }
                }
                if i < len && bytes[i] == b'f' {
                    i += 1;
                }
            }
            items.push(Item { kind: ItemKind::Literal, text: &line[start..i], start, end: i });
            continue;
        }
        if c == b'"' || c == b'\'' {
            let quote = c;
            i += 1;
            while i < len {
                if bytes[i] == b'\\' && i + 1 < len {
                    i += 2;
                } else if bytes[i] == quote {
                    i += 1;
                    break;
                } else {
                    i += 1;
                }
            }
            items.push(Item { kind: ItemKind::Literal, text: &line[start..i], start, end: i });
            continue;
        }

        let b0 = bytes[i];
        let b1 = bytes.get(i + 1).copied().unwrap_or(0);
        let b2 = bytes.get(i + 2).copied().unwrap_or(0);
        let punct = match [b0, b1, b2] {
            [b'<', b'<', b'='] => Some((Punct::ShlEq, 3)),
            [b'>', b'>', b'='] => Some((Punct::ShrEq, 3)),
            [b'?', b'?', _] => Some((Punct::QuestionQuestion, 2)),
            [b'<', b'<', _] => Some((Punct::Shl, 2)),
            [b'>', b'>', _] => Some((Punct::Shr, 2)),
            [b'&', b'&', _] => Some((Punct::AmpAmp, 2)),
            [b'|', b'|', _] => Some((Punct::PipePipe, 2)),
            [b'=', b'=', _] => Some((Punct::EqEq, 2)),
            [b'=', b'>', _] => Some((Punct::FatArrow, 2)),
            [b'.', b'.', _] => Some((Punct::DotDot, 2)),
            [b'!', b'=', _] => Some((Punct::BangEq, 2)),
            [b'<', b'=', _] => Some((Punct::Le, 2)),
            [b'>', b'=', _] => Some((Punct::Ge, 2)),
            [b'+', b'=', _] => Some((Punct::PlusEq, 2)),
            [b'-', b'=', _] => Some((Punct::MinusEq, 2)),
            [b'-', b'>', _] => Some((Punct::Arrow, 2)),
            [b'*', b'=', _] => Some((Punct::StarEq, 2)),
            [b'/', b'=', _] => Some((Punct::SlashEq, 2)),
            [b'%', b'=', _] => Some((Punct::PercentEq, 2)),
            [b'&', b'=', _] => Some((Punct::AmpEq, 2)),
            [b'|', b'=', _] => Some((Punct::PipeEq, 2)),
            [b'^', b'=', _] => Some((Punct::CaretEq, 2)),
            [b'@', _, _] => Some((Punct::At, 1)),
            [b'(', _, _] => Some((Punct::LParen, 1)),
            [b')', _, _] => Some((Punct::RParen, 1)),
            [b'{', _, _] => Some((Punct::LBrace, 1)),
            [b'}', _, _] => Some((Punct::RBrace, 1)),
            [b'[', _, _] => Some((Punct::LBracket, 1)),
            [b']', _, _] => Some((Punct::RBracket, 1)),
            [b';', _, _] => Some((Punct::Semi, 1)),
            [b',', _, _] => Some((Punct::Comma, 1)),
            [b'.', _, _] => Some((Punct::Dot, 1)),
            [b':', _, _] => Some((Punct::Colon, 1)),
            [b'?', _, _] => Some((Punct::Question, 1)),
            [b'+', _, _] => Some((Punct::Plus, 1)),
            [b'-', _, _] => Some((Punct::Minus, 1)),
            [b'*', _, _] => Some((Punct::Star, 1)),
            [b'/', _, _] => Some((Punct::Slash, 1)),
            [b'%', _, _] => Some((Punct::Percent, 1)),
            [b'&', _, _] => Some((Punct::Amp, 1)),
            [b'|', _, _] => Some((Punct::Pipe, 1)),
            [b'^', _, _] => Some((Punct::Caret, 1)),
            [b'~', _, _] => Some((Punct::Tilde, 1)),
            [b'!', _, _] => Some((Punct::Bang, 1)),
            [b'<', _, _] => Some((Punct::Lt, 1)),
            [b'>', _, _] => Some((Punct::Gt, 1)),
            [b'=', _, _] => Some((Punct::Eq, 1)),
            _ => None,
        };
        if let Some((p, n)) = punct {
            i += n;
            items.push(Item { kind: ItemKind::Punct(p), text: &line[start..i], start, end: i });
        } else {
            let ch_len = line[i..].chars().next().map_or(1, char::len_utf8);
            i += ch_len;
            items.push(Item { kind: ItemKind::Other, text: &line[start..i], start, end: i });
        }
    }

    (items, unterminated_comment)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    Normal,
    GenericOpen,
    GenericClose,
    UnaryOp,
    PtrStar,
    ImportWildcard,
    InheritColon,
}

fn classify_roles(items: &[Item<'_>]) -> Vec<Role> {
    let n = items.len();
    let mut roles = vec![Role::Normal; n];

    // 1. Identify generic `<...>` pairs.
    for i in 0..n {
        if items[i].is_punct(Punct::Lt)
            && roles[i] == Role::Normal
            && let Some(close) = match_generic_angles(items, i)
        {
            roles[i] = Role::GenericOpen;
            roles[close] = Role::GenericClose;
        }
    }

    // 2. Identify struct inheritance `:` (`struct Foo : Bar`).
    let mut saw_struct = false;
    let mut saw_lbrace_after_struct = false;
    for i in 0..n {
        if items[i].is_kw("struct") {
            saw_struct = true;
            saw_lbrace_after_struct = false;
        } else if saw_struct && items[i].is_punct(Punct::LBrace) {
            saw_lbrace_after_struct = true;
        } else if saw_struct && !saw_lbrace_after_struct && items[i].is_punct(Punct::Colon) {
            // Ignore `:` inside `<T: Bound>`.
            let inside_generic = (0..i).rev().any(|k| roles[k] == Role::GenericOpen)
                && (i + 1..n).any(|k| roles[k] == Role::GenericClose);
            if !inside_generic {
                roles[i] = Role::InheritColon;
            }
        }
    }

    // 3. Identify unary ops (`-`, `+`, `&`, `*`, `!`, `~`), pointer `*`, and import wildcard `*`.
    for i in 0..n {
        let prev = prev_code_idx(items, i);
        let next = next_code_idx(items, i);
        match items[i].kind {
            ItemKind::Punct(Punct::Bang | Punct::Tilde) => {
                roles[i] = Role::UnaryOp;
            }
            ItemKind::Punct(Punct::Minus | Punct::Plus | Punct::Amp) => {
                if is_unary_context(items, prev, &roles) {
                    roles[i] = Role::UnaryOp;
                }
            }
            ItemKind::Punct(Punct::Star) => {
                if let Some(pi) = prev
                    && items[pi].is_punct(Punct::Dot)
                {
                    roles[i] = Role::ImportWildcard;
                } else if is_unary_context(items, prev, &roles) {
                    roles[i] = Role::UnaryOp;
                } else if is_ptr_star(items, prev, next, &roles) {
                    roles[i] = Role::PtrStar;
                }
            }
            _ => {}
        }
    }

    roles
}

fn prev_code_idx(items: &[Item<'_>], idx: usize) -> Option<usize> {
    (0..idx).rev().find(|&k| !items[k].is_comment())
}

fn next_code_idx(items: &[Item<'_>], idx: usize) -> Option<usize> {
    (idx + 1..items.len()).find(|&k| !items[k].is_comment())
}

fn is_unary_context(items: &[Item<'_>], prev: Option<usize>, roles: &[Role]) -> bool {
    let Some(pi) = prev else {
        return true;
    };
    if roles[pi] == Role::GenericOpen {
        return true;
    }
    if matches!(roles[pi], Role::GenericClose | Role::PtrStar) {
        return false;
    }
    match items[pi].kind {
        ItemKind::Punct(
            Punct::LParen
            | Punct::LBracket
            | Punct::LBrace
            | Punct::Comma
            | Punct::Semi
            | Punct::Colon
            | Punct::Eq
            | Punct::PlusEq
            | Punct::MinusEq
            | Punct::StarEq
            | Punct::SlashEq
            | Punct::PercentEq
            | Punct::AmpEq
            | Punct::PipeEq
            | Punct::CaretEq
            | Punct::ShlEq
            | Punct::ShrEq
            | Punct::FatArrow
            | Punct::Arrow
            | Punct::QuestionQuestion
            | Punct::Plus
            | Punct::Minus
            | Punct::Star
            | Punct::Slash
            | Punct::Percent
            | Punct::Amp
            | Punct::Pipe
            | Punct::Caret
            | Punct::Shl
            | Punct::Shr
            | Punct::AmpAmp
            | Punct::PipePipe
            | Punct::EqEq
            | Punct::BangEq
            | Punct::Lt
            | Punct::Le
            | Punct::Gt
            | Punct::Ge
            | Punct::Bang
            | Punct::Tilde,
        ) => true,
        ItemKind::Ident => matches!(items[pi].text, "return" | "as" | "in" | "else" | "defer" | "try"),
        _ => false,
    }
}

fn is_builtin_type_name(s: &str) -> bool {
    matches!(
        s,
        "int"
            | "uint"
            | "i8"
            | "i16"
            | "i32"
            | "i64"
            | "u8"
            | "u16"
            | "u32"
            | "u64"
            | "usize"
            | "isize"
            | "f32"
            | "f64"
            | "bool"
            | "string"
            | "void"
            | "char"
            | "Arena"
            | "Pool"
            | "Handle"
    )
}

fn is_ptr_star(items: &[Item<'_>], prev: Option<usize>, next: Option<usize>, roles: &[Role]) -> bool {
    let Some(pi) = prev else {
        return false;
    };
    // `Option<T>*` or `T**`
    if roles[pi] == Role::GenericClose || roles[pi] == Role::PtrStar {
        return true;
    }
    // Only an identifier (or type-closing token above) can precede a pointer `*`.
    if items[pi].kind != ItemKind::Ident {
        return false;
    }
    if is_builtin_type_name(items[pi].text) {
        return true;
    }
    // Preceded by `mut` (`mut val* in wave`, `mut foo* p`)
    if let Some(ppi) = prev_code_idx(items, pi)
        && items[ppi].is_kw("mut")
    {
        return true;
    }
    if let Some(ni) = next {
        // Followed by `in` (`for (mut val* in xs)`) or type-closing punctuation (`Box<Sprite*>`, `int*[]`)
        if items[ni].is_kw("in")
            || matches!(
                items[ni].kind,
                ItemKind::Punct(
                    Punct::Gt
                        | Punct::RParen
                        | Punct::Comma
                        | Punct::LBracket
                        | Punct::Star
                        | Punct::Question
                        | Punct::Arrow
                        | Punct::Semi
                )
            )
        {
            return true;
        }
        // Uppercase type name followed by `self` (not `self.field`) or lowercase variable/param name (`Entity* hero`, `Circle* self`, `T* x`)
        if items[pi].text.starts_with(|c: char| c.is_ascii_uppercase()) {
            let is_self_param = items[ni].is_kw("self")
                && !next_code_idx(items, ni).is_some_and(|nni| items[nni].is_punct(Punct::Dot));
            let is_lower_ident = items[ni].kind == ItemKind::Ident
                && items[ni].text.starts_with(|c: char| c.is_ascii_lowercase() || c == '_');
            if is_self_param || is_lower_ident {
                return true;
            }
        }
    }
    false
}

/// Checks if `items[open]` (`<`) opens a generic parameter/argument list and returns the matching `>` index.
fn match_generic_angles(items: &[Item<'_>], open: usize) -> Option<usize> {
    let prev = prev_code_idx(items, open)?;
    if items[prev].kind != ItemKind::Ident {
        return None;
    }
    // Keywords never take generic arguments.
    if is_control_or_expr_keyword(items[prev].text) {
        return None;
    }

    let mut depth = 0usize;
    let mut close = None;
    let mut j = open;
    while j < items.len() {
        let it = items[j];
        match it.kind {
            ItemKind::Punct(Punct::Lt) => depth += 1,
            ItemKind::Punct(Punct::Gt) => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    close = Some(j);
                    break;
                }
            }
            ItemKind::Punct(Punct::Shr) => {
                if depth <= 2 {
                    close = Some(j);
                    break;
                }
                depth -= 2;
            }
            ItemKind::Ident
            | ItemKind::Literal
            | ItemKind::Punct(
                Punct::Comma
                | Punct::Colon
                | Punct::Star
                | Punct::Question
                | Punct::LBracket
                | Punct::RBracket
                | Punct::LParen
                | Punct::RParen
                | Punct::Dot
                | Punct::Arrow,
            ) => {}
            _ => return None,
        }
        j += 1;
    }

    let close_idx = close?;
    if close_idx == open + 1 {
        return None;
    }

    // Check what follows the closing `>`.
    let after = next_code_idx(items, close_idx);
    match after {
        None => Some(close_idx),
        Some(ai) => match items[ai].kind {
            ItemKind::Punct(
                Punct::LParen
                | Punct::LBrace
                | Punct::Star
                | Punct::Question
                | Punct::LBracket
                | Punct::Dot
                | Punct::Comma
                | Punct::RParen
                | Punct::Semi
                | Punct::Gt
                | Punct::Shr
                | Punct::Arrow
                | Punct::Colon,
            ) => Some(close_idx),
            ItemKind::Ident => {
                // `Option<T> some`, `Pool<Entity> entities`, `mut core.Box<int> b`
                let starts_upper = items[prev].text.starts_with(|c: char| c.is_ascii_uppercase());
                let no_space_before_lt = items[prev].end == items[open].start;
                let decl_ctx = prev_code_idx(items, prev).is_some_and(|ppi| {
                    items[ppi].is_kw("struct")
                        || items[ppi].is_kw("enum")
                        || items[ppi].is_kw("pub")
                        || items[ppi].is_kw("mut")
                        || items[ppi].is_punct(Punct::Dot)
                });
                if starts_upper || no_space_before_lt || decl_ctx {
                    Some(close_idx)
                } else {
                    None
                }
            }
            _ => None,
        },
    }
}

fn is_control_or_expr_keyword(s: &str) -> bool {
    matches!(
        s,
        "if" | "else"
            | "while"
            | "for"
            | "match"
            | "return"
            | "defer"
            | "break"
            | "continue"
            | "try"
            | "catch"
            | "true"
            | "false"
            | "null"
            | "as"
            | "in"
            | "mut"
            | "pub"
            | "var"
            | "struct"
            | "enum"
            | "module"
            | "import"
            | "test"
    )
}

fn format_line_items(items: &[Item<'_>]) -> String {
    let roles = classify_roles(items);
    let mut out = String::new();
    for i in 0..items.len() {
        if i > 0 && needs_space(items, &roles, i - 1, i) {
            out.push(' ');
        }
        out.push_str(items[i].text);
    }
    out
}

fn needs_space(items: &[Item<'_>], roles: &[Role], pi: usize, ci: usize) -> bool {
    let prev = items[pi];
    let curr = items[ci];
    let pr = roles[pi];
    let cr = roles[ci];

    // Comments always get a separating space.
    if curr.is_comment() || prev.is_comment() {
        return true;
    }

    // No space after `@` (`@c_import`, `@if`, `@Route`).
    if prev.is_punct(Punct::At) {
        return false;
    }

    // No space around `.` (`self.value`, `Option.Some`, `module std.core;`).
    if prev.is_punct(Punct::Dot) || curr.is_punct(Punct::Dot) {
        return false;
    }

    // No space around `..` unless adjacent to `{` / `}` (which is handled below for `{` / `}`).
    if prev.is_punct(Punct::DotDot) {
        return curr.is_punct(Punct::RBrace);
    }
    if curr.is_punct(Punct::DotDot) {
        return prev.is_punct(Punct::LBrace);
    }

    // No space before `,` or `;`.
    if curr.is_punct(Punct::Comma) || curr.is_punct(Punct::Semi) {
        return false;
    }
    // Always space after `,` or `;` when followed by another token on the same line.
    if prev.is_punct(Punct::Comma) || prev.is_punct(Punct::Semi) {
        return true;
    }

    // Generic `<` and `>`: no space before `<`, no space after `<`, no space before `>`.
    if cr == Role::GenericOpen || pr == Role::GenericOpen || cr == Role::GenericClose {
        return false;
    }
    if pr == Role::GenericClose {
        // No space after `>` before `(`, `*`, `?`, `[`, `.`, `,`, `;`, `)`, `>`, `>>`.
        return !matches!(
            curr.kind,
            ItemKind::Punct(
                Punct::LParen
                    | Punct::Star
                    | Punct::Question
                    | Punct::LBracket
                    | Punct::Dot
                    | Punct::Comma
                    | Punct::Semi
                    | Punct::RParen
                    | Punct::Gt
                    | Punct::Shr
            )
        );
    }

    // Pointer `*` and nullable `?`: no space before them.
    if cr == Role::PtrStar || curr.is_punct(Punct::Question) || cr == Role::ImportWildcard {
        return false;
    }
    if pr == Role::PtrStar || prev.is_punct(Punct::Question) {
        return !matches!(
            curr.kind,
            ItemKind::Punct(
                Punct::Star
                    | Punct::Question
                    | Punct::LBracket
                    | Punct::RParen
                    | Punct::Gt
                    | Punct::Shr
                    | Punct::Comma
                    | Punct::Semi
            )
        );
    }

    // Unary prefix ops (`!`, `~`, unary `-`, `+`, `&`, `*`): no space after them.
    if pr == Role::UnaryOp {
        return false;
    }

    // Colon `:`: `struct A : B` gets spaces on both sides; `field: val` and `T: Bound` get space only after.
    if cr == Role::InheritColon || pr == Role::InheritColon {
        return true;
    }
    if curr.is_punct(Punct::Colon) {
        return false;
    }
    if prev.is_punct(Punct::Colon) {
        return true;
    }

    // Braces `{` and `}`
    if curr.is_punct(Punct::LBrace) {
        return !matches!(prev.kind, ItemKind::Punct(Punct::LParen | Punct::LBracket | Punct::LBrace));
    }
    if prev.is_punct(Punct::LBrace) {
        return !curr.is_punct(Punct::RBrace);
    }
    if curr.is_punct(Punct::RBrace) {
        return !prev.is_punct(Punct::LBrace);
    }
    if prev.is_punct(Punct::RBrace) {
        return !matches!(
            curr.kind,
            ItemKind::Punct(Punct::Comma | Punct::Semi | Punct::RParen | Punct::RBracket | Punct::Dot)
        );
    }

    // Parentheses `(` and `)`
    if prev.is_punct(Punct::LParen) || curr.is_punct(Punct::RParen) {
        return false;
    }
    if curr.is_punct(Punct::LParen) {
        // Control keywords get a space before `(`: `if (x)`, `while (x)`, `for (x)`, `match (x)`.
        if matches!(prev.kind, ItemKind::Ident) {
            return matches!(prev.text, "if" | "while" | "for" | "match" | "return" | "in" | "as" | "else" | "try" | "catch");
        }
        return !matches!(
            prev.kind,
            ItemKind::Punct(Punct::LParen | Punct::RParen | Punct::LBracket | Punct::RBracket)
        );
    }
    if prev.is_punct(Punct::RParen) {
        return !matches!(
            curr.kind,
            ItemKind::Punct(Punct::LParen | Punct::LBracket | Punct::RParen | Punct::RBracket | Punct::Dot)
        );
    }

    // Brackets `[` and `]`
    if prev.is_punct(Punct::LBracket) || curr.is_punct(Punct::RBracket) {
        return false;
    }
    if curr.is_punct(Punct::LBracket) {
        return !matches!(
            prev.kind,
            ItemKind::Ident
                | ItemKind::Literal
                | ItemKind::Punct(Punct::RParen | Punct::RBracket | Punct::LBracket)
        );
    }
    if prev.is_punct(Punct::RBracket) {
        return !matches!(
            curr.kind,
            ItemKind::Punct(Punct::LParen | Punct::LBracket | Punct::RParen | Punct::RBracket | Punct::Dot)
        );
    }

    // Default: separate adjacent tokens with a single space (keywords, idents, binary operators, arrows).
    true
}
