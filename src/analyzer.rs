//! Static safety analysis on the typed AST: mutability, stack-escape (pointer provenance) and nullability checks.

use crate::ast::*;
use crate::binder::{BoundPat, BuiltinCall, Coercion, LocalId, RecvAdjust, Res, Sema, SelfKind};
use crate::diagnostics::{Diagnostic, Diagnostics};
use crate::span::Span;
use crate::types::{Type, TypeId};
use std::collections::HashMap;

/// Provenance of a pointer value: stack local (with scope depth), local arena, `@borrow`/`@view` result (owner local,
/// epoch, `view` flag allowing storage in a local), mutex lock, scoped job, ctx.temp, global or external.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Stack { local: Option<LocalId>, depth: u32, span: Span },
    Arena { arena_local: LocalId, epoch: u32, depth: u32, span: Span },
    /// Result of a `@borrow` / `@view` call: valid until `owner` is mutated (its epoch is bumped).
    /// `view` results may be kept in a local whose block does not outlive the owner.
    Borrowed { owner: Option<LocalId>, epoch: u32, span: Span, view: bool },
    /// Pointer returned by `Mutex.lock()` / `try_lock()`: valid in its block until `unlock()` of the same mutex.
    Locked { key: u32, epoch: u32, depth: u32, span: Span },
    /// `Job<T>` of a `spawn` inside a `scope`: valid until the scope ends.
    ScopedJob { depth: u32, span: Span },
    /// Allocation from `ctx.temp` inside a `parallel for` body: reset after each chunk.
    TempArena { depth: u32, span: Span },
    Global,
    External,
}

impl Origin {
    fn stack_depth(self) -> Option<u32> {
        match self {
            Origin::Stack { depth, .. }
            | Origin::Arena { depth, .. }
            | Origin::Locked { depth, .. }
            | Origin::ScopedJob { depth, .. }
            | Origin::TempArena { depth, .. } => Some(depth),
            _ => None,
        }
    }
}

fn worst(a: Option<Origin>, b: Option<Origin>) -> Option<Origin> {
    if matches!(a, Some(Origin::Borrowed { .. } | Origin::Locked { .. })) {
        return a;
    }
    if matches!(b, Some(Origin::Borrowed { .. } | Origin::Locked { .. })) {
        return b;
    }
    match (a.and_then(|o| o.stack_depth()), b.and_then(|o| o.stack_depth())) {
        (Some(x), Some(y)) => if y > x { b } else { a },
        (Some(_), None) => a,
        (None, Some(_)) => b,
        _ => a.or(b),
    }
}

enum MutError {
    ImmutableLocal(LocalId),
    ImmutableGlobal(String, Span),
    ReadOnlyPointer(ExprId),
    ReadOnlySlice(ExprId),
    ImmutableString,
    NotPlace,
}

/// Reports mutability violations, stack escapes (E0515/E0597) and unchecked nullable use (E0801) in every function of
/// the loaded modules' item lists (code removed by `@if` and synthetic instances are skipped).
pub fn analyze(ast: &AstPool, sema: &Sema, diags: &mut Diagnostics) {
    // Only items of loaded modules: code excluded by `@if` is not in any module's item list.
    for decl_id in ast.modules.iter().flat_map(|m| m.decls.iter().copied()).collect::<Vec<_>>() {
        // Generic instances are checked once on their generic definition.
        if sema.synthetic_decls.contains(&decl_id) {
            continue;
        }
        match &ast.decl(decl_id).kind {
            DeclKind::Func { body, .. } | DeclKind::Test { body, .. } => {
                let mut a = Analyzer {
                    ast,
                    sema,
                    diags,
                    origins: HashMap::new(),
                    arena_epochs: HashMap::new(),
                    borrow_epochs: HashMap::new(),
                    depth: 1,
                    par: Vec::new(),
                    scope_frames: Vec::new(),
                    loop_depth: 0,
                    in_spawn_args: false,
                    skip_capture: false,
                    last_captures: Vec::new(),
                    lock_keys: Vec::new(),
                    lock_epochs: HashMap::new(),
                    blocks: Vec::new(),
                };
                for &l in sema.param_locals.get(&decl_id).into_iter().flatten() {
                    a.origins.insert(l, Some(Origin::External));
                }
                a.stmt(*body);
            }
            _ => {}
        }
    }
}

struct Analyzer<'a> {
    ast: &'a AstPool,
    sema: &'a Sema,
    diags: &'a mut Diagnostics,
    origins: HashMap<LocalId, Option<Origin>>,
    arena_epochs: HashMap<LocalId, u32>,
    borrow_epochs: HashMap<LocalId, u32>,
    depth: u32,
    /// Enclosing `parallel for` bodies (innermost last).
    par: Vec<ParFrame>,
    /// Enclosing `scope` blocks with the places their spawns captured.
    scope_frames: Vec<ScopeFrame>,
    loop_depth: u32,
    /// Analyzing the call of a `spawn` (its arguments are not "later uses").
    in_spawn_args: bool,
    /// Visiting the base of a place whose full path was already checked against captures.
    skip_capture: bool,
    /// Captures registered by the most recent `spawn` (indices into the innermost scope frame).
    last_captures: Vec<usize>,
    /// Mutex places (by source text) that `lock()` pointers refer to, and their unlock counts.
    lock_keys: Vec<String>,
    lock_epochs: HashMap<u32, u32>,
    /// Statements of the enclosing blocks (innermost last), for the `defer ctx.x = old;` exemption.
    blocks: Vec<Vec<StmtId>>,
}

struct ParFrame {
    first_local: u32,
    index_local: Option<LocalId>,
    reduce: Vec<LocalId>,
    /// Depth of the body's locals (for `ctx.temp` allocations).
    depth: u32,
}

#[derive(Clone)]
struct Capture {
    root: LocalId,
    path: Vec<String>,
    mutable: bool,
    span: Span,
    job_local: Option<LocalId>,
    active: bool,
}

struct ScopeFrame {
    captures: Vec<Capture>,
    /// Depth of locals declared directly in the scope body.
    depth: u32,
    loop_depth: u32,
}

/// Element range of a path segment: `[3]` → 3..4, `[2..5]` → 2..5; `None` for fields and `[]` (any index).
fn seg_range(s: &str) -> Option<(u64, u64)> {
    let inner = s.strip_prefix('[')?.strip_suffix(']')?;
    match inner.split_once("..") {
        Some((lo, hi)) => Some((lo.parse().ok()?, hi.parse().ok()?)),
        None => inner.parse::<u64>().ok().map(|i| (i, i + 1)),
    }
}

fn segs_overlap(x: &str, y: &str) -> bool {
    if x == y || x == "[]" || y == "[]" {
        return true;
    }
    match (seg_range(x), seg_range(y)) {
        (Some((a, b)), Some((c, d))) => a < d && c < b,
        _ => false,
    }
}

fn paths_overlap(a: &[String], b: &[String]) -> bool {
    a.iter().zip(b).all(|(x, y)| segs_overlap(x, y))
}

impl Analyzer<'_> {
    fn ty(&self, e: ExprId) -> TypeId {
        self.sema.ty(e)
    }

    fn span(&self, e: ExprId) -> Span {
        self.ast.expr(e).span
    }

    fn is_nullable(&self, t: TypeId) -> bool {
        matches!(self.sema.types.get(t), Type::Ptr { nullable: true, .. })
    }

    fn text(&self, e: ExprId) -> String {
        match &self.ast.expr(e).kind {
            ExprKind::Ident(n) => n.clone(),
            ExprKind::Field { base, name } => format!("{}.{}", self.text(*base), name.name),
            ExprKind::Unary { op: UnOp::Deref, operand } => format!("*{}", self.text(*operand)),
            ExprKind::Index { base, .. } => format!("{}[..]", self.text(*base)),
            ExprKind::Call { callee, .. } => format!("{}(..)", self.text(*callee)),
            ExprKind::Slice { base, .. } => format!("{}[..]", self.text(*base)),
            ExprKind::AddrOf { mutable, operand } => format!("&{}{}", if *mutable { "mut " } else { "" }, self.text(*operand)),
            _ => "this expression".into(),
        }
    }

    fn scoped(&mut self, s: StmtId) {
        self.depth += 1;
        self.stmt(s);
        self.depth -= 1;
    }

    fn stmt(&mut self, s: StmtId) {
        let stmt = self.ast.stmt(s);
        match &stmt.kind {
            StmtKind::Block(stmts) => {
                self.depth += 1;
                self.blocks.push(stmts.clone());
                for st in stmts {
                    self.stmt(*st);
                }
                self.blocks.pop();
                self.depth -= 1;
            }
            StmtKind::Var { init, .. } => {
                if let Some(init) = init {
                    self.last_captures.clear();
                    self.expr(*init);
                    let o = self.origin_of(*init);
                    if let (ExprKind::Spawn { .. }, Some(&l)) = (&self.ast.expr(*init).kind, self.sema.stmt_local.get(&s))
                        && let Some(frame) = self.scope_frames.last_mut()
                    {
                        for &c in &self.last_captures {
                            frame.captures[c].job_local = Some(l);
                        }
                    }
                    if let Some(l) = self.sema.stmt_local.get(&s) {
                        if let Some(Origin::Borrowed { span, view: true, owner: None, .. }) = o {
                            self.diags.push(
                                Diagnostic::error("E0595", "a view of this value cannot be kept in a variable", self.span(*init), "owner is not a local")
                                    .with_label(span, "borrowed here")
                                    .with_note("the compiler can only check uses of a stored view when its owner is a local, a parameter, or a field of one")
                                    .with_help("use the view inline, or take a pointer to the owner in a local first"),
                            );
                        }
                        if let Some(Origin::Borrowed { span, view: false, .. }) = o {
                            self.diags.push(
                                Diagnostic::error("E0595", "borrowed pointer cannot be stored in a variable", self.span(*init), "borrowed pointer")
                                    .with_label(span, "borrowed here")
                                    .with_help("use it inline (e.g. `if (var x = ...) { ... }`), or store an index/handle instead")
                                    .with_note("only results of `@view` functions (such as `List.items()`) may be kept in a local"),
                            );
                        }
                        self.origins.insert(*l, o);
                    }
                }
            }
            StmtKind::Expr(e) => self.expr(*e),
            StmtKind::If { cond, then, els } => {
                match cond {
                    IfCond::Expr(c) => {
                        self.expr(*c);
                        self.scoped(*then);
                    }
                    IfCond::Unwrap { value, .. } => {
                        self.expr(*value);
                        let o = self.origin_of(*value);
                        if let Some(l) = self.sema.stmt_local.get(&s) {
                            self.origins.insert(*l, o);
                        }
                        self.depth += 1;
                        self.stmt(*then);
                        self.depth -= 1;
                    }
                }
                if let Some(e) = els {
                    self.scoped(*e);
                }
            }
            StmtKind::While { cond, body } => {
                self.loop_depth += 1;
                self.loop_body(|a| {
                    a.expr(*cond);
                    a.scoped(*body);
                });
                self.loop_depth -= 1;
            }
            StmtKind::For { kind, body } => {
                self.depth += 1;
                self.for_header(s, kind);
                self.loop_depth += 1;
                self.loop_body(|a| a.stmt(*body));
                self.loop_depth -= 1;
                self.depth -= 1;
            }
            StmtKind::ParFor { kind, body, .. } => {
                self.depth += 1;
                self.for_header(s, kind);
                if let Some(info) = self.sema.par_fors.get(&s) {
                    self.par.push(ParFrame {
                        first_local: info.first_local,
                        index_local: info.index_local,
                        reduce: info.reduce.iter().map(|(_, l)| *l).collect(),
                        depth: self.depth + 1,
                    });
                    let saved_loop = std::mem::replace(&mut self.loop_depth, 0);
                    self.stmt(*body);
                    self.loop_depth = saved_loop;
                    self.par.pop();
                }
                self.depth -= 1;
            }
            StmtKind::Scope(body) => {
                self.scope_frames.push(ScopeFrame { captures: Vec::new(), depth: self.depth + 2, loop_depth: self.loop_depth });
                self.scoped(*body);
                self.scope_frames.pop();
            }
            StmtKind::Match { scrutinee, arms } => {
                self.expr(*scrutinee);
                self.null_check(*scrutinee, self.span(*scrutinee), "matching on");
                let scr_origin = self.origin_of(*scrutinee);
                let bound_arms = self.sema.match_arms.get(&s).cloned().unwrap_or_default();
                for (arm, bpat) in arms.iter().zip(bound_arms.iter()) {
                    self.depth += 1;
                    if let BoundPat::Variant { bindings, .. } = bpat {
                        for (_, l, _) in bindings {
                            self.origins.insert(*l, scr_origin);
                        }
                    } else if let BoundPat::Expr(pe) = bpat {
                        self.expr(*pe);
                    }
                    self.stmt(arm.body);
                    self.depth -= 1;
                }
            }
            StmtKind::Assert { cond, msg } | StmtKind::DebugAssert { cond, msg } => {
                self.expr(*cond);
                self.check_no_side_effects(*cond);
                if let Some(m) = msg {
                    self.expr(*m);
                }
            }
            StmtKind::AssertEq { lhs, rhs } => {
                self.expr(*lhs);
                self.expr(*rhs);
                self.check_no_side_effects(*lhs);
                self.check_no_side_effects(*rhs);
            }
            StmtKind::StaticAssert { .. } => {}
            StmtKind::Panic(msg) => {
                self.expr(*msg);
            }
            StmtKind::Discard(e) => {
                self.expr(*e);
            }
            StmtKind::Return(Some(v)) => {
                self.expr(*v);
                match self.origin_of(*v) {
                    Some(Origin::Stack { local, span, .. }) => {
                        let what = local.map(|l| format!("local variable `{}`", self.sema.local(l).name)).unwrap_or_else(|| "a temporary value".into());
                        let mut d = Diagnostic::error("E0515", format!("cannot return a pointer to {what}"), self.span(*v), "returns a pointer to data owned by the current function")
                            .with_help("return the value itself, or allocate it in memory that outlives the call (a caller-provided `Arena` or pointer)");
                        if span != self.span(*v) {
                            d = d.with_label(span, "the address is taken here");
                        }
                        if let Some(l) = local {
                            let info = self.sema.local(l);
                            d = d.with_label(info.span, format!("`{}` is declared here and dies when the function returns", info.name));
                        }
                        self.diags.push(d);
                    }
                    Some(Origin::Arena { arena_local, span, .. }) => {
                        let info = self.sema.local(arena_local);
                        let mut d = Diagnostic::error(
                            "E0598",
                            format!("cannot return value allocated from local arena `{}`", info.name),
                            self.span(*v),
                            "returns a pointer/slice into a local `Arena`",
                        )
                        .with_label(info.span, format!("arena `{}` is declared here", info.name))
                        .with_help("pass `mut Arena*` as a parameter from the caller if the allocation must outlive this function");
                        if span != self.span(*v) {
                            d = d.with_label(span, "allocated from the arena here");
                        }
                        self.diags.push(d);
                    }
                    Some(Origin::Borrowed { span, .. }) => {
                        let mut d = Diagnostic::error("E0595", "cannot return a borrowed pointer", self.span(*v), "borrowed pointer")
                            .with_help("return a value, index, or handle instead");
                        if span != self.span(*v) {
                            d = d.with_label(span, "borrowed here");
                        }
                        self.diags.push(d);
                    }
                    Some(Origin::Locked { span, .. }) => {
                        self.diags.push(
                            Diagnostic::error("E0912", "cannot return a pointer obtained from `Mutex.lock()`", self.span(*v), "only valid while the mutex is locked")
                                .with_label(span, "locked here")
                                .with_help("return a copy of the data instead"),
                        );
                    }
                    Some(Origin::ScopedJob { span, .. }) => {
                        self.diags.push(
                            Diagnostic::error("E0914", "cannot return a `Job` spawned inside a `scope`", self.span(*v), "the job ends with its scope")
                                .with_label(span, "spawned here")
                                .with_help("call `.wait()` and return its result, or spawn it outside any `scope`"),
                        );
                    }
                    _ => {}
                }
            }
            StmtKind::Return(None) | StmtKind::Break | StmtKind::Continue | StmtKind::Error => {}
            StmtKind::Defer(inner) | StmtKind::ErrDefer(inner) => {
                // Deferred code runs when the block is left: its `reset()`/`unlock()` must not invalidate
                // pointers used by the statements after the `defer`.
                let saved = (self.arena_epochs.clone(), self.borrow_epochs.clone(), self.lock_epochs.clone());
                self.scoped(*inner);
                (self.arena_epochs, self.borrow_epochs, self.lock_epochs) = saved;
            }
            StmtKind::With { target, value, .. } => {
                self.expr(*target);
                self.expr(*value);
                self.require_mutable(*target, stmt.span, Action::Assign);
                self.par_write(*target, stmt.span);
                self.capture_check(*target, true);
                let vo = self.origin_of(*value);
                self.store_inner(*target, vo, *value, true);
                if let Some(owner) = self.borrow_owner(*target) {
                    *self.borrow_epochs.entry(owner).or_insert(0) += 1;
                }
            }
        }
    }

    /// Analyzes a loop body, and again when it resets an arena, mutates a `@borrow`/`@view` owner or
    /// unlocks a mutex: the second pass sees those effects at the top of the next iteration. Only the
    /// second pass's diagnostics are kept.
    fn loop_body(&mut self, mut f: impl FnMut(&mut Self)) {
        let n = self.diags.list.len();
        let before = (self.arena_epochs.clone(), self.borrow_epochs.clone(), self.lock_epochs.clone());
        f(self);
        if (&self.arena_epochs, &self.borrow_epochs, &self.lock_epochs) != (&before.0, &before.1, &before.2) {
            self.diags.list.truncate(n);
            f(self);
        }
    }

    fn for_header(&mut self, s: StmtId, kind: &ForKind) {
        match kind {
            ForKind::Range { start, end, .. } => {
                self.expr(*start);
                self.expr(*end);
            }
            ForKind::Iter { mutable, iter, by_ptr, .. } => {
                self.expr(*iter);
                if *mutable {
                    self.require_mutable(*iter, self.span(*iter), Action::BorrowMut);
                    self.par_write(*iter, self.span(*iter));
                }
                if let Some(fl) = self.sema.for_locals.get(&s) {
                    let iter_origin = match self.sema.types.get(self.ty(*iter)) {
                        // `mut p*` points into the array itself.
                        Type::Array { .. } if *by_ptr => self.addr_origin(*iter, self.span(*iter)),
                        // A by-value element is a copy, like `arr[i]`: it carries what the array holds.
                        Type::Array { .. } => self.origin_of(*iter),
                        // A by-value element is a copy, like `xs[i]`: it does not point into the slice.
                        _ if !*by_ptr => None,
                        _ => self.origin_of(*iter),
                    };
                    self.origins.insert(fl.var, iter_origin);
                }
            }
            ForKind::CStyle { init, cond, step } => {
                if let Some(init) = init {
                    self.stmt(*init);
                }
                if let Some(cond) = cond {
                    self.expr(*cond);
                }
                if let Some(step) = step {
                    self.expr(*step);
                }
            }
        }
    }

    fn null_check(&mut self, ptr_expr: ExprId, at: Span, action: &str) {
        if self.is_nullable(self.ty(ptr_expr)) {
            let name = self.text(ptr_expr);
            let t = self.sema.type_name(self.ty(ptr_expr));
            self.diags.push(
                Diagnostic::error("E0801", format!("{action} nullable pointer `{name}` without checking for null"), at, format!("`{name}` has type `{t}` and may be null"))
                    .with_help(format!("unwrap it first: `if (var p = {name}) {{ ... }}`, or provide a fallback with `{name} ?? other`")),
            );
        }
    }

    fn expr(&mut self, e: ExprId) {
        let ex = self.ast.expr(e);
        let skip = std::mem::replace(&mut self.skip_capture, false);
        if !skip && matches!(ex.kind, ExprKind::Ident(_) | ExprKind::Field { .. } | ExprKind::Index { .. }) {
            self.capture_check(e, false);
        }
        match &ex.kind {
            ExprKind::Ident(_) => {
                if let Res::Local(l) = self.sema.expr_res[e.idx()]
                    && let Some(Origin::Locked { key, epoch, span, .. }) = self.origins.get(&l).copied().flatten()
                    && epoch < self.lock_epochs.get(&key).copied().unwrap_or(0)
                {
                    let m = self.lock_keys[key as usize].clone();
                    self.diags.push(
                        Diagnostic::error("E0912", format!("`{}` is used after `{m}.unlock()`", self.sema.local(l).name), ex.span, "the mutex is no longer held")
                            .with_label(span, "locked here")
                            .with_help("lock it again, or move the use before `unlock()`"),
                    );
                }
                if let Res::Local(l) = self.sema.expr_res[e.idx()]
                    && let Some(Origin::Arena { arena_local, epoch, span, .. }) = self.origins.get(&l).copied().flatten()
                {
                    let cur = self.arena_epochs.get(&arena_local).copied().unwrap_or(0);
                    if epoch < cur {
                        let ainfo = self.sema.local(arena_local);
                        self.diags.push(
                            Diagnostic::error(
                                "E0591",
                                format!("use of arena-allocated value `{}` after `{}.reset()` or `{}.destroy()`", self.sema.local(l).name, ainfo.name, ainfo.name),
                                ex.span,
                                "arena was reset or destroyed after this allocation",
                            )
                            .with_label(span, "allocated from the arena here"),
                        );
                    }
                }
                if let Res::Local(l) = self.sema.expr_res[e.idx()]
                    && let Some(Origin::Borrowed { owner: Some(pl), epoch, span, .. }) = self.origins.get(&l).copied().flatten()
                {
                    let cur = self.borrow_epochs.get(&pl).copied().unwrap_or(0);
                    if epoch < cur {
                        let pinfo = self.sema.local(pl);
                        self.diags.push(
                            Diagnostic::error(
                                "E0595",
                                format!("use of borrowed pointer `{}` after `{}` was mutated", self.sema.local(l).name, pinfo.name),
                                ex.span,
                                format!("mutating `{}` may reallocate or invalidate this pointer", pinfo.name),
                            )
                            .with_label(span, "borrowed here")
                            .with_help("re-fetch the pointer after mutating the owner"),
                        );
                    }
                }
            }
            ExprKind::Field { base, .. } => {
                if matches!(self.sema.expr_res[base.idx()], Res::Namespace) {
                    return;
                }
                self.skip_capture = true;
                self.expr(*base);
                self.null_check(*base, ex.span, "accessing a field through");
            }
            ExprKind::Index { base, index } => {
                self.skip_capture = true;
                self.expr(*base);
                self.expr(*index);
                self.null_check(*base, ex.span, "indexing into");
            }
            ExprKind::Slice { base, start, end } => {
                self.expr(*base);
                self.expr(*start);
                self.expr(*end);
                if matches!(self.sema.types.get(self.ty(e)), Type::Slice { mutable: true, .. }) {
                    self.require_mutable(*base, ex.span, Action::BorrowMut);
                    self.par_write(*base, ex.span);
                }
            }
            ExprKind::Spawn { call } => self.spawn_expr(e, *call),
            ExprKind::ArrayLit(elems) => {
                for el in elems {
                    self.expr(*el);
                }
            }
            ExprKind::Call { callee, args, .. } => {
                if let Some(bc) = self.sema.builtin_calls.get(&e).copied() {
                    if let BuiltinCall::SimdNew(_) = bc {
                        for a in args {
                            self.expr(*a);
                        }
                        return;
                    }
                    let ExprKind::Field { base: recv, name } = &self.ast.expr(*callee).kind else { unreachable!() };
                    let recv = *recv;
                    match bc {
                        BuiltinCall::SimdNew(_) => unreachable!(),
                        BuiltinCall::Simd(op, _) => {
                            use crate::binder::SimdOp;
                            match op {
                                SimdOp::Zero | SimdOp::Splat | SimdOp::Load | SimdOp::LoadSlice => {
                                    for a in args {
                                        self.expr(*a);
                                    }
                                    if op == SimdOp::Load && let Some(&p) = args.first() {
                                        self.null_check(p, self.span(p), "loading SIMD vector from");
                                    }
                                }
                                SimdOp::Store | SimdOp::StoreSlice => {
                                    self.expr(recv);
                                    self.null_check(recv, self.span(recv), "calling a method through");
                                    for a in args {
                                        self.expr(*a);
                                    }
                                    if op == SimdOp::Store && let Some(&p) = args.first() {
                                        self.null_check(p, self.span(p), "storing SIMD vector to");
                                    }
                                }
                                _ => {
                                    self.expr(recv);
                                    self.null_check(recv, self.span(recv), "calling a method through");
                                    for a in args {
                                        self.expr(*a);
                                    }
                                }
                            }
                        }
                        BuiltinCall::ArenaCreate | BuiltinCall::StringFormat => {
                            for a in args {
                                self.expr(*a);
                            }
                        }
                        BuiltinCall::ArenaAlloc(_) | BuiltinCall::ArenaAllocSlice(_) | BuiltinCall::ArenaReset | BuiltinCall::ArenaDestroy => {
                            self.expr(recv);
                            self.null_check(recv, self.span(recv), "calling a method through");
                            if !self.sema.types.is_ptr(self.ty(recv)) {
                                self.require_mutable(recv, name.span, Action::MutMethod(&name.name));
                            } else if let Some((_, false, _)) = self.sema.types.pointee(self.ty(recv)) {
                                self.read_only_ptr_error(recv, name.span, &format!("cannot call mutating method `{}` through a read-only `Arena*`", name.name));
                            }
                            if !self.is_ctx_temp(recv) {
                                self.par_write(recv, name.span);
                            }
                            for a in args {
                                self.expr(*a);
                            }
                            if matches!(bc, BuiltinCall::ArenaReset | BuiltinCall::ArenaDestroy)
                                && let Some(al) = self.receiver_local(recv)
                            {
                                *self.arena_epochs.entry(al).or_insert(0) += 1;
                            }
                        }
                        BuiltinCall::Atomic(op, _) => {
                            self.expr(recv);
                            self.null_check(recv, self.span(recv), "calling a method through");
                            // Atomics are shared state by design: usable through read-only pointers, but the
                            // object itself must not be an immutable (C `const`) variable.
                            if op.mutates()
                                && let Err(MutError::ImmutableLocal(_) | MutError::ImmutableGlobal(..)) = self.place_mutability(recv)
                            {
                                self.require_mutable(recv, name.span, Action::MutMethod(&name.name));
                            }
                            for a in args {
                                self.expr(*a);
                            }
                        }
                        BuiltinCall::MutexLock(_) | BuiltinCall::MutexTryLock(_) | BuiltinCall::MutexUnlock(_) => {
                            self.expr(recv);
                            self.lock_key(recv);
                            self.null_check(recv, self.span(recv), "calling a method through");
                            // A mutex is shared state by design: lockable through read-only pointers, but the
                            // object itself must not be an immutable (C `const`) variable.
                            if let Err(MutError::ImmutableLocal(_) | MutError::ImmutableGlobal(..)) = self.place_mutability(recv) {
                                self.require_mutable(recv, name.span, Action::MutMethod(&name.name));
                            }
                            if matches!(bc, BuiltinCall::MutexUnlock(_)) {
                                let key = self.lock_key(recv);
                                *self.lock_epochs.entry(key).or_insert(0) += 1;
                            }
                        }
                        BuiltinCall::JobWait(_) | BuiltinCall::JobDone(_) => {
                            self.expr(recv);
                            if matches!(bc, BuiltinCall::JobWait(_))
                                && let Res::Local(l) = self.sema.expr_res[recv.idx()]
                            {
                                for frame in &mut self.scope_frames {
                                    for c in &mut frame.captures {
                                        if c.job_local == Some(l) {
                                            c.active = false;
                                        }
                                    }
                                }
                            }
                        }
                        BuiltinCall::ParWorkerCount | BuiltinCall::ParSetWorkerCount => {
                            for a in args {
                                self.expr(*a);
                            }
                        }
                    }
                    return;
                }
                if let Some(mc) = self.sema.method_calls.get(&e).copied() {
                    let ExprKind::Field { base: recv, name } = &self.ast.expr(*callee).kind else { unreachable!() };
                    let recv = *recv;
                    self.expr(recv);
                    self.null_check(recv, self.span(recv), "calling a method through");
                    let finfo = self.sema.func(mc.func);
                    if mc.adjust == RecvAdjust::AddrOfMut || (mc.adjust == RecvAdjust::None && finfo.self_kind == Some(SelfKind::MutPtr)) {
                        self.par_write(recv, name.span);
                        self.capture_check(recv, true);
                    }
                    match mc.adjust {
                        RecvAdjust::AddrOfMut => self.require_mutable(recv, name.span, Action::MutMethod(&name.name)),
                        // A temporary receiver (`os.env("HOME").is_some()`) gets storage for the rest of the
                        // block, unless the result could point into it or a job could outlive it.
                        RecvAdjust::AddrOf => {
                            if self.place_mutability(recv).is_err_and(|e| matches!(e, MutError::NotPlace))
                                && !matches!(self.ast.expr(recv).kind, ExprKind::StructLit { .. })
                                && (self.in_spawn_args || self.may_point(finfo.ret, &mut Vec::new()))
                            {
                                self.temp_receiver(recv, &name.name);
                            }
                        }
                        RecvAdjust::None if finfo.self_kind == Some(SelfKind::MutPtr) => {
                            if let Some((_, false, _)) = self.sema.types.pointee(self.ty(recv)) {
                                self.read_only_ptr_error(recv, name.span, &format!("cannot call mutating method `{}` through a read-only pointer", name.name));
                            }
                        }
                        _ => {}
                    }
                } else {
                    self.expr(*callee);
                    if let Some(&(iface, idx)) = self.sema.iface_calls.get(&e)
                        && self.sema.ifaces[&iface].methods[idx].mut_self
                        && let ExprKind::Field { base: recv, name } = &self.ast.expr(*callee).kind
                    {
                        self.par_write(*recv, name.span);
                    }
                    // `x.m()` on a bounded type parameter whose interface method takes `mut self`.
                    if self.sema.bound_calls.get(&e) == Some(&true)
                        && let ExprKind::Field { base: recv, name } = &self.ast.expr(*callee).kind
                        && !self.sema.types.is_ptr(self.ty(*recv))
                    {
                        self.require_mutable(*recv, name.span, Action::MutMethod(&name.name));
                    }
                }
                for a in args {
                    self.expr(*a);
                }
                // Automatic `@borrow` invalidation: any non-`@borrow` call taking a `mut` pointer
                // receiver or `mut` pointer argument bumps the owner's epoch.
                if let Some(mc) = self.sema.method_calls.get(&e).copied() {
                    let finfo = self.sema.func(mc.func);
                    if !finfo.is_borrow
                        && (mc.adjust == RecvAdjust::AddrOfMut || (mc.adjust == RecvAdjust::None && finfo.self_kind == Some(SelfKind::MutPtr)))
                        && let ExprKind::Field { base: recv, .. } = &self.ast.expr(*callee).kind
                        && let Some(owner) = self.borrow_owner(*recv)
                    {
                        *self.borrow_epochs.entry(owner).or_insert(0) += 1;
                    }
                    if !finfo.is_borrow {
                        for (i, &a) in args.iter().enumerate() {
                            if finfo.params.get(i + 1).is_some_and(|p| matches!(self.sema.types.get(p.ty), Type::Ptr { mutable: true, .. }))
                                && let Some(owner) = self.borrow_owner(a)
                            {
                                *self.borrow_epochs.entry(owner).or_insert(0) += 1;
                            }
                        }
                    }
                } else if let Res::Func(fid) = self.sema.expr_res[callee.idx()] {
                    let finfo = self.sema.func(fid);
                    if !finfo.is_borrow {
                        for (i, &a) in args.iter().enumerate() {
                            if finfo.params.get(i).is_some_and(|p| matches!(self.sema.types.get(p.ty), Type::Ptr { mutable: true, .. }))
                                && let Some(owner) = self.borrow_owner(a)
                            {
                                *self.borrow_epochs.entry(owner).or_insert(0) += 1;
                            }
                        }
                    }
                }
            }
            ExprKind::Unary { op, operand } => {
                self.expr(*operand);
                if *op == UnOp::Deref {
                    self.null_check(*operand, ex.span, "dereferencing");
                }
            }
            ExprKind::AddrOf { mutable, operand } => {
                self.expr(*operand);
                if *mutable {
                    self.require_mutable(*operand, ex.span, Action::BorrowMut);
                    self.par_write(*operand, ex.span);
                    self.capture_check(*operand, true);
                } else if matches!(self.place_mutability(*operand), Err(MutError::NotPlace))
                    && !matches!(self.ast.expr(*operand).kind, ExprKind::StructLit { .. })
                {
                    self.temp_address(*operand);
                }
            }
            ExprKind::Binary { lhs, rhs, .. } | ExprKind::Coalesce { lhs, rhs } => {
                self.expr(*lhs);
                self.expr(*rhs);
            }
            ExprKind::Assign { op, target, value } => {
                // `x = v` overwrites a local without reading it: no use-after-reset/mutation check.
                let overwrite = op.is_none() && matches!(self.ast.expr(*target).kind, ExprKind::Ident(_));
                if !overwrite {
                    self.expr(*target);
                }
                self.expr(*value);
                self.require_mutable(*target, ex.span, Action::Assign);
                self.par_write(*target, ex.span);
                self.capture_check(*target, true);
                let vo = self.origin_of(*value);
                self.store(*target, vo, *value);
                if let Some(owner) = self.borrow_owner(*target) {
                    *self.borrow_epochs.entry(owner).or_insert(0) += 1;
                }
            }
            ExprKind::Cast { expr, .. } => self.expr(*expr),
            ExprKind::StructLit { fields, .. } => {
                for (_, v) in fields {
                    self.expr(*v);
                }
            }
            ExprKind::PtrSlice { ptr, len } => {
                self.expr(*ptr);
                self.expr(*len);
                self.null_check(*ptr, ex.span, "slicing");
            }
            ExprKind::Try { operand } => self.expr(*operand),
            ExprKind::Catch { operand, handler, .. } => {
                self.expr(*operand);
                let o = self.origin_of(*operand);
                if let Some(&l) = self.sema.catch_locals.get(&e) {
                    self.origins.insert(l, o);
                }
                // Same depth as the binder: the catch scope holds the binding, the handler block nests inside.
                self.depth += 1;
                self.stmt(*handler);
                self.depth -= 1;
            }
            ExprKind::Int(_)
            | ExprKind::Float(_)
            | ExprKind::Str(_)
            | ExprKind::Char(_)
            | ExprKind::Bool(_)
            | ExprKind::Null
            | ExprKind::Collect { .. }
            | ExprKind::Fields { .. }
            | ExprKind::Schema { .. }
            | ExprKind::Embed { .. }
            | ExprKind::TypeLayout { .. }
            | ExprKind::Error => {}
        }
    }

    /// Root local and path (`w.bodies[]`) of a place expression, for spawn capture checks.
    fn place_path(&self, e: ExprId) -> Option<(LocalId, Vec<String>)> {
        match &self.ast.expr(e).kind {
            ExprKind::Ident(_) => match self.sema.expr_res[e.idx()] {
                Res::Local(l) => Some((l, Vec::new())),
                _ => None,
            },
            ExprKind::Field { base, name } => {
                if !matches!(self.sema.expr_res[e.idx()], Res::None) || matches!(self.sema.expr_res[base.idx()], Res::Namespace) {
                    return None;
                }
                let (l, mut p) = self.place_path(*base)?;
                p.push(name.name.clone());
                Some((l, p))
            }
            ExprKind::Index { base, index } => {
                let (l, mut p) = self.place_path(*base)?;
                p.push(match self.ast.expr(*index).kind {
                    ExprKind::Int(v) => format!("[{v}]"),
                    _ => "[]".into(),
                });
                Some((l, p))
            }
            ExprKind::Unary { op: UnOp::Deref, operand } => self.place_path(*operand),
            _ => None,
        }
    }

    /// E0904: a use of a place captured by a still-running spawn of an enclosing `scope`. Reads conflict with
    /// `&mut` captures, writes (`write`) with read-only captures.
    fn capture_check(&mut self, e: ExprId, write: bool) {
        if self.in_spawn_args || self.scope_frames.is_empty() {
            return;
        }
        let Some((root, path)) = self.place_path(e) else { return };
        let hit = self
            .scope_frames
            .iter()
            .flat_map(|f| f.captures.iter())
            .find(|c| c.active && c.root == root && c.mutable != write && paths_overlap(&c.path, &path))
            .cloned();
        if let Some(c) = hit {
            let text = self.text(e);
            let (msg, label) = if write {
                (format!("`{text}` is modified while a spawned job may still be reading it"), "borrowed by a spawn here")
            } else {
                (format!("`{text}` is used while a spawned job may still be writing it"), "borrowed mutably by a spawn here")
            };
            self.diags.push(
                Diagnostic::error("E0904", msg, self.span(e), "conflicting use inside the `scope`")
                    .with_label(c.span, label)
                    .with_help("use it after the `scope` ends, or after `.wait()` on the job"),
            );
        }
    }

    /// E0902: a write inside a `parallel for` body to state shared by all iterations.
    fn par_write(&mut self, place: ExprId, at: Span) {
        let Some(frame) = self.par.last() else { return };
        let Some((name, decl)) = self.shared_root(place, frame) else { return };
        let text = self.text(place);
        let mut d = Diagnostic::error("E0902", format!("cannot write to `{text}` inside a `parallel for` body"), at, format!("`{name}` is shared by all iterations"));
        if let Some(sp) = decl {
            d = d.with_label(sp, "declared outside the loop here");
        }
        d = d.with_help("write through the element binding (`mut p*`), to `out[i]` with the loop index, to an `atomic<T>`, a `Mutex<T>`, `ctx`, or a `reduce(op: var)` variable");
        self.diags.push(d);
    }

    /// The outer local / global a written place belongs to, or `None` if the write is private to the iteration.
    fn shared_root(&self, e: ExprId, frame: &ParFrame) -> Option<(String, Option<Span>)> {
        match &self.ast.expr(e).kind {
            ExprKind::Ident(n) => match self.sema.expr_res[e.idx()] {
                Res::Local(l) if l.0 < frame.first_local && !frame.reduce.contains(&l) => Some((n.clone(), Some(self.sema.local(l).span))),
                Res::Global(g) => Some((self.sema.global(g).name.clone(), Some(self.sema.global(g).span))),
                Res::CValue(ref c) => Some((c.clone(), None)),
                _ => None,
            },
            ExprKind::Field { base, .. } => match self.sema.expr_res[e.idx()] {
                Res::Global(g) => Some((self.sema.global(g).name.clone(), Some(self.sema.global(g).span))),
                Res::CValue(ref c) => Some((c.clone(), None)),
                Res::Ctx(_) => None,
                _ if matches!(self.sema.expr_res[base.idx()], Res::Namespace) => None,
                _ => self.shared_root(*base, frame),
            },
            ExprKind::Index { base, index } => {
                if let (ExprKind::Ident(_), Res::Local(l)) = (&self.ast.expr(*index).kind, &self.sema.expr_res[index.idx()])
                    && Some(*l) == frame.index_local
                {
                    return None;
                }
                self.shared_root(*base, frame)
            }
            ExprKind::Unary { op: UnOp::Deref, operand } => self.shared_root(*operand, frame),
            ExprKind::Slice { base, .. } | ExprKind::Cast { expr: base, .. } | ExprKind::AddrOf { operand: base, .. } => self.shared_root(*base, frame),
            _ => None,
        }
    }

    fn is_ctx_temp(&self, e: ExprId) -> bool {
        matches!(self.sema.expr_res[e.idx()], Res::Ctx(0))
    }

    fn lock_key(&mut self, recv: ExprId) -> u32 {
        let t = self.text(recv);
        match self.lock_keys.iter().position(|k| *k == t) {
            Some(i) => i as u32,
            None => {
                self.lock_keys.push(t);
                self.lock_keys.len() as u32 - 1
            }
        }
    }

    /// `spawn f(args)`: detached spawns may not borrow short-lived data (E0911); spawns inside a `scope`
    /// register their borrowed places (E0903 on conflicting `&mut`, E0904 on later uses).
    fn spawn_expr(&mut self, e: ExprId, call: ExprId) {
        self.last_captures.clear();
        let saved = std::mem::replace(&mut self.in_spawn_args, true);
        self.expr(call);
        self.in_spawn_args = saved;
        let Some(info) = self.sema.spawns.get(&e).copied() else { return };
        let ExprKind::Call { callee, args, .. } = &self.ast.expr(call).kind else { return };
        // (argument, borrowed place, mutable) for every argument that lends out memory.
        let mut lent: Vec<(ExprId, Option<ExprId>, bool)> = Vec::new();
        if let Some(mc) = self.sema.method_calls.get(&call)
            && let ExprKind::Field { base: recv, .. } = &self.ast.expr(*callee).kind
        {
            match mc.adjust {
                RecvAdjust::AddrOf | RecvAdjust::AddrOfMut => lent.push((*recv, Some(*recv), mc.adjust == RecvAdjust::AddrOfMut)),
                RecvAdjust::None if self.sema.types.is_ptr(self.ty(*recv)) => {
                    let m = self.sema.types.pointee(self.ty(*recv)).is_some_and(|p| p.1);
                    lent.push((*recv, Some(*recv), m));
                }
                _ => {}
            }
        }
        for &a in args {
            let at = self.ty(a);
            let place = match &self.ast.expr(a).kind {
                ExprKind::AddrOf { mutable, operand } => Some((*operand, *mutable)),
                ExprKind::Slice { base, .. } => Some((*base, matches!(self.sema.types.get(at), Type::Slice { mutable: true, .. }))),
                _ if matches!(self.sema.coercions.get(&a), Some(Coercion::ArrayToSlice { .. })) => Some((a, false)),
                ExprKind::Ident(_) if matches!(self.sema.types.get(at), Type::Ptr { .. } | Type::Slice { .. }) => {
                    let m = matches!(self.sema.types.get(at), Type::Ptr { mutable: true, .. } | Type::Slice { mutable: true, .. });
                    Some((a, m))
                }
                _ => None,
            };
            lent.push((a, place.map(|p| p.0), place.is_some_and(|p| p.1)));
        }
        if !info.scoped {
            let recv_borrowed = self.sema.method_calls.get(&call).filter(|mc| matches!(mc.adjust, RecvAdjust::AddrOf | RecvAdjust::AddrOfMut)).is_some();
            for (i, (a, _, _)) in lent.iter().enumerate() {
                let o = if i == 0 && recv_borrowed { self.addr_origin(*a, self.span(*a)) } else { self.origin_of(*a) };
                if matches!(o, Some(Origin::Stack { .. } | Origin::Arena { .. } | Origin::Borrowed { .. } | Origin::Locked { .. } | Origin::ScopedJob { .. } | Origin::TempArena { .. })) {
                    self.diags.push(
                        Diagnostic::error("E0911", format!("a detached `spawn` cannot borrow `{}`", self.text(*a)), self.span(*a), "may not live as long as the job")
                            .with_help("put the spawn inside `scope { ... }` so it joins before the data dies, or pass data that lives in a global or on the heap"),
                    );
                }
            }
            return;
        }
        let Some(frame_idx) = self.scope_frames.len().checked_sub(1) else { return };
        for (a, place, mutable) in lent {
            let Some(p) = place else { continue };
            let Some((root, mut path)) = self.place_path(p) else { continue };
            // `xs[0..50]` / `xs[50..100]`: literal slice bounds narrow the borrow.
            if let ExprKind::Slice { start, end, .. } = &self.ast.expr(a).kind
                && let (ExprKind::Int(lo), ExprKind::Int(hi)) = (&self.ast.expr(*start).kind, &self.ast.expr(*end).kind)
            {
                path.push(format!("[{lo}..{hi}]"));
            }
            let span = self.span(a);
            let frame = &self.scope_frames[frame_idx];
            let conflict = frame.captures.iter().find(|c| c.active && c.root == root && (c.mutable || mutable) && paths_overlap(&c.path, &path)).map(|c| c.span);
            let in_loop = self.loop_depth > frame.loop_depth && mutable && !path.iter().any(|s| s == "[]");
            if let Some(prev) = conflict {
                self.diags.push(
                    Diagnostic::error("E0903", format!("`{}` is borrowed by two spawns in this `scope`", self.text(p)), span, "conflicting borrow")
                        .with_label(prev, "also borrowed by this spawn")
                        .with_help("give each job a disjoint part (e.g. `&mut w.bodies` and `&mut w.audio`), or use `parallel for` to split a slice"),
                );
            } else if in_loop {
                self.diags.push(
                    Diagnostic::error("E0903", format!("every iteration spawns a job with the same `&mut {}`", self.text(p)), span, "shared by all jobs from this loop")
                        .with_help("pass a different element per iteration (e.g. `&mut parts[i]`), or use `parallel for`"),
                );
            }
            let frame = &mut self.scope_frames[frame_idx];
            frame.captures.push(Capture { root, path, mutable, span, job_local: None, active: true });
            self.last_captures.push(frame.captures.len() - 1);
        }
    }

    fn receiver_local(&self, recv: ExprId) -> Option<LocalId> {
        match &self.ast.expr(recv).kind {
            ExprKind::Ident(_) => match self.sema.expr_res[recv.idx()] {
                Res::Local(l) if !self.sema.types.is_ptr(self.sema.local(l).ty) => Some(l),
                _ => None,
            },
            ExprKind::AddrOf { operand, .. } => self.receiver_local(*operand),
            _ => None,
        }
    }

    /// Root local for `@borrow` invalidation tracking (works for both value locals and pointer locals).
    fn borrow_owner(&self, expr: ExprId) -> Option<LocalId> {
        match &self.ast.expr(expr).kind {
            ExprKind::Ident(_) => match self.sema.expr_res[expr.idx()] {
                Res::Local(l) => Some(l),
                _ => None,
            },
            ExprKind::AddrOf { operand, .. } | ExprKind::Unary { op: UnOp::Deref, operand } => self.borrow_owner(*operand),
            // `self.items.push(..)` mutates (and `self.items.items()` borrows from) the root `self`.
            ExprKind::Field { base, .. } => self.borrow_owner(*base),
            ExprKind::Index { base, .. } if matches!(self.sema.types.get(self.ty(*base)), Type::Array { .. }) => self.borrow_owner(*base),
            _ => None,
        }
    }

    /// E0745 for a method with a `T*` receiver called on a temporary whose result may point into it.
    fn temp_receiver(&mut self, e: ExprId, method: &str) {
        self.diags.push(
            Diagnostic::error("E0745", format!("cannot call `{method}` on a temporary value"), self.span(e), "this value only lives until the end of the statement")
                .with_help("store it in a local variable first: the method returns a pointer, slice, string or interface that could point into the temporary"),
        );
    }

    /// Whether a value of type `t` can hold a pointer (pointers, slices, strings, interfaces, arenas, and
    /// structs, arrays or tagged unions containing one).
    fn may_point(&self, t: TypeId, seen: &mut Vec<TypeId>) -> bool {
        if seen.contains(&t) {
            return false;
        }
        seen.push(t);
        match self.sema.types.get(t).clone() {
            Type::Ptr { .. } | Type::Slice { .. } | Type::String | Type::Iface { .. } | Type::Arena | Type::Mutex(_) | Type::Job(_) | Type::CNamed(_) | Type::CppRecord { .. } | Type::CUnknown | Type::Param(_) => true,
            Type::Array { elem, .. } | Type::Atomic(elem) => self.may_point(elem, seen),
            Type::Struct(d) => self.sema.structs.get(&d).is_none_or(|s| s.fields.iter().any(|f| self.may_point(f.ty, seen))),
            Type::Enum(d) => self.sema.enums.get(&d).is_none_or(|en| en.variants.iter().any(|v| v.fields.iter().any(|f| self.may_point(f.ty, seen)))),
            Type::Error | Type::Void | Type::Bool | Type::Int(_) | Type::F32 | Type::F64 | Type::CChar | Type::Null | Type::Fn { .. } | Type::CppEnum { .. } | Type::Simd { .. } | Type::Distinct(_) => false,
        }
    }

    fn temp_address(&mut self, e: ExprId) {
        self.diags.push(
            Diagnostic::error("E0745", "cannot take the address of a temporary value", self.span(e), "this value has no storage location")
                .with_help("store it in a local variable first"),
        );
    }

    fn place_mutability(&self, e: ExprId) -> Result<(), MutError> {
        match &self.ast.expr(e).kind {
            ExprKind::Ident(_) => match &self.sema.expr_res[e.idx()] {
                Res::Local(l) => {
                    if self.sema.local(*l).mutable { Ok(()) } else { Err(MutError::ImmutableLocal(*l)) }
                }
                Res::Global(g) => {
                    let info = self.sema.global(*g);
                    if info.mutable { Ok(()) } else { Err(MutError::ImmutableGlobal(info.name.clone(), info.span)) }
                }
                Res::CValue(_) => Ok(()),
                _ => Err(MutError::NotPlace),
            },
            ExprKind::Field { base, .. } => {
                match &self.sema.expr_res[e.idx()] {
                    Res::CValue(_) | Res::Ctx(_) => return Ok(()),
                    Res::Global(g) => {
                        let info = self.sema.global(*g);
                        return if info.mutable { Ok(()) } else { Err(MutError::ImmutableGlobal(info.name.clone(), info.span)) };
                    }
                    _ => {}
                }
                match self.sema.types.get(self.ty(*base)) {
                    Type::Ptr { mutable: true, .. } => Ok(()),
                    Type::Ptr { mutable: false, .. } => Err(MutError::ReadOnlyPointer(*base)),
                    Type::String => Err(MutError::ImmutableString),
                    _ => self.place_mutability(*base),
                }
            }
            ExprKind::Unary { op: UnOp::Deref, operand } => match self.sema.types.get(self.ty(*operand)) {
                Type::Ptr { mutable: false, .. } => Err(MutError::ReadOnlyPointer(*operand)),
                _ => Ok(()),
            },
            ExprKind::Index { base, .. } => {
                let bt = self.ty(*base);
                let target = match self.sema.types.get(bt) {
                    Type::Ptr { pointee, mutable, .. } => {
                        if !*mutable {
                            return Err(MutError::ReadOnlyPointer(*base));
                        }
                        *pointee
                    }
                    _ => bt,
                };
                match self.sema.types.get(target) {
                    Type::String => Err(MutError::ImmutableString),
                    Type::Slice { mutable: true, .. } => Ok(()),
                    Type::Slice { mutable: false, .. } => Err(MutError::ReadOnlySlice(*base)),
                    Type::Array { .. } | Type::Simd { .. } => {
                        if self.sema.types.is_ptr(bt) {
                            Ok(())
                        } else {
                            self.place_mutability(*base)
                        }
                    }
                    _ => Err(MutError::NotPlace),
                }
            }
            _ => Err(MutError::NotPlace),
        }
    }

    fn read_only_ptr_error(&mut self, ptr: ExprId, at: Span, msg: &str) {
        let mut d = Diagnostic::error("E0594", msg.to_string(), at, format!("`{}` is a read-only pointer", self.text(ptr)));
        let t = self.ty(ptr);
        let pointee_name = self.sema.types.pointee(t).map(|(p, _, _)| self.sema.type_name(p)).unwrap_or_default();
        if let Res::Local(l) = self.sema.expr_res[ptr.idx()] {
            let info = self.sema.local(l);
            d = d.with_label(info.span, format!("`{}` is declared as `{}`", info.name, self.sema.type_name(info.ty)));
            d = d.with_help(format!("declare it as `mut {pointee_name}* {}` and pass `&mut ...`", info.name));
        } else {
            d = d.with_help(format!("mutation requires a `mut {pointee_name}*` pointer"));
        }
        self.diags.push(d);
    }

    fn require_mutable(&mut self, place: ExprId, at: Span, action: Action) {
        let Err(err) = self.place_mutability(place) else { return };
        let text = self.text(place);
        match err {
            MutError::ImmutableLocal(l) => {
                let info = self.sema.local(l).clone();
                let whole = matches!(self.ast.expr(place).kind, ExprKind::Ident(_));
                let (code, msg, label) = match action {
                    Action::Assign if whole => ("E0384", format!("cannot assign to immutable variable `{}`", info.name), "cannot assign to an immutable variable".to_string()),
                    Action::Assign => ("E0384", format!("cannot assign to `{text}`, as `{}` is not declared as `mut`", info.name), "cannot assign".to_string()),
                    Action::BorrowMut => ("E0596", format!("cannot borrow `{text}` as mutable, as `{}` is not declared as `mut`", info.name), "cannot borrow as mutable".to_string()),
                    Action::MutMethod(m) => ("E0596", format!("cannot call mutating method `{m}` on `{text}`, as `{}` is not declared as `mut`", info.name), format!("`{m}` takes `mut {}* self`", self.sema.type_name(info.ty))),
                };
                let decl_label = if info.is_param { format!("parameter `{}` is immutable", info.name) } else { format!("`{}` is declared immutable here", info.name) };
                let help = format!("make it mutable: `mut {} {}`", self.sema.type_name(info.ty), info.name);
                self.diags.push(Diagnostic::error(code, msg, at, label).with_label(info.span, decl_label).with_help(help));
            }
            MutError::ImmutableGlobal(name, span) => {
                self.diags.push(
                    Diagnostic::error("E0384", format!("cannot mutate immutable global `{name}`"), at, "global is immutable")
                        .with_label(span, "declared here")
                        .with_help("declare it `mut` to allow mutation"),
                );
            }
            MutError::ReadOnlyPointer(ptr) => {
                let msg = match action {
                    Action::Assign => format!("cannot assign to `{text}`, which is behind a read-only pointer"),
                    Action::BorrowMut => format!("cannot borrow `{text}` as mutable, as it is behind a read-only pointer"),
                    Action::MutMethod(m) => format!("cannot call mutating method `{m}` on `{text}`, which is behind a read-only pointer"),
                };
                self.read_only_ptr_error(ptr, at, &msg);
            }
            MutError::ReadOnlySlice(slice_expr) => {
                let msg = format!("cannot mutate `{text}`, which is a read-only slice");
                let mut d = Diagnostic::error("E0594", msg, at, format!("`{}` is a read-only slice", self.text(slice_expr)));
                d = d.with_help("use a mutable slice `mut T[]` to mutate elements");
                self.diags.push(d);
            }
            MutError::ImmutableString => {
                self.diags.push(Diagnostic::error("E0594", format!("cannot mutate `{text}`"), at, "string data is immutable").with_note("`string` is an immutable byte slice"));
            }
            MutError::NotPlace => {
                let (code, msg) = match action {
                    Action::Assign => ("E0070", "invalid left-hand side of assignment".to_string()),
                    _ => ("E0745", "cannot take a mutable address of a temporary value".to_string()),
                };
                self.diags.push(Diagnostic::error(code, msg, self.span(place), "cannot be assigned to or borrowed").with_help("only variables, fields and dereferenced pointers are places"));
            }
        }
    }

    fn origin_of(&self, e: ExprId) -> Option<Origin> {
        if matches!(self.sema.coercions.get(&e), Some(Coercion::ArrayToSlice { .. }))
            && !matches!(self.ast.expr(e).kind, ExprKind::AddrOf { .. })
        {
            return self.addr_origin(e, self.span(e));
        }
        match &self.ast.expr(e).kind {
            ExprKind::AddrOf { operand, .. } => self.addr_origin(*operand, self.span(e)),
            ExprKind::Slice { base, .. } => match self.sema.types.get(self.ty(*base)) {
                Type::Array { .. } => self.addr_origin(*base, self.span(e)),
                _ => self.origin_of(*base),
            },
            ExprKind::ArrayLit(elems) => elems.iter().fold(None, |acc, v| worst(acc, self.origin_of(*v))),
            ExprKind::Index { base, .. } => match self.sema.types.get(self.ty(*base)) {
                Type::Array { .. } => self.origin_of(*base),
                _ => None,
            },
            ExprKind::Ident(_) => match &self.sema.expr_res[e.idx()] {
                Res::Local(l) => self.origins.get(l).copied().flatten(),
                Res::Global(_) => Some(Origin::Global),
                _ => None,
            },
            ExprKind::Field { base, .. } => {
                if matches!(self.sema.expr_res[base.idx()], Res::Namespace) || self.sema.types.is_ptr(self.ty(*base)) {
                    None
                } else {
                    self.origin_of(*base)
                }
            }
            // `p as usize` is a plain integer: it carries no lifetime.
            ExprKind::Cast { expr, .. } if self.sema.types.is_ptr(self.ty(e)) => self.origin_of(*expr),
            ExprKind::Cast { .. } => None,
            ExprKind::PtrSlice { ptr, .. } => self.origin_of(*ptr),
            ExprKind::StructLit { fields, .. } => fields.iter().fold(None, |acc, (_, v)| worst(acc, self.origin_of(*v))),
            ExprKind::Coalesce { lhs, rhs } => worst(self.origin_of(*lhs), self.origin_of(*rhs)),
            ExprKind::Assign { value, .. } => self.origin_of(*value),
            ExprKind::Str(_) | ExprKind::Embed { .. } => Some(Origin::Global),
            ExprKind::Spawn { .. } => match (self.sema.spawns.get(&e), self.scope_frames.last()) {
                (Some(info), Some(frame)) if info.scoped => Some(Origin::ScopedJob { depth: frame.depth, span: self.span(e) }),
                _ => None,
            },
            ExprKind::Call { callee, args, .. } => {
                if let Some(bc) = self.sema.builtin_calls.get(&e).copied() {
                    if matches!(bc, BuiltinCall::SimdNew(_) | BuiltinCall::Simd(..)) {
                        return None;
                    }
                    let ExprKind::Field { base: recv, .. } = &self.ast.expr(*callee).kind else { unreachable!() };
                    match bc {
                        BuiltinCall::ArenaAlloc(_) | BuiltinCall::ArenaAllocSlice(_) if self.is_ctx_temp(*recv) => {
                            return self.par.last().map(|f| Origin::TempArena { depth: f.depth, span: self.span(e) }).or(Some(Origin::External));
                        }
                        BuiltinCall::StringFormat if args.first().is_some_and(|a| matches!(&self.ast.expr(*a).kind, ExprKind::AddrOf { operand, .. } if self.is_ctx_temp(*operand)) || self.is_ctx_temp(*a)) => {
                            return self.par.last().map(|f| Origin::TempArena { depth: f.depth, span: self.span(e) }).or(Some(Origin::External));
                        }
                        BuiltinCall::MutexLock(_) | BuiltinCall::MutexTryLock(_) => {
                            let t = self.text(*recv);
                            let key = self.lock_keys.iter().position(|k| *k == t).map(|i| i as u32).unwrap_or(u32::MAX);
                            let epoch = self.lock_epochs.get(&key).copied().unwrap_or(0);
                            return Some(Origin::Locked { key, epoch, depth: self.depth, span: self.span(e) });
                        }
                        BuiltinCall::ArenaAlloc(_) | BuiltinCall::ArenaAllocSlice(_) => {
                            if let Some(al) = self.receiver_local(*recv) {
                                let epoch = self.arena_epochs.get(&al).copied().unwrap_or(0);
                                return Some(Origin::Arena { arena_local: al, epoch, depth: self.sema.local(al).depth, span: self.span(e) });
                            }
                            return Some(Origin::External);
                        }
                        BuiltinCall::StringFormat => {
                            if let Some(&first_arg) = args.first()
                                && let Some(al) = self.receiver_local(first_arg)
                            {
                                let epoch = self.arena_epochs.get(&al).copied().unwrap_or(0);
                                return Some(Origin::Arena { arena_local: al, epoch, depth: self.sema.local(al).depth, span: self.span(e) });
                            }
                            return Some(Origin::External);
                        }
                        _ => return None,
                    }
                }
                if let Some(mc) = self.sema.method_calls.get(&e).copied()
                    && self.sema.func(mc.func).is_borrow
                    && let ExprKind::Field { base: recv, .. } = &self.ast.expr(*callee).kind
                {
                    let owner = self.borrow_owner(*recv);
                    let epoch = owner.and_then(|l| self.borrow_epochs.get(&l).copied()).unwrap_or(0);
                    return Some(Origin::Borrowed { owner, epoch, span: self.span(e), view: self.sema.func(mc.func).is_view });
                }
                if let Res::Func(fid) = self.sema.expr_res[callee.idx()]
                    && self.sema.func(fid).is_borrow
                {
                    let owner = args.first().and_then(|a| self.borrow_owner(*a));
                    let epoch = owner.and_then(|l| self.borrow_epochs.get(&l).copied()).unwrap_or(0);
                    return Some(Origin::Borrowed { owner, epoch, span: self.span(e), view: self.sema.func(fid).is_view });
                }
                Some(Origin::External)
            }
            ExprKind::Try { operand } | ExprKind::Catch { operand, .. } => self.origin_of(*operand),
            _ => None,
        }
    }

    fn addr_origin(&self, place: ExprId, at: Span) -> Option<Origin> {
        match &self.ast.expr(place).kind {
            ExprKind::Ident(_) => match &self.sema.expr_res[place.idx()] {
                Res::Local(l) => Some(Origin::Stack { local: Some(*l), depth: self.sema.local(*l).depth, span: at }),
                Res::Global(_) | Res::CValue(_) => Some(Origin::Global),
                _ => None,
            },
            ExprKind::Field { base, .. } => {
                if matches!(self.sema.expr_res[place.idx()], Res::Global(_) | Res::CValue(_) | Res::Ctx(_)) {
                    Some(Origin::Global)
                } else if self.sema.types.is_ptr(self.ty(*base)) {
                    self.origin_of(*base)
                } else {
                    self.addr_origin(*base, at)
                }
            }
            ExprKind::Unary { op: UnOp::Deref, operand } => self.origin_of(*operand),
            ExprKind::Index { base, .. } => match self.sema.types.get(self.ty(*base)) {
                Type::Array { .. } => self.addr_origin(*base, at),
                Type::Slice { .. } | Type::String => self.origin_of(*base),
                _ => None,
            },
            ExprKind::StructLit { .. } | ExprKind::ArrayLit(_) => Some(Origin::Stack { local: None, depth: self.depth, span: at }),
            _ => None,
        }
    }

    fn target_depth(&self, target: ExprId) -> Option<u32> {
        match &self.ast.expr(target).kind {
            ExprKind::Ident(_) => match &self.sema.expr_res[target.idx()] {
                Res::Local(l) => Some(self.sema.local(*l).depth),
                _ => None,
            },
            ExprKind::Field { base, .. } => {
                if matches!(self.sema.expr_res[target.idx()], Res::Global(_) | Res::CValue(_)) {
                    None
                } else if self.sema.types.is_ptr(self.ty(*base)) {
                    self.origin_of(*base).and_then(|o| o.stack_depth())
                } else {
                    self.target_depth(*base)
                }
            }
            ExprKind::Index { base, .. } => match self.sema.types.get(self.ty(*base)) {
                Type::Array { .. } => self.target_depth(*base),
                Type::Slice { .. } => self.origin_of(*base).and_then(|o| o.stack_depth()),
                _ => None,
            },
            ExprKind::Unary { op: UnOp::Deref, operand } => self.origin_of(*operand).and_then(|o| o.stack_depth()),
            _ => None,
        }
    }

    fn root_local(&self, target: ExprId) -> Option<LocalId> {
        match &self.ast.expr(target).kind {
            ExprKind::Ident(_) => match self.sema.expr_res[target.idx()] {
                Res::Local(l) => Some(l),
                _ => None,
            },
            ExprKind::Field { base, .. } if !self.sema.types.is_ptr(self.ty(*base)) => self.root_local(*base),
            ExprKind::Index { base, .. } if matches!(self.sema.types.get(self.ty(*base)), Type::Array { .. }) => self.root_local(*base),
            _ => None,
        }
    }

    /// `ctx.f = &local;` is allowed when the same block restores the field with `defer ctx.f = ...;`.
    fn ctx_restored(&self, target: ExprId) -> bool {
        let Res::Ctx(field) = self.sema.expr_res[target.idx()] else { return false };
        let Some(block) = self.blocks.last() else { return false };
        block.iter().any(|&st| {
            let StmtKind::Defer(inner) = &self.ast.stmt(st).kind else { return false };
            let StmtKind::Expr(x) = &self.ast.stmt(*inner).kind else { return false };
            matches!(&self.ast.expr(*x).kind, ExprKind::Assign { op: None, target: t, .. } if matches!(self.sema.expr_res[t.idx()], Res::Ctx(f) if f == field))
        })
    }

    fn store(&mut self, target: ExprId, value_origin: Option<Origin>, value: ExprId) {
        self.store_inner(target, value_origin, value, false);
    }

    fn store_inner(&mut self, target: ExprId, value_origin: Option<Origin>, value: ExprId, scoped_restore: bool) {
        if matches!(value_origin, Some(Origin::Stack { .. } | Origin::Arena { .. } | Origin::TempArena { .. })) && (scoped_restore || self.ctx_restored(target)) {
            if let Some(root) = self.root_local(target) {
                let whole = matches!(self.ast.expr(target).kind, ExprKind::Ident(_));
                let new = if whole { value_origin } else { worst(self.origins.get(&root).copied().flatten(), value_origin) };
                self.origins.insert(root, new);
            }
            return;
        }
        let ctx_help = matches!(self.sema.expr_res[target.idx()], Res::Ctx(_));
        if let Some(o @ (Origin::Locked { depth, span, .. } | Origin::ScopedJob { depth, span } | Origin::TempArena { depth, span })) = value_origin {
            let target_depth = self.target_depth(target);
            if target_depth.is_none_or(|td| depth > td) {
                let tt = self.text(target);
                let d = match o {
                    Origin::Locked { .. } => Diagnostic::error("E0912", format!("a pointer from `Mutex.lock()` cannot be stored in `{tt}`"), self.span(target), "outlives the locked block")
                        .with_label(span, "locked here")
                        .with_help("keep the pointer in a local of the block that locks and unlocks"),
                    Origin::ScopedJob { .. } => Diagnostic::error("E0914", format!("a `Job` spawned inside a `scope` cannot be stored in `{tt}`"), self.span(target), "outlives the scope")
                        .with_label(span, "spawned here")
                        .with_help("the job joins at the end of its `scope`; keep the handle in a local inside it"),
                    _ => Diagnostic::error("E0598", format!("memory from `ctx.temp` cannot be stored in `{tt}`"), self.span(target), "outlives this job")
                        .with_label(span, "allocated from the per-worker scratch arena here")
                        .with_note("`ctx.temp` is reset after every chunk of a `parallel for`")
                        .with_help("allocate results the loop produces from an arena declared outside it"),
                };
                self.diags.push(d);
                return;
            }
        }
        if let Some(Origin::Borrowed { owner, span, view, .. }) = value_origin {
            // A view may be re-assigned to a plain local declared in the owner's block or deeper.
            if view
                && let ExprKind::Ident(_) = self.ast.expr(target).kind
                && let Res::Local(tl) = self.sema.expr_res[target.idx()]
                && let Some(o) = owner
                && self.sema.local(o).depth <= self.sema.local(tl).depth
            {
                self.origins.insert(tl, value_origin);
                return;
            }
            self.diags.push(
                Diagnostic::error("E0595", "borrowed pointer cannot be stored", self.span(target), "stored here")
                    .with_label(span, "borrowed here")
                    .with_help("store an index or handle instead of a borrowed pointer"),
            );
            return;
        }
        if let Some(Origin::Arena { arena_local, depth, span, .. }) = value_origin {
            let target_depth = self.target_depth(target);
            if target_depth.is_none_or(|td| depth > td) {
                let target_text = self.text(target);
                let ainfo = self.sema.local(arena_local);
                let target_label = if target_depth.is_none() {
                    format!("stored into `{target_text}`, which outlives this function")
                } else {
                    format!("stored into `{target_text}`, which lives longer than arena `{}`", ainfo.name)
                };
                let d = Diagnostic::error("E0598", format!("arena `{}` does not live long enough", ainfo.name), span, "allocated from local arena here")
                    .with_label(self.span(target), target_label)
                    .with_label(ainfo.span, format!("arena `{}` is declared here", ainfo.name))
                    .with_help(if ctx_help { "restore the context field before the arena dies: `defer ctx.f = old;` in the same block" } else { "allocate from an arena declared in an outer scope or passed by the caller" });
                self.diags.push(d);
                return;
            }
        }
        if let Some(Origin::Stack { local, depth, span }) = value_origin {
            let target_depth = self.target_depth(target);
            if target_depth.is_none_or(|td| depth > td) {
                let target_text = self.text(target);
                let (msg, what) = match local {
                    Some(l) => {
                        let name = self.sema.local(l).name.clone();
                        (format!("`{name}` does not live long enough"), format!("`{name}`"))
                    }
                    None => ("temporary value does not live long enough".to_string(), "the temporary".to_string()),
                };
                let target_label = if target_depth.is_none() {
                    format!("stored into `{target_text}`, which outlives this function")
                } else {
                    format!("stored into `{target_text}`, which lives longer than {what}")
                };
                let mut d = Diagnostic::error("E0597", msg, span, "pointer to stack memory taken here").with_label(self.span(target), target_label);
                if let Some(l) = local {
                    let info = self.sema.local(l);
                    d = d.with_label(info.span, format!("`{}` is declared here and dies at the end of its block", info.name));
                }
                d = d.with_help(if ctx_help {
                    "a context field outlives this block: restore it with `defer ctx.f = old;` in the same block"
                } else {
                    "only store pointers to data that lives at least as long as the destination (globals, arenas, or outer variables)"
                });
                if span != self.span(value) {
                    d = d.with_label(self.span(value), "value flows from here");
                }
                self.diags.push(d);
                return;
            }
        }
        if let Some(root) = self.root_local(target) {
            let whole = matches!(self.ast.expr(target).kind, ExprKind::Ident(_));
            let new = if whole { value_origin } else { worst(self.origins.get(&root).copied().flatten(), value_origin) };
            self.origins.insert(root, new);
        }
    }

    fn check_no_side_effects(&mut self, e: ExprId) {
        let ex = self.ast.expr(e).clone();
        match &ex.kind {
            ExprKind::Assign { target, value, .. } => {
                self.diags.push(
                    Diagnostic::error("E0870", "assertion condition must not have side effects", ex.span, "assignment inside assertion")
                        .with_help("compute the mutation before the assertion, then assert on the result"),
                );
                self.check_no_side_effects(*target);
                self.check_no_side_effects(*value);
            }
            ExprKind::AddrOf { mutable: true, operand } => {
                self.diags.push(
                    Diagnostic::error("E0870", "assertion condition must not have side effects", ex.span, "mutable borrow (`&mut`) inside assertion")
                        .with_help("assertions must be read-only; avoid taking `&mut` inside an assertion condition"),
                );
                self.check_no_side_effects(*operand);
            }
            ExprKind::AddrOf { mutable: false, operand } | ExprKind::Unary { operand, .. } => {
                self.check_no_side_effects(*operand);
            }
            ExprKind::Binary { lhs, rhs, .. } | ExprKind::Coalesce { lhs, rhs } => {
                self.check_no_side_effects(*lhs);
                self.check_no_side_effects(*rhs);
            }
            ExprKind::Field { base, .. } => self.check_no_side_effects(*base),
            ExprKind::Index { base, index } => {
                self.check_no_side_effects(*base);
                self.check_no_side_effects(*index);
            }
            ExprKind::Slice { base, start, end } => {
                self.check_no_side_effects(*base);
                self.check_no_side_effects(*start);
                self.check_no_side_effects(*end);
            }
            ExprKind::ArrayLit(elems) => {
                for el in elems {
                    self.check_no_side_effects(*el);
                }
            }
            ExprKind::Cast { expr, .. } => self.check_no_side_effects(*expr),
            ExprKind::Spawn { .. } => {
                self.diags.push(Diagnostic::error("E0870", "assertion condition must not have side effects", ex.span, "`spawn` inside assertion"));
            }
            ExprKind::PtrSlice { ptr, len } => {
                self.check_no_side_effects(*ptr);
                self.check_no_side_effects(*len);
            }
            ExprKind::StructLit { fields, .. } => {
                for (_, v) in fields {
                    self.check_no_side_effects(*v);
                }
            }
            ExprKind::Call { callee, args, .. } => {
                let is_mut_method = self
                    .sema
                    .method_calls
                    .get(&e)
                    .is_some_and(|mc| self.sema.func(mc.func).self_kind == Some(SelfKind::MutPtr));
                let is_mut_iface = self
                    .sema
                    .iface_calls
                    .get(&e)
                    .is_some_and(|&(iface, method_idx)| self.sema.ifaces[&iface].methods[method_idx].mut_self);
                let is_mut_builtin = self.sema.builtin_calls.get(&e).is_some_and(|bc| bc.mutates_receiver());
                if is_mut_method || is_mut_iface || is_mut_builtin {
                    self.diags.push(
                        Diagnostic::error("E0870", "assertion condition must not have side effects", ex.span, "mutating method call inside assertion")
                            .with_help("call mutating methods outside the assertion, then assert on the resulting state"),
                    );
                }
                self.check_no_side_effects(*callee);
                for a in args {
                    self.check_no_side_effects(*a);
                }
            }
            _ => {}
        }
    }
}

#[derive(Clone, Copy)]
enum Action<'n> {
    Assign,
    BorrowMut,
    MutMethod(&'n str),
}
