//! Subset policy checker for custom module kinds (spec/20-module-kinds.md): reports every use of a language feature
//! that the module's kind forbids (`module_kinds::SubsetPolicy`), as E0952. "Code in a module" is every
//! expression, statement, type and declaration whose span lies in the module's file (so generic
//! instances of the module's own generics are checked, instances of other modules' generics are not);
//! with `check_reachable` the functions the module calls in other modules are checked too, and
//! recursion is detected on the call graph.

use crate::ast::{AstPool, DeclKind, ExprId, ExprKind, ModuleId, StmtKind, UnOp};
use crate::binder::{BuiltinCall, FuncId, Res, Sema};
use crate::diagnostics::{Diagnostic, Diagnostics};
use crate::module_kinds::SubsetPolicy;
use crate::span::{FileId, Span};
use crate::types::{Type, TypeId};
use std::collections::{HashMap, HashSet};

struct Checker<'a> {
    ast: &'a AstPool,
    sema: &'a Sema,
    policy: &'a SubsetPolicy,
    kind: &'a str,
    inactive: &'a [Span],
    seen: HashSet<(Span, &'static str)>,
    diags: Vec<Diagnostic>,
    /// Type expressions declaring a local variable (`local_arenas_only` allows `Arena` there).
    local_tys: HashSet<crate::ast::TypeExprId>,
    /// `Arena`-typed expressions `local_arenas_only` allows: a local arena as the receiver of its own
    /// methods, and a local assigned a fresh `Arena.create(n)`.
    arena_ok: HashSet<ExprId>,
}

/// Checks module `m` (of kind `kind`) against `policy`. `inactive` are the `@if`-excluded regions.
pub fn check(ast: &AstPool, sema: &Sema, m: ModuleId, kind: &str, policy: &SubsetPolicy, inactive: &[Span], diags: &mut Diagnostics) {
    let module = ast.module(m);
    let kind_span = module.kind.as_ref().map(|k| k.span).unwrap_or_default();
    let Some(file) = module.path.first().map(|i| i.span.file_id) else { return };
    let mut c = Checker { ast, sema, policy, kind, inactive, seen: HashSet::new(), diags: Vec::new(), local_tys: HashSet::new(), arena_ok: HashSet::new() };

    if policy.single_threaded_program && sema.uses_threads {
        diags.push(
            Diagnostic::error("E0955", format!("a program with a `{kind}` module cannot use threads"), kind_span, format!("`{kind}` module declared here"))
                .with_note(format!("the `{kind}` module kind needs a single-threaded program; `parallel for`, `scope`/`spawn`, `Mutex` or `Parallel.*` are used elsewhere")),
        );
    }

    for &d in &module.decls {
        match &ast.decl(d).kind {
            // With `allow_plain_c` the import itself is fine: each use of a C item is checked instead.
            DeclKind::CImport { header_span, .. } if !policy.allow_c_import && !policy.allow_plain_c => c.deny(*header_span, "c_import", "`@c_import`"),
            DeclKind::CppImport { header_span, .. } if !policy.allow_c_import && !policy.allow_plain_c => c.deny(*header_span, "c_import", "`@cpp_import`"),
            DeclKind::Context { span, .. } if !policy.allow_ctx || !policy.allow_ctx_writes => c.deny(*span, "ctx_writes", "a `context` block"),
            _ => {}
        }
    }
    c.check_region(file, None);

    if policy.check_reachable || !policy.allow_recursion {
        c.check_reachable(m, file);
    }
    for d in c.diags {
        diags.push(d);
    }
}

/// Whether `pattern` (`a.b.Item` or `a.b.*`) matches the qualified name `name`.
fn deny_matches(pattern: &str, name: &str) -> bool {
    match pattern.strip_suffix(".*") {
        Some(prefix) => name.strip_prefix(prefix).is_some_and(|rest| rest.starts_with('.')),
        None => pattern == name,
    }
}

impl Checker<'_> {
    fn deny(&mut self, span: Span, key: &'static str, what: &str) {
        if !self.seen.insert((span, key)) {
            return;
        }
        let kind = self.kind;
        let mut d = Diagnostic::error("E0952", format!("{what} is not allowed in a `{kind}` module"), span, format!("not allowed in `{kind}` modules"));
        if let Some(help) = help_for(key, kind) {
            d = d.with_help(help);
        }
        self.diags.push(d);
    }

    fn active(&self, s: Span) -> bool {
        !self.inactive.iter().any(|r| r.file_id == s.file_id && r.start <= s.start && s.end <= r.end)
    }

    fn in_region(&self, s: Span, file: FileId, range: Option<(u32, u32)>) -> bool {
        s.file_id == file && range.is_none_or(|(lo, hi)| lo <= s.start && s.end <= hi) && self.active(s)
    }

    /// Checks every expression, statement and type in `file` (within `range` when given).
    fn check_region(&mut self, file: FileId, range: Option<(u32, u32)>) {
        if self.policy.allow_arena && self.policy.local_arenas_only {
            for (i, e) in self.ast.exprs.iter().enumerate() {
                if !self.in_region(e.span, file, range) {
                    continue;
                }
                let id = ExprId(i as u32);
                match &e.kind {
                    ExprKind::Call { callee, .. } if self.sema.builtin_calls.get(&id).is_some_and(|b| is_arena_method(*b)) => {
                        if let ExprKind::Field { base, .. } = &self.ast.expr(*callee).kind
                            && self.is_local_arena(*base)
                        {
                            self.arena_ok.insert(*base);
                        }
                    }
                    ExprKind::Assign { op: None, target, value }
                        if self.is_local_arena(*target) && matches!(self.sema.builtin_calls.get(value), Some(BuiltinCall::ArenaCreate)) =>
                    {
                        self.arena_ok.insert(*target);
                        self.arena_ok.insert(id);
                    }
                    _ => {}
                }
            }
        }
        for (i, e) in self.ast.exprs.iter().enumerate() {
            if self.in_region(e.span, file, range) {
                self.check_expr(ExprId(i as u32));
            }
        }
        for s in &self.ast.stmts {
            if !self.in_region(s.span, file, range) {
                continue;
            }
            if let StmtKind::Var { binding, .. } = &s.kind {
                self.local_tys.insert(binding.ty);
                if let crate::ast::TypeExprKind::Mut(inner) = self.ast.types[binding.ty.idx()].kind {
                    self.local_tys.insert(inner);
                }
            }
            if matches!(s.kind, StmtKind::ParFor { .. } | StmtKind::Scope(_)) && !self.policy.allow_threads {
                self.deny(s.span, "threads", "`parallel for` / `scope`");
            }
            if let StmtKind::With { target, .. } = &s.kind
                && !self.policy.allow_ctx_writes
                && matches!(self.sema.expr_res.get(target.idx()), Some(Res::Ctx(_)))
            {
                self.deny(s.span, "ctx_writes", "assigning a `ctx` field");
            }
        }
        let mut tys: Vec<(Span, TypeId, bool)> = self
            .sema
            .type_expr_ty
            .iter()
            .map(|(te, t)| (self.ast.types[te.idx()].span, *t, self.local_tys.contains(te)))
            .filter(|(s, _, _)| self.in_region(*s, file, range))
            .collect();
        tys.sort_by_key(|(s, _, _)| (s.start, s.end));
        for (s, t, local) in tys {
            self.check_type(t, s);
            if self.policy.allow_arena && self.policy.local_arenas_only && !local && matches!(self.sema.types.get(t), Type::Arena) {
                self.deny(s, "arena_nonlocal", "an `Arena` that is not a local variable");
            }
        }
    }

    fn check_type(&mut self, t: TypeId, span: Span) {
        let p = self.policy;
        match self.sema.types.get(t) {
            Type::Ptr { pointee, .. } => {
                if !p.allow_pointers {
                    self.deny(span, "pointers", "a pointer type");
                }
                self.check_type(*pointee, span);
            }
            Type::Arena if !p.allow_arena => self.deny(span, "arena", "`Arena`"),
            Type::Atomic(_) | Type::Mutex(_) | Type::Job(_) if !p.allow_threads => self.deny(span, "threads", "a thread type (`atomic`, `Mutex`, `Job`)"),
            Type::Iface { .. } if !p.allow_interfaces => self.deny(span, "interfaces", "an interface value"),
            Type::Enum(d) if !p.allow_tagged_unions && self.sema.enums.get(d).is_some_and(|e| e.is_tagged) => {
                self.deny(span, "tagged_unions", "a tagged union")
            }
            Type::Slice { elem, .. } | Type::Array { elem, .. } => self.check_type(*elem, span),
            Type::Struct(d) => self.check_item(self.struct_qualified(*d), span),
            _ => {}
        }
    }

    fn struct_qualified(&self, d: crate::ast::DeclId) -> Option<String> {
        let d = self.sema.origin(d);
        let (name, module) = match self.sema.structs.get(&d) {
            Some(s) => (s.name.clone(), s.module),
            None => {
                let e = self.sema.enums.get(&d)?;
                (e.name.clone(), e.module)
            }
        };
        Some(format!("{}.{name}", self.ast.module(module).dotted()))
    }

    fn func_qualified(&self, f: FuncId) -> Option<String> {
        let info = self.sema.func(f);
        let f = info.inst.as_ref().map(|(g, _)| *g).unwrap_or(f);
        let info = self.sema.func(f);
        Some(format!("{}.{}", self.ast.module(info.module?).dotted(), info.name))
    }

    fn check_item(&mut self, name: Option<String>, span: Span) {
        let Some(name) = name else { return };
        if self.policy.deny.iter().any(|p| deny_matches(p, &name)) {
            let kind = self.kind;
            if self.seen.insert((span, "deny")) {
                self.diags.push(
                    Diagnostic::error("E0952", format!("`{name}` is not allowed in a `{kind}` module"), span, format!("denied by the `{kind}` module kind"))
                        .with_help(if name.starts_with("std.thread.") {
                            format!("the `{kind}` module kind denies `{name}`: a raw OS thread can outlive the memory handed to it; start threads with `scope` / `spawn` or `parallel for`")
                        } else {
                            format!("the `{kind}` module kind denies `{name}`; it can hand out memory that a later call reuses or frees")
                        }),
                );
            }
        }
    }

    fn check_expr(&mut self, e: ExprId) {
        let expr = self.ast.expr(e);
        let span = expr.span;
        let p = self.policy;
        let ty = self.sema.expr_ty.get(e.idx()).copied();
        match &expr.kind {
            ExprKind::Cast { expr: inner, .. } if !p.allow_pointer_casts => {
                let from = self.sema.expr_ty.get(inner.idx()).copied();
                let is_ptr = |t: Option<TypeId>| t.is_some_and(|t| matches!(self.sema.types.get(t), Type::Ptr { .. } | Type::Null | Type::CUnknown));
                let to_int = ty.is_some_and(|t| matches!(self.sema.types.get(self.sema.underlying(t)), Type::Int(_)));
                if (is_ptr(from) || is_ptr(ty)) && !(p.allow_pointer_to_int && is_ptr(from) && to_int) {
                    self.deny(span, "pointer_casts", "a pointer cast");
                }
            }
            ExprKind::PtrSlice { .. } if !p.allow_raw_slices => self.deny(span, "raw_slices", "`@slice`"),
            ExprKind::AddrOf { .. } | ExprKind::Unary { op: UnOp::Deref, .. } if !p.allow_pointers => self.deny(span, "pointers", "taking or following a pointer"),
            ExprKind::Spawn { .. } if !p.allow_threads => self.deny(span, "threads", "`spawn`"),
            ExprKind::Assign { target, .. } | ExprKind::AddrOf { mutable: true, operand: target } if !p.allow_ctx_writes => {
                if matches!(self.sema.expr_res.get(target.idx()), Some(Res::Ctx(_))) {
                    self.deny(span, "ctx_writes", "assigning a `ctx` field");
                }
            }
            _ => {}
        }
        match self.sema.expr_res.get(e.idx()) {
            Some(Res::CValue(_)) if !p.allow_c_import && !(p.allow_plain_c && ty.is_some_and(|t| self.sema.is_plain_data(t))) => {
                self.deny(span, if p.allow_plain_c { "plain_c" } else { "c_import" }, "a C value")
            }
            Some(Res::Ctx(_)) if !p.allow_ctx => self.deny(span, "ctx", "`ctx`"),
            Some(Res::Ctx(i)) if p.allow_arena && p.local_arenas_only && self.sema.ctx_fields.get(*i as usize).is_some_and(|f| f.module.is_none() && f.name == "temp") => {
                self.deny(span, "ctx_temp", "`ctx.temp`")
            }
            Some(Res::Func(f)) => {
                let f = *f;
                let info = self.sema.func(f);
                if info.module.is_none() && !p.allow_c_import {
                    let plain = !info.variadic && self.sema.is_plain_data(info.ret) && info.params.iter().all(|q| self.sema.is_plain_data(q.ty));
                    if !(p.allow_plain_c && plain) {
                        self.deny(span, if p.allow_plain_c { "plain_c" } else { "c_import" }, "calling C");
                    }
                }
                self.check_item(self.func_qualified(f), span);
            }
            Some(Res::Global(g)) => {
                let g = self.sema.global(*g);
                self.check_item(Some(format!("{}.{}", self.ast.module(g.module).dotted(), g.name)), span);
            }
            _ => {}
        }
        if let Some(mc) = self.sema.method_calls.get(&e) {
            self.check_item(self.func_qualified(mc.func), span);
        }
        if p.allow_arena && p.local_arenas_only && let Some(t) = ty {
            let arena_ptr = matches!(self.sema.types.get(t), Type::Ptr { pointee, .. } if *pointee == crate::types::TypePool::ARENA);
            let create = matches!(self.sema.builtin_calls.get(&e), Some(BuiltinCall::ArenaCreate));
            // `ctx.temp` (or `&ctx.temp`) is reported as `ctx.temp` instead.
            let inner = match &expr.kind {
                ExprKind::AddrOf { operand, .. } => *operand,
                _ => e,
            };
            let is_ctx = matches!(self.sema.expr_res.get(inner.idx()), Some(Res::Ctx(_)));
            if !is_ctx && (arena_ptr || (matches!(self.sema.types.get(t), Type::Arena) && !create && !self.arena_ok.contains(&e))) {
                self.deny(span, "arena_nonlocal", "copying an `Arena` or taking its address");
            }
        }
        if let Some(b) = self.sema.builtin_calls.get(&e) {
            match b {
                BuiltinCall::ArenaCreate | BuiltinCall::ArenaAlloc(_) | BuiltinCall::ArenaAllocSlice(_) | BuiltinCall::ArenaReset | BuiltinCall::ArenaDestroy
                    if !p.allow_arena =>
                {
                    self.deny(span, "arena", "`Arena`")
                }
                BuiltinCall::ParWorkerCount | BuiltinCall::ParSetWorkerCount if !p.allow_threads => self.deny(span, "threads", "`Parallel`"),
                _ => {}
            }
        }
        if let Some(t) = ty {
            let pointee = match self.sema.types.get(t) {
                Type::Ptr { pointee, .. } => Some(*pointee),
                _ => None,
            };
            if pointee == Some(crate::types::TypePool::ARENA) && !p.allow_arena {
                self.deny(span, "arena", "`Arena`");
            }
            match self.sema.types.get(t) {
                Type::Arena if !p.allow_arena => self.deny(span, "arena", "`Arena`"),
                Type::Atomic(_) | Type::Mutex(_) | Type::Job(_) if !p.allow_threads => self.deny(span, "threads", "a thread type (`atomic`, `Mutex`, `Job`)"),
                Type::Iface { .. } if !p.allow_interfaces => self.deny(span, "interfaces", "an interface value"),
                Type::Struct(d) => {
                    if matches!(expr.kind, ExprKind::StructLit { .. }) {
                        self.check_item(self.struct_qualified(*d), span);
                    }
                }
                _ => {}
            }
        }
    }

    /// Whether `e` names a local variable of type `Arena` (not a pointer to one).
    fn is_local_arena(&self, e: ExprId) -> bool {
        matches!(self.ast.expr(e).kind, ExprKind::Ident(_))
            && matches!(self.sema.expr_res.get(e.idx()), Some(Res::Local(l)) if matches!(self.sema.types.get(self.sema.local(*l).ty), Type::Arena))
    }

    /// Body span of a function, if it has a Vex body.
    fn func_range(&self, f: FuncId) -> Option<(FileId, u32, u32)> {
        let d = self.sema.func(f).decl?;
        match &self.ast.decl(d).kind {
            DeclKind::Func { body, .. } => {
                let s = self.ast.stmt(*body).span;
                Some((s.file_id, s.start, s.end))
            }
            _ => None,
        }
    }

    /// Functions called from expressions in `file` (within `range`).
    fn callees(&self, file: FileId, range: Option<(u32, u32)>) -> Vec<(FuncId, Span)> {
        let mut out = Vec::new();
        for (i, e) in self.ast.exprs.iter().enumerate() {
            if !self.in_region(e.span, file, range) {
                continue;
            }
            let id = ExprId(i as u32);
            if let ExprKind::Call { callee, .. } = &e.kind {
                if let Some(Res::Func(f)) = self.sema.expr_res.get(callee.idx()) {
                    out.push((*f, e.span));
                }
                if let Some(mc) = self.sema.method_calls.get(&id) {
                    out.push((mc.func, e.span));
                }
            }
        }
        out
    }

    /// Walks the call graph from the module's functions: checks reached functions of other modules
    /// (`check_reachable`) and reports recursion (`!allow_recursion`).
    fn check_reachable(&mut self, m: ModuleId, file: FileId) {
        let mut graph: HashMap<FuncId, Vec<(FuncId, Span)>> = HashMap::new();
        let roots: Vec<FuncId> = (0..self.sema.funcs.len() as u32).map(FuncId).filter(|f| self.sema.func(*f).module == Some(m) && !self.sema.func(*f).generic).collect();
        let mut queue = roots.clone();
        let mut visited: HashSet<FuncId> = HashSet::new();
        while let Some(f) = queue.pop() {
            if !visited.insert(f) {
                continue;
            }
            let Some((ffile, lo, hi)) = self.func_range(f) else { continue };
            let edges = self.callees(ffile, Some((lo, hi)));
            if self.policy.check_reachable && ffile != file {
                self.check_region(ffile, Some((lo, hi)));
            }
            for (g, _) in &edges {
                queue.push(*g);
            }
            graph.insert(f, edges);
        }
        if self.policy.allow_recursion {
            return;
        }
        // A cycle reachable from the module: report the call that closes it, at the module's call site.
        let mut state: HashMap<FuncId, u8> = HashMap::new();
        for r in roots {
            self.find_cycle(r, &graph, &mut state);
        }
    }

    fn find_cycle(&mut self, f: FuncId, graph: &HashMap<FuncId, Vec<(FuncId, Span)>>, state: &mut HashMap<FuncId, u8>) {
        match state.get(&f) {
            Some(1) | Some(2) => return,
            _ => {}
        }
        state.insert(f, 1);
        for (g, span) in graph.get(&f).cloned().unwrap_or_default() {
            if state.get(&g) == Some(&1) {
                let name = self.sema.func(g).name.clone();
                self.deny(span, "recursion", &format!("recursion (through `{name}`)"));
            } else {
                self.find_cycle(g, graph, state);
            }
        }
        state.insert(f, 2);
    }
}

/// `alloc`, `alloc_slice`, `reset` and `destroy` on an `Arena`.
fn is_arena_method(b: BuiltinCall) -> bool {
    matches!(b, BuiltinCall::ArenaAlloc(_) | BuiltinCall::ArenaAllocSlice(_) | BuiltinCall::ArenaReset | BuiltinCall::ArenaDestroy)
}

fn help_for(key: &str, kind: &str) -> Option<String> {
    if kind != "gc" {
        match key {
            "raw_slices" => {
                return Some(format!(
                    "`{kind}` modules cannot build slices from raw pointers; slice an existing array or slice, or use `mem.bytes_of` / `mem.cast_slice`"
                ));
            }
            "pointer_casts" => {
                return Some(format!("`{kind}` modules cannot reinterpret pointers; keep values typed, or use `mem.bytes_of` / `mem.cast_slice` for plain data"));
            }
            "ctx_writes" => return Some(format!("pass the value as a parameter; `{kind}` modules cannot replace `ctx` fields such as the allocator")),
            _ => {}
        }
    }
    Some(match key {
        "pointer_casts" => format!("`{kind}` modules cannot reinterpret pointers; keep values typed (use an enum or interface for variants)"),
        "raw_slices" => format!("`{kind}` modules cannot build slices from raw pointers; allocate with `gc.new_slice<T>(n)` or slice an existing array/slice"),
        "c_import" => format!("call C from a normal module and expose a safe Vex function to the `{kind}` module"),
        "arena" => "allocate with `gc.new(...)`: arena memory is freed in bulk, which would leave dangling pointers".to_string(),
        "arena_nonlocal" => format!(
            "`{kind}` modules use an `Arena` only through a local variable (`mut Arena a = Arena.create(n);`), so the compiler sees every `reset()` and `destroy()`; pass the memory you allocated, not the arena"
        ),
        "ctx_temp" => format!("`{kind}` modules cannot see when `ctx.temp` is reset; use a local `Arena` or `ctx.allocator`"),
        "plain_c" => format!(
            "`{kind}` modules may call C only when every parameter and the result are plain data (numbers, enums, structs of them); wrap the call in a normal module and expose a safe Vex function"
        ),
        "pool" => "use `gc.new(...)` and plain pointers instead of a `Pool`".to_string(),
        "ctx" => format!("pass the value as a parameter instead of using `ctx` in a `{kind}` module"),
        "ctx_writes" => format!("pass the value as a parameter; `ctx` is per-thread storage the collector of a `{kind}` module does not scan"),
        "threads" => format!("`{kind}` modules are single-threaded"),
        "pointers" => format!("`{kind}` modules cannot use pointers"),
        "recursion" => format!("`{kind}` modules cannot recurse; rewrite it as a loop"),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::deny_matches;

    #[test]
    fn deny_patterns() {
        assert!(deny_matches("std.mem.arena_allocator.*", "std.mem.arena_allocator.ArenaAllocator"));
        assert!(!deny_matches("std.mem.arena_allocator.*", "std.mem.arena_allocatorx.A"));
        assert!(deny_matches("a.b.C", "a.b.C"));
        assert!(!deny_matches("a.b.C", "a.b.CD"));
    }
}
