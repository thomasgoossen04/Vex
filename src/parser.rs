//! Hand-written recursive-descent parser producing nodes in the index-based `AstPool`.

use crate::ast::*;
use crate::diagnostics::{Diagnostic, Diagnostics};
use crate::span::Span;
use crate::token::{Token, TokenKind};

type PResult<T> = Result<T, ()>;

fn is_documentable_decl(kind: &DeclKind) -> bool {
    matches!(
        kind,
        DeclKind::Func { .. }
            | DeclKind::Struct { .. }
            | DeclKind::Enum { .. }
            | DeclKind::Distinct { .. }
            | DeclKind::Interface { .. }
            | DeclKind::Attribute { .. }
            | DeclKind::Global { .. }
            | DeclKind::Context { .. }
    )
}

/// Recursive-descent parse of one file into the AST pool with statement/item-level error recovery.
pub fn parse_module(tokens: Vec<Token>, pool: &mut AstPool, diags: &mut Diagnostics) -> Option<ModuleId> {
    let mut p = Parser { tokens, pos: 0, pool, diags, module_guard: None };
    p.module()
}

struct Parser<'a> {
    tokens: Vec<Token>,
    pos: usize,
    pool: &'a mut AstPool,
    diags: &'a mut Diagnostics,
    module_guard: Option<ExprId>,
}

impl Parser<'_> {
    fn peek(&self) -> &TokenKind {
        &self.tokens[self.pos].kind
    }

    fn peek_at(&self, off: usize) -> &TokenKind {
        let i = (self.pos + off).min(self.tokens.len() - 1);
        &self.tokens[i].kind
    }

    fn span(&self) -> Span {
        self.tokens[self.pos].span
    }

    fn prev_span(&self) -> Span {
        if self.pos == 0 { self.span() } else { self.tokens[self.pos - 1].span }
    }

    fn bump(&mut self) -> Token {
        let t = self.tokens[self.pos].clone();
        if self.pos < self.tokens.len() - 1 {
            self.pos += 1;
        }
        t
    }

    fn at(&self, k: &TokenKind) -> bool {
        self.peek() == k
    }

    fn eat(&mut self, k: &TokenKind) -> bool {
        if self.at(k) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn error_expected(&mut self, what: &str) {
        let found = self.peek().describe();
        let span = self.span();
        let mut d = Diagnostic::error("E0201", format!("expected {what}, found {found}"), span, format!("expected {what}"));
        if what == "`;`" {
            let prev = self.prev_span();
            d = Diagnostic::error("E0201", format!("expected `;`, found {found}"), Span { start: prev.end, end: prev.end, ..prev }, "add `;` here")
                .with_label(span, "unexpected token");
        }
        self.diags.push(d);
    }

    fn expect(&mut self, k: TokenKind) -> PResult<Span> {
        if self.at(&k) {
            Ok(self.bump().span)
        } else {
            self.error_expected(&k.describe());
            Err(())
        }
    }

    fn ident(&mut self) -> PResult<Ident> {
        match self.peek().clone() {
            TokenKind::Ident(name) => {
                let span = self.bump().span;
                Ok(Ident { name, span })
            }
            _ => {
                self.error_expected("identifier");
                Err(())
            }
        }
    }

    fn path(&mut self) -> PResult<Vec<Ident>> {
        let mut parts = vec![self.ident()?];
        while self.eat(&TokenKind::Dot) {
            parts.push(self.ident()?);
        }
        Ok(parts)
    }

    fn take_doc(&mut self) -> Option<(String, Span)> {
        let mut lines = Vec::new();
        let mut span: Option<Span> = None;
        while let TokenKind::DocComment(line) = self.peek().clone() {
            let s = self.bump().span;
            span = Some(match span {
                Some(prev) => prev.to(s),
                None => s,
            });
            lines.push(line);
        }
        span.map(|sp| (lines.join("\n"), sp))
    }

    fn warn_dangling_doc(&mut self, span: Span, label: &str) {
        self.diags.push(
            Diagnostic::warning("W0003", "unused doc comment", span, label)
                .with_help("use `//` for regular comments, or place `///` directly above a module, declaration, field, enum variant, or interface method"),
        );
    }

    fn module(&mut self) -> Option<ModuleId> {
        let doc = self.take_doc().map(|(text, _)| text);
        let start = self.span();
        // `<kind> module a.b;`: a custom module kind (`clib`, `gc`, ...), resolved by `module_kinds.rs`.
        let kind = match self.peek().clone() {
            TokenKind::Ident(name) if self.peek_at(1) == &TokenKind::KwModule => {
                let span = self.bump().span;
                Some(Ident { name, span })
            }
            _ => None,
        };
        if !self.at(&TokenKind::KwModule) {
            self.diags.push(
                Diagnostic::error("E0202", "missing module declaration", start, "expected `module <name>;` here")
                    .with_help("every Vex file starts with a module declaration, e.g. `module game.player;`"),
            );
            return None;
        }
        self.bump();
        let path = self.path().ok()?;
        if self.expect(TokenKind::Semi).is_err() {
            return None;
        }
        let mut decls = Vec::new();
        while !self.at(&TokenKind::Eof) {
            let before = self.pos;
            let top = decls.is_empty() && self.module_guard.is_none();
            if self.top_item(&[], &mut decls, top).is_err() {
                self.sync_item();
                if self.pos == before {
                    self.bump();
                }
            }
        }
        let guard = self.module_guard;
        Some(self.pool.add_module(Module { path, decls, guard, doc, kind }))
    }

    /// `@` followed by the keyword `kw` (`@if` / `@else`).
    fn at_cfg(&self, kw: &TokenKind) -> bool {
        self.at(&TokenKind::At) && self.peek_at(1) == kw
    }

    /// `@if (cond)`: returns the condition expression (evaluated later by `cfg.rs`).
    fn cfg_cond(&mut self) -> PResult<ExprId> {
        self.bump();
        self.bump();
        self.expect(TokenKind::LParen)?;
        let cond = self.expr()?;
        self.expect(TokenKind::RParen)?;
        Ok(cond)
    }

    /// One top-level item, or an `@if` construct (several items), appended to `out`.
    fn top_item(&mut self, outer: &[(ExprId, bool)], out: &mut Vec<DeclId>, top: bool) -> PResult<()> {
        let doc = self.take_doc();
        if doc.is_some() && (self.at(&TokenKind::Eof) || self.at(&TokenKind::RBrace)) {
            if let Some((_, span)) = doc {
                self.warn_dangling_doc(span, "doc comment is not followed by any item");
            }
            return Ok(());
        }
        if self.at_cfg(&TokenKind::KwIf) {
            return self.cfg_items(outer, out, top, doc);
        }
        if self.at_cfg(&TokenKind::KwElse) {
            if let Some((_, span)) = doc {
                self.warn_dangling_doc(span, "doc comment cannot be attached to `@else`");
            }
            let span = self.span().to(self.tokens[self.pos + 1].span);
            self.diags.push(Diagnostic::error("E0201", "`@else` without a preceding `@if` block", span, "no `@if { ... }` before this"));
            return Err(());
        }
        out.push(self.item(doc)?);
        Ok(())
    }

    /// `@if(c) item`, `@if(c) { items } @else @if(c2) { items } @else { items }`, or the module guard `@if(c);`.
    /// Items get a `CfgGuard` with the conjunction of all enclosing conditions; `top` allows the module guard.
    fn cfg_items(&mut self, outer: &[(ExprId, bool)], out: &mut Vec<DeclId>, top: bool, doc: Option<(String, Span)>) -> PResult<()> {
        let start = self.span();
        let cond = self.cfg_cond()?;
        if self.at(&TokenKind::Semi) {
            if let Some((_, span)) = doc {
                self.warn_dangling_doc(span, "doc comment cannot be attached to a module `@if` guard");
            }
            let semi = self.bump().span;
            if top {
                self.module_guard = Some(cond);
            } else {
                self.diags.push(
                    Diagnostic::error("E0863", "module guard `@if(...);` must directly follow the `module` declaration", start.to(semi), "misplaced module guard")
                        .with_help("guard single items with `@if(cond) item` or groups with `@if(cond) { ... }`"),
                );
            }
            return Ok(());
        }
        if !self.at(&TokenKind::LBrace) {
            let mut terms = outer.to_vec();
            terms.push((cond, true));
            let mut inner = Vec::new();
            self.top_item(&terms, &mut inner, false)?;
            if let Some((text, span)) = doc {
                if inner.len() == 1 && self.pool.decls[inner[0].idx()].doc.is_none() && is_documentable_decl(&self.pool.decls[inner[0].idx()].kind) {
                    self.pool.decls[inner[0].idx()].doc = Some(text);
                } else {
                    self.warn_dangling_doc(span, "doc comment cannot be attached to this `@if` item");
                }
            }
            let g = self.pool.add_cfg_guard(terms, start.to(self.prev_span()));
            for d in inner {
                self.pool.decl_guard.entry(d).or_insert(g);
                out.push(d);
            }
            return Ok(());
        }
        if let Some((_, span)) = doc {
            self.warn_dangling_doc(span, "doc comment cannot be attached to an `@if` block; place it on items inside");
        }
        let mut earlier: Vec<ExprId> = Vec::new();
        let mut cur = Some(cond);
        loop {
            let mut terms = outer.to_vec();
            terms.extend(earlier.iter().map(|&e| (e, false)));
            terms.extend(cur.map(|c| (c, true)));
            let bstart = self.expect(TokenKind::LBrace)?;
            let mut inner = Vec::new();
            while !self.at(&TokenKind::RBrace) && !self.at(&TokenKind::Eof) {
                let before = self.pos;
                if self.top_item(&terms, &mut inner, false).is_err() {
                    self.sync_item();
                    if self.pos == before {
                        self.bump();
                    }
                }
            }
            self.expect(TokenKind::RBrace)?;
            let g = self.pool.add_cfg_guard(terms, bstart.to(self.prev_span()));
            for d in inner {
                self.pool.decl_guard.entry(d).or_insert(g);
                out.push(d);
            }
            let Some(c) = cur else { break };
            earlier.push(c);
            if !self.at_cfg(&TokenKind::KwElse) {
                break;
            }
            self.bump();
            self.bump();
            cur = if self.at_cfg(&TokenKind::KwIf) { Some(self.cfg_cond()?) } else { None };
        }
        Ok(())
    }

    /// Statement-level `@if(c) stmt` / `@if(c) { .. } @else @if(c2) { .. } @else { .. }`: a wrapper block (empty
    /// guard) holding one guarded block per branch. `cfg.rs` splices the active branch into the enclosing block,
    /// so its declarations stay visible after it (no new scope).
    fn cfg_stmt(&mut self) -> PResult<StmtId> {
        let start = self.span();
        let cond = self.cfg_cond()?;
        let mut branches = Vec::new();
        if self.at(&TokenKind::Semi) {
            let semi = self.bump().span;
            self.diags.push(Diagnostic::error("E0863", "module guard `@if(...);` must directly follow the `module` declaration", start.to(semi), "misplaced module guard"));
            return Err(());
        }
        if !self.at(&TokenKind::LBrace) {
            let s = self.stmt()?;
            let span = self.pool.stmt(s).span;
            let b = self.pool.add_stmt(StmtKind::Block(vec![s]), span);
            let g = self.pool.add_cfg_guard(vec![(cond, true)], start.to(span));
            self.pool.stmt_guard.insert(b, g);
            branches.push(b);
        } else {
            let mut earlier: Vec<ExprId> = Vec::new();
            let mut cur = Some(cond);
            loop {
                let mut terms: Vec<(ExprId, bool)> = earlier.iter().map(|&e| (e, false)).collect();
                terms.extend(cur.map(|c| (c, true)));
                let b = self.block()?;
                let g = self.pool.add_cfg_guard(terms, self.pool.stmt(b).span);
                self.pool.stmt_guard.insert(b, g);
                branches.push(b);
                let Some(c) = cur else { break };
                earlier.push(c);
                if !self.at_cfg(&TokenKind::KwElse) {
                    break;
                }
                self.bump();
                self.bump();
                cur = if self.at_cfg(&TokenKind::KwIf) { Some(self.cfg_cond()?) } else { None };
            }
        }
        let w = self.pool.add_stmt(StmtKind::Block(branches), start.to(self.prev_span()));
        let g = self.pool.add_cfg_guard(Vec::new(), start.to(self.prev_span()));
        self.pool.stmt_guard.insert(w, g);
        Ok(w)
    }

    fn sync_item(&mut self) {
        let mut depth = 0i32;
        loop {
            match self.peek() {
                TokenKind::Eof => return,
                TokenKind::LBrace => depth += 1,
                TokenKind::RBrace => {
                    depth -= 1;
                    if depth <= 0 {
                        self.bump();
                        return;
                    }
                }
                TokenKind::Semi if depth == 0 => {
                    self.bump();
                    return;
                }
                TokenKind::KwPub | TokenKind::KwStruct | TokenKind::KwEnum | TokenKind::KwDistinct | TokenKind::KwTest | TokenKind::KwStaticAssert | TokenKind::KwImport | TokenKind::At | TokenKind::DocComment(_) if depth == 0 => return,
                _ => {}
            }
            self.bump();
        }
    }

    fn at_contextual(&self, word: &str) -> bool {
        matches!(self.peek(), TokenKind::Ident(n) if n == word) && matches!(self.peek_at(1), TokenKind::Ident(_))
    }

    fn item(&mut self, mut doc: Option<(String, Span)>) -> PResult<DeclId> {
        let mut attrs = Vec::new();
        while self.at(&TokenKind::At) && !matches!(self.peek_at(1), TokenKind::Ident(n) if matches!(n.as_str(), "c_import" | "cpp_import")) {
            if self.at_cfg(&TokenKind::KwIf) {
                let span = self.span().to(self.tokens[self.pos + 1].span);
                self.diags.push(
                    Diagnostic::error("E0201", "`@if` must come before other attributes", span, "move this `@if(...)` in front")
                        .with_help("write `@if(cond) @Attr(..) item`"),
                );
                return Err(());
            }
            attrs.push(self.attr_use()?);
            if let Some((extra, sp)) = self.take_doc() {
                doc = Some(match doc {
                    Some((mut prev, psp)) => {
                        prev.push('\n');
                        prev.push_str(&extra);
                        (prev, psp.to(sp))
                    }
                    None => (extra, sp),
                });
            }
        }
        let start = self.span();
        let is_pub = self.eat(&TokenKind::KwPub);
        let d = if attrs.is_empty() && self.at(&TokenKind::At) {
            self.attribute_item(is_pub)?
        } else {
            self.item_body(start, is_pub)?
        };
        if !attrs.is_empty() {
            self.pool.decls[d.idx()].attrs = attrs;
        }
        if let Some((text, span)) = doc {
            if is_documentable_decl(&self.pool.decls[d.idx()].kind) {
                self.pool.decls[d.idx()].doc = Some(text);
            } else {
                self.warn_dangling_doc(span, "doc comments are not supported on this item");
            }
        }
        Ok(d)
    }

    /// Parses `@Name(args)` / `@mod.Name(name: value, ...)` before an item or field.
    fn attr_use(&mut self) -> PResult<AttrUse> {
        let start = self.expect(TokenKind::At)?;
        let path = self.path()?;
        let mut args = Vec::new();
        if self.eat(&TokenKind::LParen) {
            while !self.at(&TokenKind::RParen) && !self.at(&TokenKind::Eof) {
                let name = if matches!(self.peek(), TokenKind::Ident(_)) && matches!(self.peek_at(1), TokenKind::Colon) {
                    let n = self.ident()?;
                    self.bump();
                    Some(n)
                } else {
                    None
                };
                args.push((name, self.expr()?));
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
            self.expect(TokenKind::RParen)?;
        }
        Ok(AttrUse { path, args, span: start.to(self.prev_span()) })
    }

    /// Parses an optional `<T, U: I1 + I2>` list after a function, struct or enum name.
    fn generic_params(&mut self) -> PResult<Vec<GenericParam>> {
        let mut out = Vec::new();
        if !self.eat(&TokenKind::Lt) {
            return Ok(out);
        }
        while !self.at(&TokenKind::Gt) && !self.at(&TokenKind::Eof) {
            let name = self.ident()?;
            let mut bounds = Vec::new();
            if self.eat(&TokenKind::Colon) {
                bounds.push(self.path()?);
                while self.eat(&TokenKind::Plus) {
                    bounds.push(self.path()?);
                }
            }
            out.push(GenericParam { name, bounds });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect_gt()?;
        Ok(out)
    }

    fn item_body(&mut self, start: Span, is_pub: bool) -> PResult<DeclId> {
        if matches!(self.peek(), TokenKind::Ident(n) if n == "context") && self.peek_at(1) == &TokenKind::LBrace {
            return self.context_decl(start, is_pub);
        }
        if self.at_contextual("interface") {
            return self.interface_decl(is_pub);
        }
        if self.at_contextual("attribute") {
            return self.attribute_decl(is_pub);
        }
        match self.peek() {
            TokenKind::KwStruct => self.struct_decl(is_pub),
            TokenKind::KwEnum => self.enum_decl(is_pub),
            TokenKind::KwDistinct => self.distinct_decl(is_pub),
            TokenKind::KwTest => self.test_decl(is_pub),
            TokenKind::KwStaticAssert => {
                self.bump();
                self.expect(TokenKind::LParen)?;
                let cond = self.expr()?;
                let msg = if self.eat(&TokenKind::Comma) { Some(self.expr()?) } else { None };
                self.expect(TokenKind::RParen)?;
                self.expect(TokenKind::Semi)?;
                let span = start.to(self.prev_span());
                Ok(self.pool.add_decl(Decl { kind: DeclKind::StaticAssert { cond, msg, span }, is_pub, attrs: Vec::new(), doc: None }))
            }
            TokenKind::KwImport => {
                self.bump();
                let mut path = vec![self.ident()?];
                let mut glob = None;
                while self.eat(&TokenKind::Dot) {
                    if self.at(&TokenKind::Star) {
                        glob = Some(self.bump().span);
                        break;
                    }
                    path.push(self.ident()?);
                }
                let alias = if glob.is_none() && self.eat(&TokenKind::KwAs) { Some(self.ident()?) } else { None };
                self.expect(TokenKind::Semi)?;
                Ok(self.pool.add_decl(Decl { kind: DeclKind::Import { path, glob, alias }, is_pub, attrs: Vec::new(), doc: None }))
            }
            _ => self.func_or_global(start, is_pub),
        }
    }

    /// Parses `interface Name { ret m(self|mut self, ...); ... }` (`interface` is a contextual keyword).
    fn interface_decl(&mut self, is_pub: bool) -> PResult<DeclId> {
        self.bump();
        let name = self.ident()?;
        self.expect(TokenKind::LBrace)?;
        let mut methods = Vec::new();
        while !self.at(&TokenKind::RBrace) && !self.at(&TokenKind::Eof) {
            let doc = self.take_doc();
            if self.at(&TokenKind::RBrace) || self.at(&TokenKind::Eof) {
                if let Some((_, span)) = doc {
                    self.warn_dangling_doc(span, "doc comment is not followed by an interface method");
                }
                break;
            }
            let mstart = self.span();
            let (ret, _) = self.parse_type()?;
            let mname = self.ident()?;
            self.expect(TokenKind::LParen)?;
            let mut_self = self.eat(&TokenKind::KwMut);
            if !self.eat(&TokenKind::KwSelf) {
                self.diags.push(
                    Diagnostic::error("E0201", format!("expected `self` or `mut self`, found {}", self.peek().describe()), self.span(), "interface methods take `self` first")
                        .with_help("write `ret name(self, ...)` for read-only or `ret name(mut self, ...)` for mutating methods"),
                );
                return Err(());
            }
            let mut params = Vec::new();
            while self.eat(&TokenKind::Comma) {
                let pstart = self.span();
                let pb = self.param_binding()?;
                params.push(Param { binding: pb, is_self: false, span: pstart.to(self.prev_span()) });
            }
            self.expect(TokenKind::RParen)?;
            self.expect(TokenKind::Semi)?;
            methods.push(IfaceMethodDecl { name: mname, mut_self, params, ret, span: mstart.to(self.prev_span()), doc: doc.map(|(t, _)| t) });
        }
        self.expect(TokenKind::RBrace)?;
        Ok(self.pool.add_decl(Decl { kind: DeclKind::Interface { name, methods }, is_pub, attrs: Vec::new(), doc: None }))
    }

    /// Parses `attribute Name [for fn(..) -> R | for struct] { fields }` (`attribute` is contextual).
    fn attribute_decl(&mut self, is_pub: bool) -> PResult<DeclId> {
        self.bump();
        let name = self.ident()?;
        let target = if self.eat(&TokenKind::KwFor) {
            if self.eat(&TokenKind::KwStruct) {
                AttrTarget::Struct
            } else if self.at(&TokenKind::KwFn) {
                let (t, _) = self.parse_type()?;
                AttrTarget::Fn(t)
            } else {
                self.error_expected("`fn(...) -> T` or `struct` after `for`");
                return Err(());
            }
        } else {
            AttrTarget::Any
        };
        let fields = if self.at(&TokenKind::LBrace) {
            self.field_list("attribute")?
        } else {
            self.expect(TokenKind::Semi)?;
            Vec::new()
        };
        Ok(self.pool.add_decl(Decl { kind: DeclKind::Attribute { name, target, fields }, is_pub, attrs: Vec::new(), doc: None }))
    }

    fn field_list(&mut self, what: &str) -> PResult<Vec<FieldDecl>> {
        self.expect(TokenKind::LBrace)?;
        let mut fields = Vec::new();
        while !self.at(&TokenKind::RBrace) && !self.at(&TokenKind::Eof) {
            let mut doc = self.take_doc();
            if self.at(&TokenKind::RBrace) || self.at(&TokenKind::Eof) {
                if let Some((_, span)) = doc {
                    self.warn_dangling_doc(span, "doc comment is not followed by a field");
                }
                break;
            }
            let mut attrs = Vec::new();
            while self.at(&TokenKind::At) {
                attrs.push(self.attr_use()?);
                if let Some((extra, sp)) = self.take_doc() {
                    doc = Some(match doc {
                        Some((mut prev, psp)) => {
                            prev.push('\n');
                            prev.push_str(&extra);
                            (prev, psp.to(sp))
                        }
                        None => (extra, sp),
                    });
                }
            }
            let field_pub = self.eat(&TokenKind::KwPub) || what == "attribute";
            let (ty, _) = self.parse_type()?;
            let fname = self.ident()?;
            self.expect(TokenKind::Semi)?;
            fields.push(FieldDecl { is_pub: field_pub, ty, name: fname, attrs, doc: doc.map(|(t, _)| t) });
        }
        self.expect(TokenKind::RBrace)?;
        Ok(fields)
    }

    /// `[pub] context { Type name [= init]; ... }`: fields of the implicit per-thread `ctx`.
    fn context_decl(&mut self, start: Span, is_pub: bool) -> PResult<DeclId> {
        self.bump();
        self.expect(TokenKind::LBrace)?;
        let mut fields = Vec::new();
        while !self.at(&TokenKind::RBrace) && !self.at(&TokenKind::Eof) {
            let doc = self.take_doc();
            if self.at(&TokenKind::RBrace) || self.at(&TokenKind::Eof) {
                if let Some((_, span)) = doc {
                    self.warn_dangling_doc(span, "doc comment is not followed by a context field");
                }
                break;
            }
            let (ty, _) = self.parse_type()?;
            let name = self.ident()?;
            let init = if self.eat(&TokenKind::Eq) { Some(self.expr()?) } else { None };
            self.expect(TokenKind::Semi)?;
            fields.push(ContextField { ty, name, init, doc: doc.map(|(t, _)| t) });
        }
        self.expect(TokenKind::RBrace)?;
        let span = start.to(self.prev_span());
        Ok(self.pool.add_decl(Decl { kind: DeclKind::Context { fields, span }, is_pub, attrs: Vec::new(), doc: None }))
    }

    fn attribute_item(&mut self, is_pub: bool) -> PResult<DeclId> {
        self.bump();
        let name = self.ident()?;
        let is_cpp = match name.name.as_str() {
            "c_import" => false,
            "cpp_import" => true,
            _ => {
                self.diags.push(
                    Diagnostic::error("E0203", format!("unknown top-level attribute `@{}`", name.name), name.span, "unknown attribute")
                        .with_help("top-level import attributes are `@c_import(\"header.h\") as name;` and `@cpp_import(\"header.hpp\") as name;`"),
                );
                return Err(());
            }
        };
        let attr_name = if is_cpp { "@cpp_import" } else { "@c_import" };
        self.expect(TokenKind::LParen)?;
        let header_span = self.span();
        let header = match self.peek().clone() {
            TokenKind::Str(bytes) => {
                self.bump();
                String::from_utf8_lossy(&bytes).into_owned()
            }
            _ => {
                self.error_expected("header path string");
                return Err(());
            }
        };
        self.expect(TokenKind::RParen)?;
        if !self.at(&TokenKind::KwAs) {
            self.diags.push(
                Diagnostic::error("E0204", format!("`{attr_name}` requires a namespace alias"), self.span(), "expected `as <name>`")
                    .with_help(format!("write `{attr_name}(\"{header}\") as c;` and refer to its items as `c.name`")),
            );
            return Err(());
        }
        self.bump();
        let alias = self.ident()?;
        self.expect(TokenKind::Semi)?;
        let kind = if is_cpp {
            DeclKind::CppImport { header, header_span, alias }
        } else {
            DeclKind::CImport { header, header_span, alias }
        };
        Ok(self.pool.add_decl(Decl { kind, is_pub, attrs: Vec::new(), doc: None }))
    }

    fn struct_decl(&mut self, is_pub: bool) -> PResult<DeclId> {
        self.bump();
        let name = self.ident()?;
        let generics = self.generic_params()?;
        let mut impls = Vec::new();
        if self.eat(&TokenKind::Colon) {
            impls.push(self.path()?);
            while self.eat(&TokenKind::Comma) {
                impls.push(self.path()?);
            }
        }
        let fields = if self.at(&TokenKind::LBrace) {
            self.field_list("struct")?
        } else if self.eat(&TokenKind::Semi) {
            Vec::new()
        } else {
            self.error_expected("`{` or `;`");
            return Err(());
        };
        Ok(self.pool.add_decl(Decl { kind: DeclKind::Struct { name, generics, impls, fields }, is_pub, attrs: Vec::new(), doc: None }))
    }

    fn distinct_decl(&mut self, is_pub: bool) -> PResult<DeclId> {
        self.bump();
        let name = self.ident()?;
        let (base, _) = self.parse_type()?;
        self.expect(TokenKind::Semi)?;
        Ok(self.pool.add_decl(Decl { kind: DeclKind::Distinct { name, base }, is_pub, attrs: Vec::new(), doc: None }))
    }

    fn enum_decl(&mut self, is_pub: bool) -> PResult<DeclId> {
        self.bump();
        let name = self.ident()?;
        let generics = self.generic_params()?;
        self.expect(TokenKind::LBrace)?;
        let mut variants = Vec::new();
        while !self.at(&TokenKind::RBrace) && !self.at(&TokenKind::Eof) {
            let vdoc = self.take_doc();
            if self.at(&TokenKind::RBrace) || self.at(&TokenKind::Eof) {
                if let Some((_, span)) = vdoc {
                    self.warn_dangling_doc(span, "doc comment is not followed by an enum variant");
                }
                break;
            }
            let vstart = self.span();
            let vname = self.ident()?;
            let mut fields = Vec::new();
            let mut discr = None;
            if self.eat(&TokenKind::LBrace) {
                while !self.at(&TokenKind::RBrace) && !self.at(&TokenKind::Eof) {
                    let fdoc = self.take_doc();
                    if self.at(&TokenKind::RBrace) || self.at(&TokenKind::Eof) {
                        if let Some((_, span)) = fdoc {
                            self.warn_dangling_doc(span, "doc comment is not followed by a variant field");
                        }
                        break;
                    }
                    let field_pub = self.eat(&TokenKind::KwPub);
                    let (ty, _) = self.parse_type()?;
                    let fname = self.ident()?;
                    let _ = self.eat(&TokenKind::Semi) || self.eat(&TokenKind::Comma);
                    fields.push(FieldDecl { is_pub: field_pub, ty, name: fname, attrs: Vec::new(), doc: fdoc.map(|(t, _)| t) });
                }
                self.expect(TokenKind::RBrace)?;
            } else if self.eat(&TokenKind::Eq) {
                discr = Some(self.expr()?);
            }
            let _ = self.eat(&TokenKind::Comma) || self.eat(&TokenKind::Semi);
            variants.push(EnumVariant { name: vname, fields, discr, span: vstart.to(self.prev_span()), doc: vdoc.map(|(t, _)| t) });
        }
        self.expect(TokenKind::RBrace)?;
        Ok(self.pool.add_decl(Decl { kind: DeclKind::Enum { name, generics, variants }, is_pub, attrs: Vec::new(), doc: None }))
    }

    fn test_decl(&mut self, is_pub: bool) -> PResult<DeclId> {
        self.bump();
        let name = match self.peek().clone() {
            TokenKind::Str(bytes) => {
                self.bump();
                String::from_utf8_lossy(&bytes).into_owned()
            }
            _ => {
                self.error_expected("test name string literal");
                return Err(());
            }
        };
        let should_panic = if matches!(self.peek(), TokenKind::Ident(s) if s == "should_panic") {
            self.bump();
            if self.eat(&TokenKind::LParen) {
                let expected = match self.peek().clone() {
                    TokenKind::Str(bytes) => {
                        self.bump();
                        String::from_utf8_lossy(&bytes).into_owned()
                    }
                    _ => {
                        self.error_expected("expected panic message string literal");
                        return Err(());
                    }
                };
                self.expect(TokenKind::RParen)?;
                Some(Some(expected))
            } else {
                Some(None)
            }
        } else {
            None
        };
        let body = self.block()?;
        Ok(self.pool.add_decl(Decl { kind: DeclKind::Test { name, should_panic, body }, is_pub, attrs: Vec::new(), doc: None }))
    }

    fn func_or_global(&mut self, start: Span, is_pub: bool) -> PResult<DeclId> {
        let binding = self.binding()?;
        let mut generics = if self.at(&TokenKind::Lt) { self.generic_params()? } else { Vec::new() };
        let (owner, name) = if self.eat(&TokenKind::Dot) {
            let fn_name = self.ident()?;
            if self.at(&TokenKind::Lt) {
                generics.extend(self.generic_params()?);
            }
            (Some(binding.name), fn_name)
        } else {
            (None, binding.name)
        };
        if self.at(&TokenKind::LParen) {
            if binding.mutable && !matches!(self.pool.ty(binding.ty).kind, TypeExprKind::Ptr { mutable: true, .. } | TypeExprKind::Slice { mutable: true, .. } | TypeExprKind::Mut(_)) {
                self.diags.push(Diagnostic::error("E0206", "functions cannot be declared `mut`", start, "remove `mut`"));
            }
            self.bump();
            let mut params = Vec::new();
            while !self.at(&TokenKind::RParen) {
                let pstart = self.span();
                let pb = self.param_binding()?;
                let is_self = pb.name.name == "self";
                params.push(Param { binding: pb, is_self, span: pstart.to(self.prev_span()) });
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
            self.expect(TokenKind::RParen)?;
            if !self.at(&TokenKind::LBrace) {
                self.error_expected("function body `{`");
                return Err(());
            }
            let body = self.block()?;
            return Ok(self.pool.add_decl(Decl {
                kind: DeclKind::Func { owner, name, generics, params, ret: binding.ty, body },
                is_pub,
                attrs: Vec::new(),
                doc: None,
            }));
        }
        if owner.is_some() {
            self.error_expected("`(` after associated function name");
            return Err(());
        }
        if !generics.is_empty() {
            self.error_expected("`(` after generic parameters");
            return Err(());
        }
        let binding = Binding { mutable: binding.mutable, ty: binding.ty, name };
        let init = if self.eat(&TokenKind::Eq) { Some(self.expr()?) } else { None };
        self.expect(TokenKind::Semi)?;
        Ok(self.pool.add_decl(Decl { kind: DeclKind::Global { binding, init }, is_pub, attrs: Vec::new(), doc: None }))
    }

    fn param_binding(&mut self) -> PResult<Binding> {
        let leading = self.at(&TokenKind::KwMut);
        let (ty, _) = self.parse_type()?;
        let mutable = self.eat(&TokenKind::KwMut) || leading;
        let name = if self.at(&TokenKind::KwSelf) {
            Ident { name: "self".into(), span: self.bump().span }
        } else {
            self.ident()?
        };
        Ok(Binding { mutable, ty, name })
    }

    fn binding(&mut self) -> PResult<Binding> {
        let leading = self.at(&TokenKind::KwMut);
        let (ty, _) = self.parse_type()?;
        let mutable = self.eat(&TokenKind::KwMut) || leading;
        let name = self.ident()?;
        Ok(Binding { mutable, ty, name })
    }

    fn parse_type(&mut self) -> PResult<(TypeExprId, bool)> {
        let start = self.span();
        let leading_mut = self.eat(&TokenKind::KwMut);
        if self.at(&TokenKind::KwVar) {
            let span = self.bump().span;
            return Ok((self.pool.add_type(TypeExprKind::Infer, span), leading_mut));
        }
        if self.eat(&TokenKind::LBracket) {
            if self.eat(&TokenKind::RBracket) {
                let (inner, _) = self.parse_type()?;
                let span = start.to(self.prev_span());
                return Ok((self.pool.add_type(TypeExprKind::Slice { inner, mutable: leading_mut }, span), leading_mut));
            }
            let len = match self.peek().clone() {
                TokenKind::Int(v) => {
                    self.bump();
                    v
                }
                _ => {
                    self.error_expected("array length integer literal");
                    return Err(());
                }
            };
            self.expect(TokenKind::RBracket)?;
            let (inner, _) = self.parse_type()?;
            let span = start.to(self.prev_span());
            return Ok((self.pool.add_type(TypeExprKind::Array { inner, len }, span), leading_mut));
        }
        let mut ty = if self.eat(&TokenKind::KwFn) {
            self.expect(TokenKind::LParen)?;
            let mut params = Vec::new();
            while !self.at(&TokenKind::RParen) && !self.at(&TokenKind::Eof) {
                let (p, _) = self.parse_type()?;
                params.push(p);
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
            self.expect(TokenKind::RParen)?;
            let ret = if self.eat(&TokenKind::Arrow) {
                self.parse_type()?.0
            } else {
                let sp = self.prev_span();
                self.pool.add_type(TypeExprKind::Named(vec![Ident { name: "void".into(), span: sp }]), sp)
            };
            self.pool.add_type(TypeExprKind::Fn { params, ret }, start.to(self.prev_span()))
        } else if self.at(&TokenKind::LParen) {
            self.bump();
            let (inner, _) = self.parse_type()?;
            self.expect(TokenKind::RParen)?;
            inner
        } else {
            let path = self.path()?;
            if self.eat(&TokenKind::Lt) {
                let mut args = Vec::new();
                while !self.at(&TokenKind::Gt) && !self.at(&TokenKind::Shr) && !self.at(&TokenKind::Eof) {
                    let (arg, _) = self.parse_type()?;
                    args.push(arg);
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                }
                self.expect_gt()?;
                self.pool.add_type(TypeExprKind::Generic { path, args }, start.to(self.prev_span()))
            } else {
                self.pool.add_type(TypeExprKind::Named(path), start.to(self.prev_span()))
            }
        };
        let base = ty;
        let mut first_mod = true;
        loop {
            if self.at(&TokenKind::Star) {
                self.bump();
                ty = self.pool.add_type(
                    TypeExprKind::Ptr { inner: ty, mutable: leading_mut && first_mod, nullable: false },
                    start.to(self.prev_span()),
                );
                first_mod = false;
            } else if self.at(&TokenKind::Question) {
                self.bump();
                let span = start.to(self.prev_span());
                let last_star = self.tokens[self.pos - 2].kind == TokenKind::Star;
                if let (true, TypeExprKind::Ptr { inner, mutable, .. }) = (last_star, self.pool.ty(ty).kind.clone()) {
                    self.pool.types[ty.idx()] = TypeExpr { kind: TypeExprKind::Ptr { inner, mutable, nullable: true }, span };
                } else {
                    ty = self.pool.add_type(TypeExprKind::Ptr { inner: ty, mutable: leading_mut && first_mod, nullable: true }, span);
                    first_mod = false;
                }
            } else if self.eat(&TokenKind::LBracket) {
                if self.eat(&TokenKind::RBracket) {
                    ty = self.pool.add_type(TypeExprKind::Slice { inner: ty, mutable: leading_mut && first_mod }, start.to(self.prev_span()));
                    first_mod = false;
                } else {
                    let len = match self.peek().clone() {
                        TokenKind::Int(v) => {
                            self.bump();
                            v
                        }
                        _ => {
                            self.error_expected("array length integer literal");
                            return Err(());
                        }
                    };
                    self.expect(TokenKind::RBracket)?;
                    ty = self.pool.add_type(TypeExprKind::Array { inner: ty, len }, start.to(self.prev_span()));
                }
            } else {
                break;
            }
        }
        if leading_mut && ty == base && !matches!(self.pool.ty(ty).kind, TypeExprKind::Fn { .. }) {
            let span = start.to(self.prev_span());
            ty = self.pool.add_type(TypeExprKind::Mut(ty), span);
        }
        Ok((ty, leading_mut))
    }

    fn expect_gt(&mut self) -> PResult<()> {
        if self.eat(&TokenKind::Gt) {
            Ok(())
        } else if self.at(&TokenKind::Shr) {
            // Split `>>` into `>` by advancing only if needed, or consuming it as `>`
            let span = self.tokens[self.pos].span;
            self.tokens[self.pos] = Token { kind: TokenKind::Gt, span: Span { start: span.start + 1, ..span } };
            Ok(())
        } else {
            self.error_expected("`>`");
            Err(())
        }
    }

    fn looks_like_decl(&self) -> bool {
        match self.peek() {
            TokenKind::KwMut | TokenKind::KwVar | TokenKind::LBracket | TokenKind::KwFn => true,
            TokenKind::LParen => matches!(self.peek_at(1), TokenKind::KwFn),
            TokenKind::Ident(_) => {
                let mut j = 1;
                while matches!(self.peek_at(j), TokenKind::Dot) && matches!(self.peek_at(j + 1), TokenKind::Ident(_)) {
                    j += 2;
                }
                if matches!(self.peek_at(j), TokenKind::Lt) {
                    let mut depth = 1i32;
                    j += 1;
                    while depth > 0 && !matches!(self.peek_at(j), TokenKind::Eof | TokenKind::Semi | TokenKind::LBrace | TokenKind::RBrace) {
                        match self.peek_at(j) {
                            TokenKind::Lt => depth += 1,
                            TokenKind::Gt => depth -= 1,
                            TokenKind::Shr => depth -= 2,
                            _ => {}
                        }
                        j += 1;
                    }
                    if depth != 0 {
                        return false;
                    }
                }
                loop {
                    if matches!(self.peek_at(j), TokenKind::Star | TokenKind::Question) {
                        j += 1;
                    } else if matches!(self.peek_at(j), TokenKind::LBracket) && matches!(self.peek_at(j + 1), TokenKind::RBracket) {
                        j += 2;
                    } else if matches!(self.peek_at(j), TokenKind::LBracket)
                        && matches!(self.peek_at(j + 1), TokenKind::Int(_))
                        && matches!(self.peek_at(j + 2), TokenKind::RBracket)
                    {
                        j += 3;
                    } else {
                        break;
                    }
                }
                if matches!(self.peek_at(j), TokenKind::KwMut) {
                    j += 1;
                }
                matches!(self.peek_at(j), TokenKind::Ident(_))
            }
            _ => false,
        }
    }

    fn block(&mut self) -> PResult<StmtId> {
        let start = self.expect(TokenKind::LBrace)?;
        let mut stmts = Vec::new();
        while !self.at(&TokenKind::RBrace) && !self.at(&TokenKind::Eof) {
            if let Some((_, span)) = self.take_doc() {
                self.warn_dangling_doc(span, "doc comments cannot be placed inside a function body");
                continue;
            }
            let before = self.pos;
            let stmt_count_before = self.pool.stmts.len();
            match self.stmt() {
                Ok(s) => stmts.push(s),
                Err(()) => {
                    let err_start = self.tokens[before].span;
                    self.sync_stmt();
                    if self.pos == before {
                        self.bump();
                    }
                    // Retain any statements completed inside `self.stmt()` before the error occurred
                    for sid in stmt_count_before..self.pool.stmts.len() {
                        stmts.push(StmtId(sid as u32));
                    }
                    let err_span = err_start.to(self.prev_span());
                    stmts.push(self.pool.add_stmt(StmtKind::Error, err_span));
                }
            }
        }
        self.expect(TokenKind::RBrace)?;
        Ok(self.pool.add_stmt(StmtKind::Block(stmts), start.to(self.prev_span())))
    }

    fn sync_stmt(&mut self) {
        let mut depth = 0i32;
        loop {
            match self.peek() {
                TokenKind::Eof => return,
                TokenKind::LBrace => depth += 1,
                TokenKind::RBrace => {
                    if depth == 0 {
                        return;
                    }
                    depth -= 1;
                    if depth == 0 {
                        self.bump();
                        return;
                    }
                }
                TokenKind::Semi if depth == 0 => {
                    self.bump();
                    return;
                }
                TokenKind::KwIf
                | TokenKind::KwWhile
                | TokenKind::KwFor
                | TokenKind::KwMatch
                | TokenKind::KwReturn
                | TokenKind::KwDefer
                | TokenKind::KwErrdefer
                | TokenKind::KwWith
                | TokenKind::KwMut
                | TokenKind::KwVar
                | TokenKind::KwAssert
                | TokenKind::KwAssertEq
                | TokenKind::KwDebugAssert
                | TokenKind::KwStaticAssert
                | TokenKind::KwPanic
                    if depth == 0 =>
                {
                    return;
                }
                _ if depth == 0 && self.looks_like_decl() => {
                    return;
                }
                _ => {}
            }
            self.bump();
        }
    }

    fn stmt(&mut self) -> PResult<StmtId> {
        if let Some((_, span)) = self.take_doc() {
            self.warn_dangling_doc(span, "doc comments cannot be attached to statements");
        }
        let start = self.span();
        match self.peek() {
            TokenKind::LBrace => self.block(),
            TokenKind::At if self.peek_at(1) == &TokenKind::KwIf => self.cfg_stmt(),
            TokenKind::At if self.peek_at(1) == &TokenKind::KwElse => {
                let span = self.span().to(self.tokens[self.pos + 1].span);
                self.diags.push(Diagnostic::error("E0201", "`@else` without a preceding `@if` block", span, "no `@if { ... }` before this"));
                Err(())
            }
            TokenKind::KwIf => {
                self.bump();
                self.expect(TokenKind::LParen)?;
                let cond = if self.looks_like_decl() {
                    let binding = self.binding()?;
                    self.expect(TokenKind::Eq)?;
                    let value = self.expr()?;
                    IfCond::Unwrap { binding, value }
                } else {
                    IfCond::Expr(self.expr()?)
                };
                self.expect(TokenKind::RParen)?;
                let then = self.stmt()?;
                let els = if self.eat(&TokenKind::KwElse) { Some(self.stmt()?) } else { None };
                Ok(self.pool.add_stmt(StmtKind::If { cond, then, els }, start.to(self.prev_span())))
            }
            TokenKind::KwWhile => {
                self.bump();
                self.expect(TokenKind::LParen)?;
                let cond = self.expr()?;
                self.expect(TokenKind::RParen)?;
                let body = self.stmt()?;
                Ok(self.pool.add_stmt(StmtKind::While { cond, body }, start.to(self.prev_span())))
            }
            TokenKind::KwFor => self.for_stmt(start),
            TokenKind::Ident(n) if n == "parallel" && self.peek_at(1) == &TokenKind::KwFor => {
                self.bump();
                self.for_stmt_with(start, true)
            }
            TokenKind::Ident(n) if n == "scope" && self.peek_at(1) == &TokenKind::LBrace => {
                self.bump();
                let body = self.block()?;
                Ok(self.pool.add_stmt(StmtKind::Scope(body), start.to(self.prev_span())))
            }
            TokenKind::Ident(n) if n == "spawn" && matches!(self.peek_at(1), TokenKind::Ident(_) | TokenKind::KwSelf) => {
                let e = self.expr()?;
                self.expect(TokenKind::Semi)?;
                Ok(self.pool.add_stmt(StmtKind::Expr(e), start.to(self.prev_span())))
            }
            TokenKind::KwMatch => self.match_stmt(start),
            TokenKind::KwAssert => {
                self.bump();
                self.expect(TokenKind::LParen)?;
                let cond = self.expr()?;
                let msg = if self.eat(&TokenKind::Comma) { Some(self.expr()?) } else { None };
                self.expect(TokenKind::RParen)?;
                self.expect(TokenKind::Semi)?;
                Ok(self.pool.add_stmt(StmtKind::Assert { cond, msg }, start.to(self.prev_span())))
            }
            TokenKind::KwAssertEq => {
                self.bump();
                self.expect(TokenKind::LParen)?;
                let lhs = self.expr()?;
                self.expect(TokenKind::Comma)?;
                let rhs = self.expr()?;
                self.expect(TokenKind::RParen)?;
                self.expect(TokenKind::Semi)?;
                Ok(self.pool.add_stmt(StmtKind::AssertEq { lhs, rhs }, start.to(self.prev_span())))
            }
            TokenKind::KwDebugAssert => {
                self.bump();
                self.expect(TokenKind::LParen)?;
                let cond = self.expr()?;
                let msg = if self.eat(&TokenKind::Comma) { Some(self.expr()?) } else { None };
                self.expect(TokenKind::RParen)?;
                self.expect(TokenKind::Semi)?;
                Ok(self.pool.add_stmt(StmtKind::DebugAssert { cond, msg }, start.to(self.prev_span())))
            }
            TokenKind::KwStaticAssert => {
                self.bump();
                self.expect(TokenKind::LParen)?;
                let cond = self.expr()?;
                let msg = if self.eat(&TokenKind::Comma) { Some(self.expr()?) } else { None };
                self.expect(TokenKind::RParen)?;
                self.expect(TokenKind::Semi)?;
                Ok(self.pool.add_stmt(StmtKind::StaticAssert { cond, msg }, start.to(self.prev_span())))
            }
            TokenKind::KwPanic => {
                self.bump();
                self.expect(TokenKind::LParen)?;
                let msg = self.expr()?;
                self.expect(TokenKind::RParen)?;
                self.expect(TokenKind::Semi)?;
                Ok(self.pool.add_stmt(StmtKind::Panic(msg), start.to(self.prev_span())))
            }
            TokenKind::Ident(s) if s == "_" && matches!(self.peek_at(1), TokenKind::Eq) => {
                self.bump();
                self.bump();
                let e = self.expr()?;
                self.expect(TokenKind::Semi)?;
                Ok(self.pool.add_stmt(StmtKind::Discard(e), start.to(self.prev_span())))
            }
            TokenKind::KwReturn => {
                self.bump();
                let value = if self.at(&TokenKind::Semi) { None } else { Some(self.expr()?) };
                self.expect(TokenKind::Semi)?;
                Ok(self.pool.add_stmt(StmtKind::Return(value), start.to(self.prev_span())))
            }
            TokenKind::KwDefer => {
                self.bump();
                let inner = self.stmt()?;
                Ok(self.pool.add_stmt(StmtKind::Defer(inner), start.to(self.prev_span())))
            }
            TokenKind::KwErrdefer => {
                self.bump();
                let inner = self.stmt()?;
                Ok(self.pool.add_stmt(StmtKind::ErrDefer(inner), start.to(self.prev_span())))
            }
            TokenKind::KwWith => {
                self.bump();
                let target = self.catch_expr()?;
                let op = match self.peek() {
                    TokenKind::Eq => None,
                    TokenKind::PlusEq => Some(BinOp::Add),
                    TokenKind::MinusEq => Some(BinOp::Sub),
                    TokenKind::StarEq => Some(BinOp::Mul),
                    TokenKind::SlashEq => Some(BinOp::Div),
                    TokenKind::PercentEq => Some(BinOp::Rem),
                    TokenKind::AmpEq => Some(BinOp::BitAnd),
                    TokenKind::PipeEq => Some(BinOp::BitOr),
                    TokenKind::CaretEq => Some(BinOp::BitXor),
                    TokenKind::ShlEq => Some(BinOp::Shl),
                    TokenKind::ShrEq => Some(BinOp::Shr),
                    _ => {
                        let span = self.span();
                        self.diags.push(Diagnostic::error(
                            "E0100",
                            format!("expected assignment operator (`=`, `+=`, ...) in `with`, found {}", self.peek().describe()),
                            span,
                            "expected `=` or compound assignment",
                        ));
                        return Err(());
                    }
                };
                self.bump();
                let value = self.expr()?;
                if !(self.ends_with_catch_block(value) && !self.at(&TokenKind::Semi)) {
                    self.expect(TokenKind::Semi)?;
                }
                Ok(self.pool.add_stmt(StmtKind::With { target, op, value }, start.to(self.prev_span())))
            }
            TokenKind::KwBreak | TokenKind::KwContinue => {
                let kind = if self.at(&TokenKind::KwBreak) { StmtKind::Break } else { StmtKind::Continue };
                self.bump();
                self.expect(TokenKind::Semi)?;
                Ok(self.pool.add_stmt(kind, start.to(self.prev_span())))
            }
            _ if self.looks_like_decl() => {
                // Distinguish `v.\n int len = ...` (trailing dot on previous line) from `math.Vec2 v = ...` (qualified type on same line)
                let is_trailing_dot_expr = matches!(self.peek(), TokenKind::Ident(_))
                    && matches!(self.peek_at(1), TokenKind::Dot)
                    && self.tokens[self.pos + 2].span.start > self.tokens[self.pos + 1].span.end + 1;
                if is_trailing_dot_expr {
                    let e = self.expr()?;
                    let _ = self.expect(TokenKind::Semi);
                    return Ok(self.pool.add_stmt(StmtKind::Expr(e), start.to(self.prev_span())));
                }
                let binding = self.binding()?;
                let init = if self.eat(&TokenKind::Eq) { Some(self.expr()?) } else { None };
                if !(init.is_some_and(|i| self.ends_with_catch_block(i)) && !self.at(&TokenKind::Semi)) {
                    self.expect(TokenKind::Semi)?;
                }
                Ok(self.pool.add_stmt(StmtKind::Var { binding, init }, start.to(self.prev_span())))
            }
            _ => {
                let e = self.expr()?;
                if !(self.ends_with_catch_block(e) && !self.at(&TokenKind::Semi)) {
                    let _ = self.expect(TokenKind::Semi);
                }
                Ok(self.pool.add_stmt(StmtKind::Expr(e), start.to(self.prev_span())))
            }
        }
    }

    fn for_stmt(&mut self, start: Span) -> PResult<StmtId> {
        self.for_stmt_with(start, false)
    }

    fn for_stmt_with(&mut self, start: Span, parallel: bool) -> PResult<StmtId> {
        self.bump();
        self.expect(TokenKind::LParen)?;
        let is_in_loop = matches!(
            (self.peek(), self.peek_at(1), self.peek_at(2), self.peek_at(3)),
            (TokenKind::Ident(_), TokenKind::KwIn, _, _)
                | (TokenKind::Ident(_), TokenKind::Comma, TokenKind::Ident(_), TokenKind::KwIn)
                | (TokenKind::Ident(_), TokenKind::Comma, TokenKind::KwMut, TokenKind::Ident(_))
                | (TokenKind::Ident(_), TokenKind::Star, TokenKind::KwIn, _)
                | (TokenKind::KwMut, TokenKind::Ident(_), TokenKind::Star, TokenKind::KwIn)
                | (TokenKind::KwMut, TokenKind::Ident(_), TokenKind::KwIn, _)
        );
        let kind = if is_in_loop {
            let mut index = None;
            if matches!(self.peek(), TokenKind::Ident(_)) && matches!(self.peek_at(1), TokenKind::Comma) {
                index = Some(self.ident()?);
                self.bump();
            }
            let mutable = self.eat(&TokenKind::KwMut);
            let var = self.ident()?;
            let by_ptr = self.eat(&TokenKind::Star) || mutable;
            self.expect(TokenKind::KwIn)?;
            let first = self.expr()?;
            if self.eat(&TokenKind::DotDot) {
                let end = self.expr()?;
                ForKind::Range { var, start: first, end }
            } else {
                ForKind::Iter { index, var, by_ptr, mutable, iter: first }
            }
        } else {
            let init = if self.eat(&TokenKind::Semi) {
                None
            } else if self.looks_like_decl() {
                let bstart = self.span();
                let binding = self.binding()?;
                let init_val = if self.eat(&TokenKind::Eq) { Some(self.expr()?) } else { None };
                self.expect(TokenKind::Semi)?;
                Some(self.pool.add_stmt(StmtKind::Var { binding, init: init_val }, bstart.to(self.prev_span())))
            } else {
                let e = self.expr()?;
                self.expect(TokenKind::Semi)?;
                let span = self.pool.expr(e).span;
                Some(self.pool.add_stmt(StmtKind::Expr(e), span))
            };
            let cond = if self.eat(&TokenKind::Semi) {
                None
            } else {
                let c = self.expr()?;
                self.expect(TokenKind::Semi)?;
                Some(c)
            };
            let step = if self.at(&TokenKind::RParen) { None } else { Some(self.expr()?) };
            ForKind::CStyle { init, cond, step }
        };
        self.expect(TokenKind::RParen)?;
        if parallel {
            let reduce = self.reduce_clause()?;
            let body = self.stmt()?;
            return Ok(self.pool.add_stmt(StmtKind::ParFor { kind, reduce, body }, start.to(self.prev_span())));
        }
        let body = self.stmt()?;
        Ok(self.pool.add_stmt(StmtKind::For { kind, body }, start.to(self.prev_span())))
    }

    /// `reduce(op: var, ...)` after a `parallel for` header (empty when absent).
    fn reduce_clause(&mut self) -> PResult<Vec<ReduceClause>> {
        let mut out = Vec::new();
        if !(matches!(self.peek(), TokenKind::Ident(n) if n == "reduce") && self.peek_at(1) == &TokenKind::LParen) {
            return Ok(out);
        }
        self.bump();
        self.bump();
        while !self.at(&TokenKind::RParen) && !self.at(&TokenKind::Eof) {
            let cstart = self.span();
            let op = match self.peek().clone() {
                TokenKind::Plus => ReduceOp::Add,
                TokenKind::Star => ReduceOp::Mul,
                TokenKind::Amp => ReduceOp::BitAnd,
                TokenKind::Pipe => ReduceOp::BitOr,
                TokenKind::Caret => ReduceOp::BitXor,
                TokenKind::AmpAmp => ReduceOp::And,
                TokenKind::PipePipe => ReduceOp::Or,
                TokenKind::Ident(n) if n == "min" => ReduceOp::Min,
                TokenKind::Ident(n) if n == "max" => ReduceOp::Max,
                _ => {
                    self.diags.push(
                        Diagnostic::error("E0910", "invalid `reduce` operator", self.span(), "expected a reduce operator")
                            .with_help("use one of `+`, `*`, `min`, `max`, `&`, `|`, `^`, `&&`, `||`"),
                    );
                    return Err(());
                }
            };
            self.bump();
            self.expect(TokenKind::Colon)?;
            let var = self.ident()?;
            out.push(ReduceClause { op, var, span: cstart.to(self.prev_span()) });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(TokenKind::RParen)?;
        Ok(out)
    }

    fn match_stmt(&mut self, start: Span) -> PResult<StmtId> {
        self.bump();
        self.expect(TokenKind::LParen)?;
        let scrutinee = self.expr()?;
        self.expect(TokenKind::RParen)?;
        self.expect(TokenKind::LBrace)?;
        let mut arms = Vec::new();
        while !self.at(&TokenKind::RBrace) && !self.at(&TokenKind::Eof) {
            let pstart = self.span();
            let pat = if self.eat(&TokenKind::KwElse) {
                PatKind::Wildcard
            } else if matches!(self.peek(), TokenKind::Ident(_)) && (matches!(self.peek_at(1), TokenKind::Dot) || matches!(self.peek_at(1), TokenKind::LBrace)) {
                let path = self.path()?;
                let mut bindings = Vec::new();
                if self.eat(&TokenKind::LBrace) {
                    while !self.at(&TokenKind::RBrace) && !self.at(&TokenKind::Eof) {
                        if self.eat(&TokenKind::DotDot) {
                            let _ = self.eat(&TokenKind::Comma);
                            break;
                        }
                        bindings.push(self.ident()?);
                        if !self.eat(&TokenKind::Comma) {
                            break;
                        }
                    }
                    self.expect(TokenKind::RBrace)?;
                }
                PatKind::Variant { path, bindings }
            } else {
                PatKind::Expr(self.expr()?)
            };
            let pat_span = pstart.to(self.prev_span());
            self.expect(TokenKind::FatArrow)?;
            let body = self.match_arm_body()?;
            let _ = self.eat(&TokenKind::Comma) || self.eat(&TokenKind::Semi);
            arms.push(MatchArm { pat, pat_span, body });
        }
        self.expect(TokenKind::RBrace)?;
        Ok(self.pool.add_stmt(StmtKind::Match { scrutinee, arms }, start.to(self.prev_span())))
    }

    fn match_arm_body(&mut self) -> PResult<StmtId> {
        let start = self.span();
        match self.peek() {
            TokenKind::LBrace | TokenKind::KwIf | TokenKind::KwWhile | TokenKind::KwFor | TokenKind::KwMatch => self.stmt(),
            TokenKind::KwReturn => {
                self.bump();
                let value = if self.at(&TokenKind::Semi) || self.at(&TokenKind::Comma) || self.at(&TokenKind::RBrace) {
                    None
                } else {
                    Some(self.expr()?)
                };
                let _ = self.eat(&TokenKind::Semi);
                Ok(self.pool.add_stmt(StmtKind::Return(value), start.to(self.prev_span())))
            }
            TokenKind::KwBreak | TokenKind::KwContinue => {
                let kind = if self.at(&TokenKind::KwBreak) { StmtKind::Break } else { StmtKind::Continue };
                self.bump();
                let _ = self.eat(&TokenKind::Semi);
                Ok(self.pool.add_stmt(kind, start.to(self.prev_span())))
            }
            _ if !self.looks_like_decl() && !matches!(self.peek(), TokenKind::KwAssert | TokenKind::KwAssertEq | TokenKind::KwDebugAssert | TokenKind::KwStaticAssert | TokenKind::KwPanic | TokenKind::KwDefer | TokenKind::KwErrdefer | TokenKind::KwWith) => {
                let e = self.expr()?;
                let _ = self.eat(&TokenKind::Semi);
                Ok(self.pool.add_stmt(StmtKind::Expr(e), start.to(self.prev_span())))
            }
            _ => self.stmt(),
        }
    }

    pub fn expr(&mut self) -> PResult<ExprId> {
        self.assignment()
    }

    fn assignment(&mut self) -> PResult<ExprId> {
        let target = self.catch_expr()?;
        let op = match self.peek() {
            TokenKind::Eq => None,
            TokenKind::PlusEq => Some(BinOp::Add),
            TokenKind::MinusEq => Some(BinOp::Sub),
            TokenKind::StarEq => Some(BinOp::Mul),
            TokenKind::SlashEq => Some(BinOp::Div),
            TokenKind::PercentEq => Some(BinOp::Rem),
            TokenKind::AmpEq => Some(BinOp::BitAnd),
            TokenKind::PipeEq => Some(BinOp::BitOr),
            TokenKind::CaretEq => Some(BinOp::BitXor),
            TokenKind::ShlEq => Some(BinOp::Shl),
            TokenKind::ShrEq => Some(BinOp::Shr),
            _ => return Ok(target),
        };
        self.bump();
        let value = self.assignment()?;
        let span = self.pool.expr(target).span.to(self.pool.expr(value).span);
        Ok(self.pool.add_expr(ExprKind::Assign { op, target, value }, span))
    }

    /// `e catch [(name)] handler`: the loosest operator below assignment.
    fn catch_expr(&mut self) -> PResult<ExprId> {
        let mut operand = self.coalesce()?;
        while self.at(&TokenKind::KwCatch) {
            self.bump();
            let binding = if self.eat(&TokenKind::LParen) {
                let name = self.ident()?;
                self.expect(TokenKind::RParen)?;
                Some(name)
            } else {
                None
            };
            let handler = self.catch_handler()?;
            let span = self.pool.expr(operand).span.to(self.pool.stmt(handler).span);
            operand = self.pool.add_expr(ExprKind::Catch { operand, binding, handler }, span);
        }
        Ok(operand)
    }

    /// The handler after `catch`: a block, or `return [e]` / `break` / `continue` / `panic(msg)` without
    /// its `;` (the enclosing statement ends with it).
    fn catch_handler(&mut self) -> PResult<StmtId> {
        let start = self.span();
        match self.peek() {
            TokenKind::LBrace => self.block(),
            TokenKind::KwReturn => {
                self.bump();
                let value = if matches!(self.peek(), TokenKind::Semi | TokenKind::RParen | TokenKind::Comma | TokenKind::RBrace | TokenKind::RBracket) {
                    None
                } else {
                    Some(self.expr()?)
                };
                Ok(self.pool.add_stmt(StmtKind::Return(value), start.to(self.prev_span())))
            }
            TokenKind::KwBreak | TokenKind::KwContinue => {
                let kind = if self.at(&TokenKind::KwBreak) { StmtKind::Break } else { StmtKind::Continue };
                self.bump();
                Ok(self.pool.add_stmt(kind, start.to(self.prev_span())))
            }
            TokenKind::KwPanic => {
                self.bump();
                self.expect(TokenKind::LParen)?;
                let msg = self.expr()?;
                self.expect(TokenKind::RParen)?;
                Ok(self.pool.add_stmt(StmtKind::Panic(msg), start.to(self.prev_span())))
            }
            _ => {
                self.diags.push(
                    Diagnostic::error("E0201", "expected a `catch` handler", self.span(), "expected `{`, `return`, `break`, `continue` or `panic`")
                        .with_help("the handler must leave the current flow: `x catch return err(e);` or `x catch (e) { ...; return ...; }`"),
                );
                Err(())
            }
        }
    }

    /// Whether `e` ends with a `catch` whose handler is a `{ block }` (its statement may omit the `;`).
    fn ends_with_catch_block(&self, e: ExprId) -> bool {
        match &self.pool.expr(e).kind {
            ExprKind::Catch { handler, .. } => matches!(self.pool.stmt(*handler).kind, StmtKind::Block(_)),
            ExprKind::Assign { value, .. } => self.ends_with_catch_block(*value),
            _ => false,
        }
    }

    fn coalesce(&mut self) -> PResult<ExprId> {
        let lhs = self.binary(0)?;
        if self.eat(&TokenKind::QuestionQuestion) {
            let rhs = self.coalesce()?;
            let span = self.pool.expr(lhs).span.to(self.pool.expr(rhs).span);
            return Ok(self.pool.add_expr(ExprKind::Coalesce { lhs, rhs }, span));
        }
        Ok(lhs)
    }

    fn binop_info(&self) -> Option<(BinOp, u8)> {
        Some(match self.peek() {
            TokenKind::PipePipe => (BinOp::Or, 0),
            TokenKind::AmpAmp => (BinOp::And, 1),
            TokenKind::Pipe => (BinOp::BitOr, 2),
            TokenKind::Caret => (BinOp::BitXor, 3),
            TokenKind::Amp => (BinOp::BitAnd, 4),
            TokenKind::EqEq => (BinOp::Eq, 5),
            TokenKind::BangEq => (BinOp::Ne, 5),
            TokenKind::Lt => (BinOp::Lt, 6),
            TokenKind::Le => (BinOp::Le, 6),
            TokenKind::Gt => (BinOp::Gt, 6),
            TokenKind::Ge => (BinOp::Ge, 6),
            TokenKind::Shl => (BinOp::Shl, 7),
            TokenKind::Shr => (BinOp::Shr, 7),
            TokenKind::Plus => (BinOp::Add, 8),
            TokenKind::Minus => (BinOp::Sub, 8),
            TokenKind::Star => (BinOp::Mul, 9),
            TokenKind::Slash => (BinOp::Div, 9),
            TokenKind::Percent => (BinOp::Rem, 9),
            _ => return None,
        })
    }

    fn binary(&mut self, min_prec: u8) -> PResult<ExprId> {
        let mut lhs = self.cast()?;
        while let Some((op, prec)) = self.binop_info() {
            if prec < min_prec {
                break;
            }
            self.bump();
            let rhs = self.binary(prec + 1)?;
            let span = self.pool.expr(lhs).span.to(self.pool.expr(rhs).span);
            lhs = self.pool.add_expr(ExprKind::Binary { op, lhs, rhs }, span);
        }
        Ok(lhs)
    }

    fn cast(&mut self) -> PResult<ExprId> {
        let mut e = self.unary()?;
        while self.eat(&TokenKind::KwAs) {
            let (ty, _) = self.parse_type()?;
            let span = self.pool.expr(e).span.to(self.pool.ty(ty).span);
            e = self.pool.add_expr(ExprKind::Cast { expr: e, ty }, span);
        }
        Ok(e)
    }

    fn unary(&mut self) -> PResult<ExprId> {
        let start = self.span();
        let op = match self.peek() {
            TokenKind::Minus => UnOp::Neg,
            TokenKind::Bang => UnOp::Not,
            TokenKind::Tilde => UnOp::BitNot,
            TokenKind::Star => UnOp::Deref,
            TokenKind::Ident(n) if n == "spawn" && matches!(self.peek_at(1), TokenKind::Ident(_) | TokenKind::KwSelf) => {
                self.bump();
                let call = self.postfix()?;
                let span = start.to(self.pool.expr(call).span);
                return Ok(self.pool.add_expr(ExprKind::Spawn { call }, span));
            }
            TokenKind::KwTry => {
                self.bump();
                let operand = self.unary()?;
                let span = start.to(self.pool.expr(operand).span);
                return Ok(self.pool.add_expr(ExprKind::Try { operand }, span));
            }
            TokenKind::Amp => {
                self.bump();
                let mutable = self.eat(&TokenKind::KwMut);
                let operand = self.unary()?;
                let span = start.to(self.pool.expr(operand).span);
                return Ok(self.pool.add_expr(ExprKind::AddrOf { mutable, operand }, span));
            }
            _ => return self.postfix(),
        };
        self.bump();
        let operand = self.unary()?;
        let span = start.to(self.pool.expr(operand).span);
        Ok(self.pool.add_expr(ExprKind::Unary { op, operand }, span))
    }

    fn expr_as_path(&self, e: ExprId) -> Option<Vec<Ident>> {
        let ex = self.pool.expr(e);
        match &ex.kind {
            ExprKind::Ident(name) => Some(vec![Ident { name: name.clone(), span: ex.span }]),
            ExprKind::Field { base, name } => {
                let mut p = self.expr_as_path(*base)?;
                p.push(name.clone());
                Some(p)
            }
            _ => None,
        }
    }

    fn at_struct_lit_body(&self) -> bool {
        self.at(&TokenKind::LBrace)
            && (matches!(self.peek_at(1), TokenKind::RBrace)
                || (matches!(self.peek_at(1), TokenKind::Ident(_)) && matches!(self.peek_at(2), TokenKind::Colon)))
    }

    fn looks_like_generic_args(&self) -> bool {
        if !self.at(&TokenKind::Lt) {
            return false;
        }
        let mut depth = 1i32;
        let mut j = 1;
        while depth > 0 {
            match self.peek_at(j) {
                TokenKind::Lt => depth += 1,
                TokenKind::Gt => depth -= 1,
                TokenKind::Shr if depth >= 2 => depth -= 2,
                TokenKind::Ident(_) | TokenKind::Dot | TokenKind::Star | TokenKind::Question | TokenKind::LBracket | TokenKind::RBracket | TokenKind::Int(_) | TokenKind::KwMut | TokenKind::Comma => {}
                _ => return false,
            }
            j += 1;
        }
        matches!(self.peek_at(j), TokenKind::LParen | TokenKind::Dot)
            || (matches!(self.peek_at(j), TokenKind::LBrace)
                && (matches!(self.peek_at(j + 1), TokenKind::RBrace) || (matches!(self.peek_at(j + 1), TokenKind::Ident(_)) && matches!(self.peek_at(j + 2), TokenKind::Colon))))
    }

    fn postfix(&mut self) -> PResult<ExprId> {
        let mut e = self.primary()?;
        let mut pending_type_args: Vec<TypeExprId> = Vec::new();
        loop {
            let start = self.pool.expr(e).span;
            match self.peek() {
                TokenKind::Lt if self.looks_like_generic_args() => {
                    self.bump();
                    while !self.at(&TokenKind::Gt) && !self.at(&TokenKind::Eof) {
                        let (ty, _) = self.parse_type()?;
                        pending_type_args.push(ty);
                        if !self.eat(&TokenKind::Comma) {
                            break;
                        }
                    }
                    self.expect_gt()?;
                }
                TokenKind::LParen => {
                    self.bump();
                    let mut args = Vec::new();
                    while !self.at(&TokenKind::RParen) {
                        args.push(self.expr()?);
                        if !self.eat(&TokenKind::Comma) {
                            break;
                        }
                    }
                    self.expect(TokenKind::RParen)?;
                    let type_args = std::mem::take(&mut pending_type_args);
                    e = self.pool.add_expr(ExprKind::Call { callee: e, type_args, args }, start.to(self.prev_span()));
                }
                TokenKind::Dot => {
                    let dot_span = self.bump().span;
                    if let TokenKind::Ident(name) = self.peek().clone() {
                        // If the next token is an identifier that starts a new variable declaration on a subsequent line
                        // (e.g. `v.\n int len = ...`), treat `.` as a trailing dot so the next statement parses cleanly!
                        let dot_line_end = dot_span.end;
                        let next_span = self.span();
                        let next_starts_decl = next_span.start > dot_line_end + 1 && self.looks_like_decl();
                        if !next_starts_decl {
                            let span = self.bump().span;
                            let ident = Ident { name, span };
                            e = self.pool.add_expr(ExprKind::Field { base: e, name: ident }, start.to(self.prev_span()));
                            continue;
                        }
                    }
                    self.error_expected("identifier");
                    let empty = Ident {
                        name: String::new(),
                        span: Span {
                            start: dot_span.end,
                            end: dot_span.end,
                            ..dot_span
                        },
                    };
                    e = self.pool.add_expr(ExprKind::Field { base: e, name: empty }, start.to(dot_span));
                }
                TokenKind::LBracket => {
                    self.bump();
                    let first = self.expr()?;
                    if self.eat(&TokenKind::DotDot) {
                        let end = self.expr()?;
                        self.expect(TokenKind::RBracket)?;
                        e = self.pool.add_expr(ExprKind::Slice { base: e, start: first, end }, start.to(self.prev_span()));
                    } else {
                        self.expect(TokenKind::RBracket)?;
                        e = self.pool.add_expr(ExprKind::Index { base: e, index: first }, start.to(self.prev_span()));
                    }
                }
                TokenKind::LBrace if self.at_struct_lit_body() => {
                    let Some(path) = self.expr_as_path(e) else { break };
                    self.bump();
                    let ty = if pending_type_args.is_empty() {
                        self.pool.add_type(TypeExprKind::Named(path), start)
                    } else {
                        let args = std::mem::take(&mut pending_type_args);
                        self.pool.add_type(TypeExprKind::Generic { path, args }, start.to(self.prev_span()))
                    };
                    let mut fields = Vec::new();
                    while !self.at(&TokenKind::RBrace) {
                        let fname = self.ident()?;
                        self.expect(TokenKind::Colon)?;
                        let value = self.expr()?;
                        fields.push((fname, value));
                        if !self.eat(&TokenKind::Comma) {
                            break;
                        }
                    }
                    self.expect(TokenKind::RBrace)?;
                    e = self.pool.add_expr(ExprKind::StructLit { ty, fields }, start.to(self.prev_span()));
                }
                _ => break,
            }
        }
        Ok(e)
    }

    /// Arguments of `@embed(` / `@embed_dir(`: a string literal path, then an optional `, align: N`.
    fn embed_args(&mut self, dir: bool) -> PResult<ExprKind> {
        let TokenKind::Str(bytes) = self.peek().clone() else {
            self.error_expected("a string literal path");
            return Err(());
        };
        let span = self.bump().span;
        let Ok(path) = String::from_utf8(bytes) else {
            self.diags.push(Diagnostic::error("E0850", "embed path is not valid UTF-8", span, "invalid path"));
            return Err(());
        };
        let mut align = None;
        if self.eat(&TokenKind::Comma) {
            let key = self.ident()?;
            if key.name != "align" {
                self.diags.push(
                    Diagnostic::error("E0201", format!("unknown `@embed` option `{}`", key.name), key.span, "unknown option").with_help("the only option is `align: N`"),
                );
                return Err(());
            }
            self.expect(TokenKind::Colon)?;
            let TokenKind::Int(n) = self.peek().clone() else {
                self.error_expected("an integer literal");
                return Err(());
            };
            align = Some((n, self.bump().span));
        }
        Ok(ExprKind::Embed { path, align, dir })
    }

    fn primary(&mut self) -> PResult<ExprId> {
        let span = self.span();
        let kind = match self.peek().clone() {
            TokenKind::Int(v) => ExprKind::Int(v),
            TokenKind::Float(v) => ExprKind::Float(v),
            TokenKind::Str(s) => ExprKind::Str(s),
            TokenKind::Char(c) => ExprKind::Char(c),
            TokenKind::KwTrue => ExprKind::Bool(true),
            TokenKind::KwFalse => ExprKind::Bool(false),
            TokenKind::KwNull => ExprKind::Null,
            TokenKind::Ident(name) => ExprKind::Ident(name),
            TokenKind::KwSelf => ExprKind::Ident("self".into()),
            TokenKind::At => {
                self.bump();
                let name = self.ident()?;
                self.expect(TokenKind::LParen)?;
                let kind = match name.name.as_str() {
                    "collect" => ExprKind::Collect { attr: self.path()? },
                    "fields" => {
                        let (ty, _) = self.parse_type()?;
                        let attr = if self.eat(&TokenKind::Comma) { Some(self.path()?) } else { None };
                        ExprKind::Fields { ty, attr }
                    }
                    "schema" => {
                        let (ty, _) = self.parse_type()?;
                        let mut attrs = Vec::new();
                        while self.eat(&TokenKind::Comma) {
                            attrs.push(self.path()?);
                        }
                        ExprKind::Schema { ty, attrs }
                    }
                    "embed" | "embed_dir" => self.embed_args(name.name == "embed_dir")?,
                    "sizeof" | "alignof" => {
                        let (ty, _) = self.parse_type()?;
                        let kind = if name.name == "sizeof" { LayoutKind::Size } else { LayoutKind::Align };
                        ExprKind::TypeLayout { ty, kind }
                    }
                    "slice" => {
                        let ptr = self.expr()?;
                        self.expect(TokenKind::Comma)?;
                        let len = self.expr()?;
                        ExprKind::PtrSlice { ptr, len }
                    }
                    _ => {
                        self.diags.push(
                            Diagnostic::error("E0203", format!("unknown compile-time builtin `@{}`", name.name), name.span, "unknown builtin")
                                .with_help("expressions support `@collect(Attr)`, `@fields(T)`, `@fields(T, Attr)`, `@schema(T, Attrs...)`, `@embed(\"file\")`, `@embed_dir(\"dir\")`, `@sizeof(T)`, `@alignof(T)` and `@slice(ptr, len)`"),
                        );
                        return Err(());
                    }
                };
                self.expect(TokenKind::RParen)?;
                return Ok(self.pool.add_expr(kind, span.to(self.prev_span())));
            }
            TokenKind::LParen => {
                self.bump();
                let inner = self.expr()?;
                self.expect(TokenKind::RParen)?;
                let full = span.to(self.prev_span());
                self.pool.exprs[inner.idx()].span = full;
                return Ok(inner);
            }
            TokenKind::LBracket => {
                self.bump();
                let mut elems = Vec::new();
                while !self.at(&TokenKind::RBracket) && !self.at(&TokenKind::Eof) {
                    elems.push(self.expr()?);
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                }
                self.expect(TokenKind::RBracket)?;
                let full = span.to(self.prev_span());
                return Ok(self.pool.add_expr(ExprKind::ArrayLit(elems), full));
            }
            _ => {
                self.error_expected("expression");
                return Err(());
            }
        };
        self.bump();
        Ok(self.pool.add_expr(kind, span))
    }
}
