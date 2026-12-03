//! The implicit per-thread context (`context { }` blocks, `ctx.name`) and concurrency: `atomic<T>`,
//! `Mutex<T>`, `Job<T>`, `parallel for` (+ `reduce`), `scope { spawn .. }` and `Parallel.*`.
//! Part of the binder: name resolution and type checking only. The analyzer checks the data-race rules
//! (E0902–E0904, E0911, E0912) and the C emitter lowers everything onto the job runtime in its prelude.

use super::*;

/// "a" or "an" for a type name in a message.
pub(super) fn article(name: &str) -> &'static str {
    if name.starts_with(['a', 'e', 'i', 'o', 'u', 'A', 'E', 'I', 'O', 'U']) { "an" } else { "a" }
}

/// `MemoryOrder.<name>` → C `memory_order_<name>`.
const MEM_ORDERS: &[&str] = &["relaxed", "acquire", "release", "acq_rel", "seq_cst"];

impl Binder<'_> {
    /// Registers the fields of one `context { }` block (types are resolved in `resolve_context_types`).
    pub(super) fn collect_context(&mut self, d: DeclId, m: ModuleId, is_pub: bool, fields: &[ContextField]) {
        for (i, f) in fields.iter().enumerate() {
            if f.name.name == "temp" {
                self.err(
                    Diagnostic::error("E0900", "`temp` is a built-in context field", f.name.span, "reserved name")
                        .with_help("`ctx.temp` is the per-thread scratch arena; pick another name"),
                );
                continue;
            }
            if let Some(prev) = self.sema.ctx_fields.iter().find(|c| c.module == Some(m) && c.name == f.name.name) {
                let prev = prev.span;
                self.err(
                    Diagnostic::error("E0900", format!("context field `{}` is declared twice in this module", f.name.name), f.name.span, "redeclared here")
                        .with_label(prev, "first declared here"),
                );
                continue;
            }
            self.sema.ctx_fields.push(CtxFieldInfo {
                name: f.name.name.clone(),
                c_name: format!("{}_{}", self.c_prefix(m), f.name.name),
                module: Some(m),
                ty: TypePool::ERROR,
                is_pub,
                decl: Some((d, i)),
                span: f.name.span,
            });
        }
    }

    fn ctx_field_decl(&self, i: usize) -> Option<(ModuleId, ContextField)> {
        let info = &self.sema.ctx_fields[i];
        let (d, fi) = info.decl?;
        let DeclKind::Context { fields, .. } = &self.ast.decl(d).kind else { return None };
        Some((info.module?, fields[fi].clone()))
    }

    /// Resolves the declared type of every context field (part of `resolve_signatures`).
    pub(super) fn resolve_context_types(&mut self) {
        for i in 0..self.sema.ctx_fields.len() {
            let Some((m, field)) = self.ctx_field_decl(i) else { continue };
            self.module = m;
            let ty = self.resolve_type(field.ty);
            let span = self.ast.ty(field.ty).span;
            if ty == TypePool::VOID {
                self.err(Diagnostic::error("E0277", "context fields cannot have type `void`", span, "invalid type"));
            } else if matches!(self.sema.types.get(ty), Type::Atomic(_) | Type::Mutex(_)) {
                self.err(
                    Diagnostic::error("E0908", format!("a context field cannot be a `{}`", self.tn(ty)), span, "would be copied into every job")
                        .with_help("keep it in a global and store a pointer to it in the context"),
                );
            }
            self.sema.ctx_fields[i].ty = ty;
        }
    }

    /// Checks context field initializers: constant expressions of the field type (part of `check_bodies`).
    pub(super) fn check_context_inits(&mut self) {
        for i in 0..self.sema.ctx_fields.len() {
            let Some((m, field)) = self.ctx_field_decl(i) else { continue };
            self.module = m;
            self.scopes.clear();
            let ty = self.sema.ctx_fields[i].ty;
            match field.init {
                Some(init) => {
                    self.coerce(init, ty);
                    if !self.is_const_expr(init) {
                        self.err(
                            Diagnostic::error("E0900", "context field initializer must be a constant expression", self.ast.expr(init).span, "not a compile-time constant")
                                .with_help("use literals, `null`, struct literals of constants or `&some_global`; assign other values at runtime"),
                        );
                    }
                }
                None => {
                    let needs_init = matches!(
                        self.sema.types.get(ty),
                        Type::Ptr { nullable: false, .. } | Type::Iface { nullable: false, .. } | Type::Fn { nullable: false, .. }
                    );
                    if needs_init {
                        self.err(
                            Diagnostic::error("E0900", format!("context field `{}` of type `{}` needs an initializer", field.name.name, self.tn(ty)), field.name.span, "would start out as null")
                                .with_help("initialize it (e.g. `= &some_global`), or make the type nullable with `?`"),
                        );
                    }
                }
            }
        }
    }

    pub(super) fn is_ctx_ident(&self, e: ExprId) -> bool {
        matches!(&self.ast.expr(e).kind, ExprKind::Ident(n) if n == "ctx") && self.lookup_local("ctx").is_none() && self.lookup_item(self.module, "ctx").is_none()
    }

    fn ctx_visible(&self, i: usize) -> bool {
        let f = &self.sema.ctx_fields[i];
        f.is_pub || f.module.is_none_or(|m| m == self.module)
    }

    /// The module a `ctx.<name>.field` qualifier refers to: an imported module or the current one.
    fn ctx_module(&self, name: &str) -> Option<ModuleId> {
        if let Some(Item::Module(m)) = self.lookup_item(self.module, name) {
            return Some(m);
        }
        if self.ast.module(self.module).path.last().is_some_and(|i| i.name == name) {
            return Some(self.module);
        }
        None
    }

    fn module_seg(&self, m: Option<ModuleId>) -> String {
        m.and_then(|m| self.ast.module(m).path.last().map(|i| i.name.clone())).unwrap_or_else(|| "<built-in>".into())
    }

    /// Resolves `ctx.name` (unique among visible fields) or `ctx.module.name`. Returns `None` when `base.name`
    /// is not a context access.
    pub(super) fn ctx_access(&mut self, e: ExprId, base: ExprId, name: &Ident) -> Option<TypeId> {
        if self.is_ctx_ident(base) {
            self.sema.expr_res[base.idx()] = Res::Namespace;
            if name.name.is_empty() {
                return Some(TypePool::ERROR);
            }
            let named: Vec<usize> = (0..self.sema.ctx_fields.len()).filter(|&i| self.sema.ctx_fields[i].name == name.name).collect();
            let visible: Vec<usize> = named.iter().copied().filter(|&i| self.ctx_visible(i)).collect();
            match visible.as_slice() {
                [i] => {
                    self.sema.expr_res[e.idx()] = Res::Ctx(*i as u32);
                    if let Some(fmod) = self.sema.ctx_fields[*i].module
                        && let Some(decls) = self.sema.import_modules[self.module.idx()].get(&fmod)
                    {
                        self.sema.used_imports.borrow_mut().extend(decls.iter().copied());
                    }
                    return Some(self.sema.ctx_fields[*i].ty);
                }
                [] if self.ctx_module(&name.name).is_some() => {
                    self.err(
                        Diagnostic::error("E0901", format!("`ctx.{}` is a module, not a context field", name.name), name.span, "expected a field")
                            .with_help(format!("name one of its fields: `ctx.{}.field`", name.name)),
                    );
                }
                [] => {
                    let mut d = Diagnostic::error("E0901", format!("no context field `{}`", name.name), name.span, "unknown context field");
                    if let Some(&p) = named.first() {
                        let f = &self.sema.ctx_fields[p];
                        d = d.with_label(f.span, format!("private to module `{}`", self.module_seg(f.module))).with_help("declare it in a `pub context { ... }` block to share it");
                    } else {
                        d = d.with_help(format!("declare it in a module: `pub context {{ Type {} = ...; }}`", name.name));
                    }
                    self.err(d);
                }
                many => {
                    let mut d = Diagnostic::error("E0909", format!("`ctx.{}` is ambiguous", name.name), name.span, "declared by several modules");
                    for &i in many {
                        let f = &self.sema.ctx_fields[i];
                        if let Some(fmod) = f.module
                            && let Some(decls) = self.sema.import_modules[self.module.idx()].get(&fmod)
                        {
                            self.sema.used_imports.borrow_mut().extend(decls.iter().copied());
                        }
                        d = d.with_label(f.span, format!("`ctx.{}.{}`", self.module_seg(f.module), name.name));
                    }
                    self.err(d.with_help(format!("qualify it with the module: `ctx.<module>.{}`", name.name)));
                }
            }
            return Some(TypePool::ERROR);
        }
        if let ExprKind::Field { base: b2, name: m } = &self.ast.expr(base).kind
            && self.is_ctx_ident(*b2)
            && !self.sema.ctx_fields.iter().enumerate().any(|(i, f)| f.name == m.name && self.ctx_visible(i))
            && let Some(target) = self.ctx_module(&m.name)
        {
            self.sema.expr_res[b2.idx()] = Res::Namespace;
            self.sema.expr_res[base.idx()] = Res::Namespace;
            if name.name.is_empty() {
                return Some(TypePool::ERROR);
            }
            let Some(i) = self.sema.ctx_fields.iter().position(|f| f.module == Some(target) && f.name == name.name) else {
                let dotted = self.ast.module(target).dotted();
                self.err(Diagnostic::error("E0901", format!("module `{dotted}` declares no context field `{}`", name.name), name.span, "unknown context field"));
                return Some(TypePool::ERROR);
            };
            if !self.ctx_visible(i) {
                let span = self.sema.ctx_fields[i].span;
                self.err(
                    Diagnostic::error("E0901", format!("context field `{}` is private", name.name), name.span, "private context field")
                        .with_label(span, "declared in a `context` block without `pub`"),
                );
            }
            self.sema.expr_res[e.idx()] = Res::Ctx(i as u32);
            return Some(self.sema.ctx_fields[i].ty);
        }
        None
    }

    /// `parallel for`: the same iteration forms as `for` (no C-style loops), plus `reduce` clauses.
    pub(super) fn check_par_for(&mut self, s: StmtId, kind: &ForKind, reduce: &[ReduceClause], body: StmtId, span: Span) {
        self.sema.uses_threads = true;
        if let ForKind::CStyle { .. } = kind {
            self.err(
                Diagnostic::error("E0913", "`parallel for` needs a range, slice, array or string", span, "C-style loops cannot be split into chunks")
                    .with_help("write `parallel for (i in 0..n)` instead"),
            );
        }
        let first_local = self.sema.locals.len() as u32;
        self.scopes.push(HashMap::new());
        let index_local = self.for_header(s, kind);
        let mut reds: Vec<(ReduceOp, LocalId)> = Vec::new();
        for rc in reduce {
            let Some(l) = self.lookup_local(&rc.var.name) else {
                self.err(
                    Diagnostic::error("E0910", format!("cannot find local variable `{}` to reduce into", rc.var.name), rc.var.span, "not a local variable")
                        .with_help("declare a `mut` local before the loop, e.g. `mut int total = 0;`"),
                );
                continue;
            };
            let info = self.sema.local(l).clone();
            if l.0 >= first_local {
                self.err(Diagnostic::error("E0910", "a `reduce` variable must be declared before the loop", rc.var.span, "declared by the loop itself"));
                continue;
            }
            if !info.mutable {
                self.err(
                    Diagnostic::error("E0910", format!("`reduce` variable `{}` must be `mut`", info.name), rc.var.span, "immutable")
                        .with_label(info.span, "declared here")
                        .with_help(format!("declare it as `mut {} {}`", self.tn(info.ty), info.name)),
                );
                continue;
            }
            let t = info.ty;
            let ok = match rc.op {
                ReduceOp::Add | ReduceOp::Mul | ReduceOp::Min | ReduceOp::Max => self.sema.types.is_numeric(t),
                ReduceOp::BitAnd | ReduceOp::BitOr | ReduceOp::BitXor => self.sema.types.is_integer(t),
                ReduceOp::And | ReduceOp::Or => t == TypePool::BOOL,
            };
            if !ok && !self.sema.types.is_lenient(t) {
                let want = match rc.op {
                    ReduceOp::BitAnd | ReduceOp::BitOr | ReduceOp::BitXor => "an integer",
                    ReduceOp::And | ReduceOp::Or => "a `bool`",
                    _ => "a number",
                };
                self.err(Diagnostic::error(
                    "E0910",
                    format!("`reduce({}: ...)` needs {want}, but `{}` is `{}`", rc.op.symbol(), info.name, self.tn(t)),
                    rc.span,
                    "invalid reduce operator for this type",
                ));
                continue;
            }
            if reds.iter().any(|(_, x)| *x == l) {
                self.err(Diagnostic::error("E0910", format!("`{}` is reduced twice", info.name), rc.var.span, "duplicate reduce variable"));
                continue;
            }
            reds.push((rc.op, l));
        }
        let saved = (self.loop_depth, self.par_loop, self.spawn_scopes, self.in_match);
        self.loop_depth = 1;
        self.par_loop = Some(1);
        self.spawn_scopes = 0;
        self.in_match = None;
        self.stmt(body);
        (self.loop_depth, self.par_loop, self.spawn_scopes, self.in_match) = saved;
        self.scopes.pop();
        self.sema.par_fors.insert(s, ParInfo { first_local, index_local, reduce: reds });
    }

    pub(super) fn check_scope(&mut self, body: StmtId) {
        self.sema.uses_threads = true;
        self.spawn_scopes += 1;
        self.scoped_stmt(body);
        self.spawn_scopes -= 1;
    }

    /// `spawn call`: the call must name a (non-variadic) function or method; the value is a `Job<T>`.
    pub(super) fn check_spawn(&mut self, e: ExprId, call: ExprId) -> TypeId {
        self.sema.uses_threads = true;
        let ExprKind::Call { callee, .. } = &self.ast.expr(call).kind else {
            self.expr(call, None);
            self.err(Diagnostic::error("E0905", "`spawn` needs a function or method call", self.ast.expr(call).span, "not a call").with_help("write `spawn f(args)`"));
            return TypePool::ERROR;
        };
        let callee = *callee;
        let ret = self.expr(call, None);
        let func = if self.sema.builtin_calls.contains_key(&call) || self.sema.iface_calls.contains_key(&call) || self.sema.bound_calls.contains_key(&call) {
            None
        } else if let Some(mc) = self.sema.method_calls.get(&call) {
            Some(mc.func)
        } else {
            match self.sema.expr_res[callee.idx()] {
                Res::Func(f) => Some(f),
                _ => None,
            }
        };
        let span = self.ast.expr(call).span;
        let Some(f) = func else {
            if ret != TypePool::ERROR {
                self.err(
                    Diagnostic::error("E0905", "only a direct call of a function or method can be spawned", span, "cannot be spawned")
                        .with_note("built-in methods, interface methods and function pointers cannot be spawned; wrap the call in a function"),
                );
            }
            return TypePool::ERROR;
        };
        if self.sema.func(f).variadic {
            self.err(Diagnostic::error("E0905", "a variadic C function cannot be spawned", span, "variadic").with_help("wrap the call in a Vex function"));
            return TypePool::ERROR;
        }
        self.sema.spawns.insert(e, SpawnInfo { func: f, scoped: self.spawn_scopes > 0 });
        self.sema.types.intern(Type::Job(ret))
    }

    /// The type an initializer of a `t` place must have: `T` for an `atomic<T>` (initialization is the only
    /// non-method way to give an atomic a value).
    pub(super) fn init_ty(&self, t: TypeId) -> TypeId {
        match self.sema.types.get(t) {
            Type::Atomic(e) => *e,
            _ => t,
        }
    }

    /// E0908 for parameters and return types that would copy an atomic or a mutex.
    pub(super) fn check_copyable(&mut self, t: TypeId, span: Span, what: &str) {
        if matches!(self.sema.types.get(t), Type::Atomic(_) | Type::Mutex(_)) {
            self.err(
                Diagnostic::error("E0908", format!("{what} cannot be {} `{}` value", article(&self.tn(t)), self.tn(t)), span, "would copy it")
                    .with_help(format!("pass a pointer instead: `mut {}*`", self.tn(t))),
            );
        }
    }

    /// E0907 when an operator is applied to an atomic. Returns true if it reported.
    pub(super) fn atomic_operand(&mut self, t: TypeId, span: Span) -> bool {
        if let Type::Atomic(_) = self.sema.types.get(t) {
            self.err(
                Diagnostic::error("E0907", format!("operators cannot be applied to `{}`", self.tn(t)), span, "atomic value")
                    .with_help("use its methods: `.load()`, `.store(v)`, `.add(v)`, `.compare_exchange(..)`"),
            );
            return true;
        }
        false
    }

    /// Validates an optional `MemoryOrder.<x>` argument; `allowed` lists the orders valid for the operation.
    fn mem_order_arg(&mut self, a: ExprId, allowed: &[&str], op: &str) {
        let ok_name = match &self.ast.expr(a).kind {
            ExprKind::Field { base, name } if matches!(&self.ast.expr(*base).kind, ExprKind::Ident(n) if n == "MemoryOrder") && self.lookup_local("MemoryOrder").is_none() => {
                self.sema.expr_res[base.idx()] = Res::Namespace;
                self.set(a, TypePool::INT);
                Some(name.clone())
            }
            _ => None,
        };
        let Some(name) = ok_name else {
            self.expr(a, None);
            self.err(
                Diagnostic::error("E0308", "expected a memory order", self.ast.expr(a).span, "not a `MemoryOrder`")
                    .with_help("pass `MemoryOrder.relaxed`, `.acquire`, `.release`, `.acq_rel` or `.seq_cst`"),
            );
            return;
        };
        if !MEM_ORDERS.contains(&name.name.as_str()) {
            self.err(Diagnostic::error("E0599", format!("no memory order `{}`", name.name), name.span, "unknown variant").with_note("orders are `relaxed`, `acquire`, `release`, `acq_rel` and `seq_cst`"));
        } else if !allowed.contains(&name.name.as_str()) {
            self.err(
                Diagnostic::error("E0913", format!("`MemoryOrder.{}` is not valid for `{op}`", name.name), name.span, "invalid memory order")
                    .with_note(format!("`{op}` accepts {}", allowed.iter().map(|o| format!("`{o}`")).collect::<Vec<_>>().join(", "))),
            );
        }
    }

    fn arity(&mut self, min: usize, max: usize, args: &[ExprId], what: &str, span: Span) -> bool {
        if args.len() < min || args.len() > max {
            let want = if min == max { format!("{min}") } else { format!("{min} to {max}") };
            self.err(Diagnostic::error("E0061", format!("`{what}` takes {want} argument(s) but {} were supplied", args.len()), span, format!("expected {want} argument(s)")));
            for a in args {
                self.expr(*a, None);
            }
            return false;
        }
        true
    }

    /// Methods of `atomic<T>`, `Mutex<T>` and `Job<T>` receivers.
    pub(super) fn concurrency_method(&mut self, e: ExprId, target: TypeId, name: &Ident, args: &[ExprId]) -> Option<TypeId> {
        let span = self.ast.expr(e).span;
        const LOAD: &[&str] = &["relaxed", "acquire", "seq_cst"];
        const STORE: &[&str] = &["relaxed", "release", "seq_cst"];
        match self.sema.types.get(target).clone() {
            Type::Atomic(t) => {
                let is_int = self.sema.types.is_integer(t);
                let ret = match name.name.as_str() {
                    "load" => {
                        if self.arity(0, 1, args, "atomic.load", span) && args.len() == 1 {
                            self.mem_order_arg(args[0], LOAD, "load");
                        }
                        self.sema.builtin_calls.insert(e, BuiltinCall::Atomic(AtomicOp::Load, t));
                        t
                    }
                    "store" | "exchange" => {
                        if self.arity(1, 2, args, &format!("atomic.{}", name.name), span) {
                            self.coerce(args[0], t);
                            if args.len() == 2 {
                                let allowed = if name.name == "store" { STORE } else { MEM_ORDERS };
                                self.mem_order_arg(args[1], allowed, &name.name);
                            }
                        }
                        let (op, r) = if name.name == "store" { (AtomicOp::Store, TypePool::VOID) } else { (AtomicOp::Exchange, t) };
                        self.sema.builtin_calls.insert(e, BuiltinCall::Atomic(op, t));
                        r
                    }
                    "compare_exchange" | "compare_exchange_weak" => {
                        if self.arity(2, 4, args, &format!("atomic.{}", name.name), span) {
                            let want = self.sema.types.ptr(t, true, false);
                            self.coerce(args[0], want);
                            self.coerce(args[1], t);
                            if args.len() >= 3 {
                                self.mem_order_arg(args[2], MEM_ORDERS, &name.name);
                            }
                            if args.len() == 4 {
                                self.mem_order_arg(args[3], LOAD, &format!("{} (failure order)", name.name));
                            }
                        }
                        let weak = name.name == "compare_exchange_weak";
                        self.sema.builtin_calls.insert(e, BuiltinCall::Atomic(AtomicOp::CompareExchange { weak }, t));
                        TypePool::BOOL
                    }
                    "add" | "sub" | "and" | "or" | "xor" => {
                        let op: &'static str = match name.name.as_str() {
                            "add" => "add",
                            "sub" => "sub",
                            "and" => "and",
                            "or" => "or",
                            _ => "xor",
                        };
                        if !is_int && !self.sema.types.is_lenient(t) {
                            self.err(Diagnostic::error("E0599", format!("`{}` is only available on integer atomics, not `{}`", name.name, self.tn(target)), name.span, "not an integer atomic"));
                        }
                        if self.arity(1, 2, args, &format!("atomic.{}", name.name), span) {
                            self.coerce(args[0], t);
                            if args.len() == 2 {
                                self.mem_order_arg(args[1], MEM_ORDERS, &name.name);
                            }
                        }
                        self.sema.builtin_calls.insert(e, BuiltinCall::Atomic(AtomicOp::Fetch(op), t));
                        t
                    }
                    _ => {
                        self.err(
                            Diagnostic::error("E0599", format!("no method named `{}` on `{}`", name.name, self.tn(target)), name.span, "unknown method")
                                .with_note("atomics have `load`, `store`, `exchange`, `compare_exchange`, `compare_exchange_weak`, `add`, `sub`, `and`, `or`, `xor`"),
                        );
                        TypePool::ERROR
                    }
                };
                Some(ret)
            }
            Type::Mutex(t) => {
                let (bc, ret) = match name.name.as_str() {
                    "lock" => (BuiltinCall::MutexLock(t), self.sema.types.ptr(t, true, false)),
                    "try_lock" => (BuiltinCall::MutexTryLock(t), self.sema.types.ptr(t, true, true)),
                    "unlock" => (BuiltinCall::MutexUnlock(t), TypePool::VOID),
                    _ => {
                        self.err(
                            Diagnostic::error("E0599", format!("no method named `{}` on `{}`", name.name, self.tn(target)), name.span, "unknown method")
                                .with_note("`Mutex<T>` has `lock()`, `try_lock()` and `unlock()`"),
                        );
                        return Some(TypePool::ERROR);
                    }
                };
                self.sema.uses_threads = true;
                self.arity(0, 0, args, &format!("mutex.{}", name.name), span);
                self.sema.builtin_calls.insert(e, bc);
                Some(ret)
            }
            Type::Job(t) => {
                let (bc, ret) = match name.name.as_str() {
                    "wait" => (BuiltinCall::JobWait(t), t),
                    "done" => (BuiltinCall::JobDone(t), TypePool::BOOL),
                    _ => {
                        self.err(
                            Diagnostic::error("E0599", format!("no method named `{}` on `{}`", name.name, self.tn(target)), name.span, "unknown method")
                                .with_note("`Job<T>` has `wait()` and `done()`"),
                        );
                        return Some(TypePool::ERROR);
                    }
                };
                self.arity(0, 0, args, &format!("job.{}", name.name), span);
                self.sema.builtin_calls.insert(e, bc);
                Some(ret)
            }
            _ => None,
        }
    }

    /// `Parallel.worker_count()` / `Parallel.set_worker_count(n)`.
    pub(super) fn parallel_static(&mut self, e: ExprId, base: ExprId, name: &Ident, args: &[ExprId]) -> Option<TypeId> {
        let span = self.ast.expr(e).span;
        let (bc, ret) = match name.name.as_str() {
            "worker_count" => {
                self.arity(0, 0, args, "Parallel.worker_count", span);
                (BuiltinCall::ParWorkerCount, TypePool::USIZE)
            }
            "set_worker_count" => {
                if self.arity(1, 1, args, "Parallel.set_worker_count", span) {
                    self.coerce(args[0], TypePool::USIZE);
                }
                (BuiltinCall::ParSetWorkerCount, TypePool::VOID)
            }
            _ => return None,
        };
        self.sema.expr_res[base.idx()] = Res::Namespace;
        self.sema.uses_threads = true;
        self.sema.builtin_calls.insert(e, bc);
        Some(ret)
    }

    /// `atomic<T>` / `Mutex<T>` / `Job<T>` type expressions.
    pub(super) fn concurrency_type(&mut self, name: &Ident, args: &[TypeExprId], span: Span) -> TypeId {
        if args.len() != 1 {
            self.err(Diagnostic::error("E0107", format!("`{}` takes 1 type argument but {} were supplied", name.name, args.len()), span, "expected 1 type argument"));
            return TypePool::ERROR;
        }
        let inner = self.resolve_type(args[0]);
        if inner == TypePool::ERROR {
            return TypePool::ERROR;
        }
        let arg_span = self.ast.ty(args[0]).span;
        match name.name.as_str() {
            "atomic" => {
                if !(self.sema.types.is_integer(inner) || inner == TypePool::BOOL || self.sema.types.is_ptr(inner)) {
                    self.err(
                        Diagnostic::error("E0913", format!("`atomic<{}>` is not supported", self.tn(inner)), arg_span, "invalid atomic element type")
                            .with_help("atomics hold an integer, `bool` or pointer; protect larger data with a `Mutex<T>`"),
                    );
                    return TypePool::ERROR;
                }
                self.sema.types.intern(Type::Atomic(inner))
            }
            "Mutex" => {
                if inner == TypePool::VOID {
                    self.err(Diagnostic::error("E0277", "`Mutex` element type cannot be `void`", arg_span, "invalid type argument"));
                    return TypePool::ERROR;
                }
                self.sema.uses_threads = true;
                self.sema.types.intern(Type::Mutex(inner))
            }
            _ => self.sema.types.intern(Type::Job(inner)),
        }
    }
}
