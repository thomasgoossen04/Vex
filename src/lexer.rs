//! Converts Vex source text into a flat token vector.

use crate::diagnostics::{Diagnostic, Diagnostics};
use crate::span::{FileId, Span};
use crate::token::{Token, TokenKind};

/// Tokenizes Vex source, reporting lexical errors (E01xx); always ends with Eof.
pub fn lex(file: FileId, src: &str, diags: &mut Diagnostics) -> Vec<Token> {
    let mut lx = Lexer { file, src: src.as_bytes(), pos: 0, tokens: Vec::new(), diags };
    lx.run();
    lx.tokens
}

struct Lexer<'s, 'd> {
    file: FileId,
    src: &'s [u8],
    pos: usize,
    tokens: Vec<Token>,
    diags: &'d mut Diagnostics,
}

impl Lexer<'_, '_> {
    fn peek(&self, off: usize) -> u8 {
        *self.src.get(self.pos + off).unwrap_or(&0)
    }

    fn span(&self, start: usize) -> Span {
        Span::new(self.file, start, self.pos)
    }

    fn push(&mut self, kind: TokenKind, start: usize) {
        let span = self.span(start);
        self.tokens.push(Token { kind, span });
    }

    fn run(&mut self) {
        loop {
            self.skip_trivia();
            let start = self.pos;
            if self.pos >= self.src.len() {
                self.push(TokenKind::Eof, start);
                return;
            }
            let c = self.peek(0);
            if c.is_ascii_alphabetic() || c == b'_' {
                while self.peek(0).is_ascii_alphanumeric() || self.peek(0) == b'_' {
                    self.pos += 1;
                }
                let text = std::str::from_utf8(&self.src[start..self.pos]).unwrap();
                let kind = TokenKind::keyword(text).unwrap_or_else(|| TokenKind::Ident(text.to_string()));
                self.push(kind, start);
            } else if c.is_ascii_digit() {
                self.number(start);
            } else if c == b'"' {
                self.string(start);
            } else if c == b'\'' {
                self.char_lit(start);
            } else if c == b'/' && self.peek(1) == b'/' && self.peek(2) == b'/' && self.peek(3) != b'/' {
                self.doc_comment(start);
            } else {
                self.punct(start);
            }
        }
    }

    fn skip_trivia(&mut self) {
        loop {
            let c = self.peek(0);
            if c.is_ascii_whitespace() {
                self.pos += 1;
            } else if c == b'/' && self.peek(1) == b'/' {
                if self.peek(2) == b'/' && self.peek(3) != b'/' {
                    return;
                }
                while self.pos < self.src.len() && self.peek(0) != b'\n' {
                    self.pos += 1;
                }
            } else if c == b'/' && self.peek(1) == b'*' {
                let start = self.pos;
                self.pos += 2;
                while self.pos < self.src.len() && !(self.peek(0) == b'*' && self.peek(1) == b'/') {
                    self.pos += 1;
                }
                if self.pos >= self.src.len() {
                    self.diags.push(Diagnostic::error("E0103", "unterminated block comment", self.span(start), "comment starts here"));
                    return;
                }
                self.pos += 2;
            } else {
                return;
            }
        }
    }

    fn doc_comment(&mut self, start: usize) {
        self.pos += 3;
        let body_start = self.pos;
        while self.pos < self.src.len() && self.peek(0) != b'\n' {
            self.pos += 1;
        }
        let mut body_end = self.pos;
        if body_end > body_start && self.src[body_end - 1] == b'\r' {
            body_end -= 1;
        }
        let raw = std::str::from_utf8(&self.src[body_start..body_end]).unwrap_or("");
        let trimmed = raw.strip_prefix(' ').unwrap_or(raw);
        self.push(TokenKind::DocComment(trimmed.to_string()), start);
    }

    fn number(&mut self, start: usize) {
        if self.peek(0) == b'0' && matches!(self.peek(1), b'x' | b'X' | b'b' | b'B') {
            let radix = if matches!(self.peek(1), b'x' | b'X') { 16 } else { 2 };
            self.pos += 2;
            let digits_start = self.pos;
            while self.peek(0).is_ascii_hexdigit() || self.peek(0) == b'_' {
                self.pos += 1;
            }
            let text: String = std::str::from_utf8(&self.src[digits_start..self.pos]).unwrap().replace('_', "");
            match u64::from_str_radix(&text, radix) {
                Ok(v) => self.push(TokenKind::Int(v), start),
                Err(_) => {
                    self.diags.push(Diagnostic::error("E0104", "invalid integer literal", self.span(start), "not a valid number"));
                    self.push(TokenKind::Int(0), start);
                }
            }
            return;
        }
        while self.peek(0).is_ascii_digit() || self.peek(0) == b'_' {
            self.pos += 1;
        }
        let mut is_float = false;
        if self.peek(0) == b'.' && self.peek(1) != b'.' && self.peek(1).is_ascii_digit() {
            is_float = true;
            self.pos += 1;
            while self.peek(0).is_ascii_digit() || self.peek(0) == b'_' {
                self.pos += 1;
            }
        }
        if matches!(self.peek(0), b'e' | b'E') && (self.peek(1).is_ascii_digit() || (matches!(self.peek(1), b'+' | b'-') && self.peek(2).is_ascii_digit())) {
            is_float = true;
            self.pos += 2;
            while self.peek(0).is_ascii_digit() {
                self.pos += 1;
            }
        }
        let text: String = std::str::from_utf8(&self.src[start..self.pos]).unwrap().replace('_', "");
        if self.peek(0) == b'f' && is_float {
            self.pos += 1;
        }
        if is_float {
            self.push(TokenKind::Float(text.parse().unwrap_or(0.0)), start);
        } else {
            match text.parse::<u64>() {
                Ok(v) => self.push(TokenKind::Int(v), start),
                Err(_) => {
                    self.diags.push(Diagnostic::error("E0104", "integer literal is too large", self.span(start), "does not fit in 64 bits"));
                    self.push(TokenKind::Int(0), start);
                }
            }
        }
    }

    fn escape(&mut self) -> Option<u8> {
        let esc_start = self.pos;
        self.pos += 1;
        if self.pos >= self.src.len() {
            return None;
        }
        let c = self.peek(0);
        self.pos += 1;
        Some(match c {
            b'n' => b'\n',
            b't' => b'\t',
            b'r' => b'\r',
            b'0' => 0,
            b'\\' => b'\\',
            b'"' => b'"',
            b'\'' => b'\'',
            b'x' => {
                let hex = std::str::from_utf8(self.src.get(self.pos..self.pos + 2).unwrap_or(b"")).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(v) => {
                        self.pos += 2;
                        v
                    }
                    Err(_) => {
                        self.diags.push(Diagnostic::error("E0105", "invalid hex escape", self.span(esc_start), "expected two hex digits after `\\x`"));
                        return None;
                    }
                }
            }
            _ => {
                self.diags.push(
                    Diagnostic::error("E0105", "unknown escape sequence", self.span(esc_start), "unknown escape")
                        .with_help("supported escapes are \\n \\t \\r \\0 \\\\ \\\" \\' and \\xNN"),
                );
                return None;
            }
        })
    }

    fn string(&mut self, start: usize) {
        self.pos += 1;
        let mut bytes = Vec::new();
        loop {
            match self.peek(0) {
                b'"' => {
                    self.pos += 1;
                    break;
                }
                b'\\' => {
                    if let Some(b) = self.escape() {
                        bytes.push(b);
                    }
                }
                0 | b'\n' if self.pos >= self.src.len() || self.peek(0) == b'\n' => {
                    self.diags.push(Diagnostic::error("E0102", "unterminated string literal", self.span(start), "string starts here").with_help("add a closing `\"`"));
                    break;
                }
                c => {
                    bytes.push(c);
                    self.pos += 1;
                }
            }
        }
        self.push(TokenKind::Str(bytes), start);
    }

    fn char_lit(&mut self, start: usize) {
        self.pos += 1;
        let value = if self.pos >= self.src.len() {
            0
        } else if self.peek(0) == b'\\' {
            self.escape().unwrap_or(0)
        } else {
            let c = self.peek(0);
            self.pos += 1;
            c
        };
        if self.peek(0) != b'\'' {
            self.diags.push(Diagnostic::error("E0106", "unterminated character literal", self.span(start), "expected `'`"));
        } else {
            self.pos += 1;
        }
        self.push(TokenKind::Char(value), start);
    }

    fn punct(&mut self, start: usize) {
        use TokenKind::*;
        let three = [self.peek(0), self.peek(1), self.peek(2)];
        let (kind, len) = match three {
            [b'<', b'<', b'='] => (ShlEq, 3),
            [b'>', b'>', b'='] => (ShrEq, 3),
            [b'?', b'?', _] => (QuestionQuestion, 2),
            [b'<', b'<', _] => (Shl, 2),
            [b'>', b'>', _] => (Shr, 2),
            [b'&', b'&', _] => (AmpAmp, 2),
            [b'|', b'|', _] => (PipePipe, 2),
            [b'=', b'=', _] => (EqEq, 2),
            [b'=', b'>', _] => (FatArrow, 2),
            [b'.', b'.', _] => (DotDot, 2),
            [b'!', b'=', _] => (BangEq, 2),
            [b'<', b'=', _] => (Le, 2),
            [b'>', b'=', _] => (Ge, 2),
            [b'+', b'=', _] => (PlusEq, 2),
            [b'-', b'=', _] => (MinusEq, 2),
            [b'-', b'>', _] => (Arrow, 2),
            [b'*', b'=', _] => (StarEq, 2),
            [b'/', b'=', _] => (SlashEq, 2),
            [b'%', b'=', _] => (PercentEq, 2),
            [b'&', b'=', _] => (AmpEq, 2),
            [b'|', b'=', _] => (PipeEq, 2),
            [b'^', b'=', _] => (CaretEq, 2),
            [b'@', _, _] => (At, 1),
            [b'(', _, _] => (LParen, 1),
            [b')', _, _] => (RParen, 1),
            [b'{', _, _] => (LBrace, 1),
            [b'}', _, _] => (RBrace, 1),
            [b'[', _, _] => (LBracket, 1),
            [b']', _, _] => (RBracket, 1),
            [b';', _, _] => (Semi, 1),
            [b',', _, _] => (Comma, 1),
            [b'.', _, _] => (Dot, 1),
            [b':', _, _] => (Colon, 1),
            [b'?', _, _] => (Question, 1),
            [b'+', _, _] => (Plus, 1),
            [b'-', _, _] => (Minus, 1),
            [b'*', _, _] => (Star, 1),
            [b'/', _, _] => (Slash, 1),
            [b'%', _, _] => (Percent, 1),
            [b'&', _, _] => (Amp, 1),
            [b'|', _, _] => (Pipe, 1),
            [b'^', _, _] => (Caret, 1),
            [b'~', _, _] => (Tilde, 1),
            [b'!', _, _] => (Bang, 1),
            [b'<', _, _] => (Lt, 1),
            [b'>', _, _] => (Gt, 1),
            [b'=', _, _] => (Eq, 1),
            _ => {
                let ch_len = std::str::from_utf8(&self.src[self.pos..]).ok().and_then(|s| s.chars().next()).map_or(1, |c| c.len_utf8());
                self.pos += ch_len;
                self.diags.push(Diagnostic::error("E0101", "unexpected character", self.span(start), "not valid in Vex source"));
                return;
            }
        };
        self.pos += len;
        self.push(kind, start);
    }
}
