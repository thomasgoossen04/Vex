//! Index-based AST: all nodes live in flat pools inside `AstPool` and refer to each other by `Copy` ids.

use crate::span::Span;
use std::collections::HashMap;

macro_rules! id_type {
    ($name:ident) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub struct $name(pub u32);
        impl $name {
            pub fn idx(self) -> usize {
                self.0 as usize
            }
        }
    };
}

id_type!(ExprId);
id_type!(StmtId);
id_type!(DeclId);
id_type!(TypeExprId);
id_type!(ModuleId);

#[derive(Clone, Debug)]
pub struct Ident {
    pub name: String,
    pub span: Span,
}

/// Type syntax: Named, Generic { path, args } (Pool/Handle or user generics), Mut (leading `mut` on a non-pointer type,
/// e.g. `mut Iface`), Fn (`fn(A) -> R`), Ptr, Array, Slice, Infer.
#[derive(Clone, Debug)]
pub enum TypeExprKind {
    Named(Vec<Ident>),
    /// `Name<A, B>` / `mod.Name<A>`: built-in `Pool<T>`/`Handle<T>` or a user generic struct/enum.
    Generic { path: Vec<Ident>, args: Vec<TypeExprId> },
    /// `mut Named`: leading `mut` on a non-pointer type; makes an interface value mutable.
    Mut(TypeExprId),
    /// `fn(A, B) -> R` function pointer type.
    Fn { params: Vec<TypeExprId>, ret: TypeExprId },
    Ptr { inner: TypeExprId, mutable: bool, nullable: bool },
    Array { inner: TypeExprId, len: u64 },
    Slice { inner: TypeExprId, mutable: bool },
    Infer,
}

#[derive(Clone, Debug)]
pub struct TypeExpr {
    pub kind: TypeExprKind,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
    And,
    Or,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl BinOp {
    pub fn symbol(self) -> &'static str {
        use BinOp::*;
        match self {
            Add => "+",
            Sub => "-",
            Mul => "*",
            Div => "/",
            Rem => "%",
            BitAnd => "&",
            BitOr => "|",
            BitXor => "^",
            Shl => "<<",
            Shr => ">>",
            And => "&&",
            Or => "||",
            Eq => "==",
            Ne => "!=",
            Lt => "<",
            Le => "<=",
            Gt => ">",
            Ge => ">=",
        }
    }

    pub fn is_comparison(self) -> bool {
        matches!(self, BinOp::Eq | BinOp::Ne | BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge)
    }

    pub fn is_logical(self) -> bool {
        matches!(self, BinOp::And | BinOp::Or)
    }

    pub fn is_bitwise(self) -> bool {
        matches!(self, BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor | BinOp::Shl | BinOp::Shr)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
    BitNot,
    Deref,
}

/// Which layout property `ExprKind::TypeLayout` asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutKind {
    Size,
    Align,
}

/// Expression nodes; M6 adds Collect (`@collect(A)`) and Fields (`@fields(T[, A])`).
#[derive(Clone, Debug)]
pub enum ExprKind {
    Int(u64),
    Float(f64),
    Str(Vec<u8>),
    Char(u8),
    Bool(bool),
    Null,
    Ident(String),
    Field { base: ExprId, name: Ident },
    Index { base: ExprId, index: ExprId },
    Slice { base: ExprId, start: ExprId, end: ExprId },
    ArrayLit(Vec<ExprId>),
    Call { callee: ExprId, type_args: Vec<TypeExprId>, args: Vec<ExprId> },
    Unary { op: UnOp, operand: ExprId },
    AddrOf { mutable: bool, operand: ExprId },
    Binary { op: BinOp, lhs: ExprId, rhs: ExprId },
    Assign { op: Option<BinOp>, target: ExprId, value: ExprId },
    Cast { expr: ExprId, ty: TypeExprId },
    StructLit { ty: TypeExprId, fields: Vec<(Ident, ExprId)> },
    Coalesce { lhs: ExprId, rhs: ExprId },
    /// `@collect(Attr)`.
    Collect { attr: Vec<Ident> },
    /// `@fields(T)` / `@fields(T, Attr)`.
    Fields { ty: TypeExprId, attr: Option<Vec<Ident>> },
    /// `@schema(T)` / `@schema(T, A, B, ...)`: the recursive type description of `T` (attributes `A`, `B`, ...).
    Schema { ty: TypeExprId, attrs: Vec<Vec<Ident>> },
    /// `@embed("path"[, align: N])` (`dir: false`) or `@embed_dir("dir"[, align: N])` (`dir: true`).
    /// `path` is relative to the containing source file; `align` keeps the literal's span for diagnostics.
    Embed { path: String, align: Option<(u64, Span)>, dir: bool },
    /// `@sizeof(T)` / `@alignof(T)`: a `usize` computed by the C compiler (not a Vex constant).
    TypeLayout { ty: TypeExprId, kind: LayoutKind },
    /// `@slice(ptr, len)`: a slice over `len` elements starting at `ptr`.
    PtrSlice { ptr: ExprId, len: ExprId },
    /// `spawn f(args)` / `spawn x.m(args)`: runs the call as a job; the value is a `Job<T>`.
    Spawn { call: ExprId },
    /// `try e`: the value inside an `Option` / `Result` / `Status`, or return its failure from the function.
    Try { operand: ExprId },
    /// `e catch (name) handler`: the value inside `e`, or run `handler` (which never falls through) on failure.
    Catch { operand: ExprId, binding: Option<Ident>, handler: StmtId },
    Error,
}

#[derive(Clone, Debug)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Binding {
    pub mutable: bool,
    pub ty: TypeExprId,
    pub name: Ident,
}

#[derive(Clone, Debug)]
pub enum IfCond {
    Expr(ExprId),
    Unwrap { binding: Binding, value: ExprId },
}

#[derive(Clone, Debug)]
pub enum PatKind {
    Wildcard,
    Expr(ExprId),
    Variant { path: Vec<Ident>, bindings: Vec<Ident> },
}

#[derive(Clone, Debug)]
pub struct MatchArm {
    pub pat: PatKind,
    pub pat_span: Span,
    pub body: StmtId,
}

/// Operator of a `reduce(op: var)` clause on a `parallel for`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReduceOp {
    Add,
    Mul,
    Min,
    Max,
    BitAnd,
    BitOr,
    BitXor,
    And,
    Or,
}

impl ReduceOp {
    pub fn symbol(self) -> &'static str {
        match self {
            ReduceOp::Add => "+",
            ReduceOp::Mul => "*",
            ReduceOp::Min => "min",
            ReduceOp::Max => "max",
            ReduceOp::BitAnd => "&",
            ReduceOp::BitOr => "|",
            ReduceOp::BitXor => "^",
            ReduceOp::And => "&&",
            ReduceOp::Or => "||",
        }
    }
}

/// `op: var` inside `reduce(...)`.
#[derive(Clone, Debug)]
pub struct ReduceClause {
    pub op: ReduceOp,
    pub var: Ident,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub enum ForKind {
    Range { var: Ident, start: ExprId, end: ExprId },
    Iter { index: Option<Ident>, var: Ident, by_ptr: bool, mutable: bool, iter: ExprId },
    CStyle { init: Option<StmtId>, cond: Option<ExprId>, step: Option<ExprId> },
}

/// Statement node kinds (var, expr, if/unwrap-if, while, return, defer, block, break, continue).
#[derive(Clone, Debug)]
pub enum StmtKind {
    Var { binding: Binding, init: Option<ExprId> },
    Expr(ExprId),
    If { cond: IfCond, then: StmtId, els: Option<StmtId> },
    While { cond: ExprId, body: StmtId },
    For { kind: ForKind, body: StmtId },
    /// `parallel for (...) [reduce(op: var, ...)] body`: iterations run on the job pool.
    ParFor { kind: ForKind, reduce: Vec<ReduceClause>, body: StmtId },
    /// `scope { ... }`: every `spawn` inside joins before the block is left.
    Scope(StmtId),
    Match { scrutinee: ExprId, arms: Vec<MatchArm> },
    Assert { cond: ExprId, msg: Option<ExprId> },
    AssertEq { lhs: ExprId, rhs: ExprId },
    DebugAssert { cond: ExprId, msg: Option<ExprId> },
    StaticAssert { cond: ExprId, msg: Option<ExprId> },
    Panic(ExprId),
    Discard(ExprId),
    Return(Option<ExprId>),
    Defer(StmtId),
    /// `errdefer stmt;`: runs when the enclosing function exits with a failure while this block is active.
    ErrDefer(StmtId),
    /// `with <target> <op>= <value>;`: saves `target`, assigns, and restores it when the block exits.
    With { target: ExprId, op: Option<BinOp>, value: ExprId },
    Block(Vec<StmtId>),
    Break,
    Continue,
    Error,
}

#[derive(Clone, Debug)]
pub struct Stmt {
    pub kind: StmtKind,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct Param {
    pub binding: Binding,
    pub is_self: bool,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct FieldDecl {
    pub is_pub: bool,
    pub ty: TypeExprId,
    pub name: Ident,
    pub attrs: Vec<AttrUse>,
    pub doc: Option<String>,
}

/// `@Name(args)` attached to a function, struct or field.
#[derive(Clone, Debug)]
pub struct AttrUse {
    pub path: Vec<Ident>,
    pub args: Vec<(Option<Ident>, ExprId)>,
    pub span: Span,
}

/// `T` or `T: Iface + Other` in `<...>` after a function, struct or enum name.
#[derive(Clone, Debug)]
pub struct GenericParam {
    pub name: Ident,
    pub bounds: Vec<Vec<Ident>>,
}

/// `ret name(self | mut self, params...);` inside an `interface`.
#[derive(Clone, Debug)]
pub struct IfaceMethodDecl {
    pub name: Ident,
    pub mut_self: bool,
    pub params: Vec<Param>,
    pub ret: TypeExprId,
    pub span: Span,
    pub doc: Option<String>,
}

/// What an `attribute` may be attached to and collected from.
#[derive(Clone, Debug)]
pub enum AttrTarget {
    Any,
    Fn(TypeExprId),
    Struct,
}

#[derive(Clone, Debug)]
pub struct EnumVariant {
    pub name: Ident,
    pub fields: Vec<FieldDecl>,
    pub discr: Option<ExprId>,
    pub span: Span,
    pub doc: Option<String>,
}

/// One `Type name [= init];` inside a `context { ... }` block.
#[derive(Clone, Debug)]
pub struct ContextField {
    pub ty: TypeExprId,
    pub name: Ident,
    pub init: Option<ExprId>,
    pub doc: Option<String>,
}

/// Top-level declarations: Func/Struct/Enum (with generic params; Struct also `: I` conformances), Interface,
/// Attribute, Test, Global, Import, CImport. Decl carries `attrs: Vec<AttrUse>`.
#[derive(Clone, Debug)]
pub enum DeclKind {
    Func { owner: Option<Ident>, name: Ident, generics: Vec<GenericParam>, params: Vec<Param>, ret: TypeExprId, body: StmtId },
    Struct { name: Ident, generics: Vec<GenericParam>, impls: Vec<Vec<Ident>>, fields: Vec<FieldDecl> },
    Enum { name: Ident, generics: Vec<GenericParam>, variants: Vec<EnumVariant> },
    /// `[pub] distinct Name Base;`: nominal wrapper over a primitive base type.
    Distinct { name: Ident, base: TypeExprId },
    Interface { name: Ident, methods: Vec<IfaceMethodDecl> },
    Attribute { name: Ident, target: AttrTarget, fields: Vec<FieldDecl> },
    Test { name: String, should_panic: Option<Option<String>>, body: StmtId },
    StaticAssert { cond: ExprId, msg: Option<ExprId>, span: Span },
    Global { binding: Binding, init: Option<ExprId> },
    Import { path: Vec<Ident>, glob: Option<Span>, alias: Option<Ident> },
    CImport { header: String, header_span: Span, alias: Ident },
    CppImport { header: String, header_span: Span, alias: Ident },
    /// `[pub] context { fields }`: this module's fields of the implicit per-thread `ctx`.
    Context { fields: Vec<ContextField>, span: Span },
}

#[derive(Clone, Debug)]
pub struct Decl {
    pub kind: DeclKind,
    pub is_pub: bool,
    pub attrs: Vec<AttrUse>,
    pub doc: Option<String>,
}

impl Decl {
    pub fn name(&self) -> Option<&Ident> {
        match &self.kind {
            DeclKind::Func { name, .. }
            | DeclKind::Struct { name, .. }
            | DeclKind::Enum { name, .. }
            | DeclKind::Distinct { name, .. }
            | DeclKind::Interface { name, .. }
            | DeclKind::Attribute { name, .. } => Some(name),
            DeclKind::Global { binding, .. } => Some(&binding.name),
            DeclKind::Import { path, glob: None, alias } => alias.as_ref().or(path.last()),
            DeclKind::Import { glob: Some(_), .. } => None,
            DeclKind::CImport { alias, .. } | DeclKind::CppImport { alias, .. } => Some(alias),
            DeclKind::Test { .. } | DeclKind::StaticAssert { .. } | DeclKind::Context { .. } => None,
        }
    }
}

/// One parsed .vx file: its dotted path, top-level items (only active ones after cfg.rs), and the optional module guard
/// `@if(c);`.
#[derive(Clone, Debug)]
pub struct Module {
    pub path: Vec<Ident>,
    pub decls: Vec<DeclId>,
    /// `@if(cond);` directly after the `module` line: the whole module exists only when `cond` holds.
    pub guard: Option<ExprId>,
    pub doc: Option<String>,
    /// `clib module a.b;`: the custom module kind keyword (spec/20-module-kinds.md), `None` for a normal module.
    pub kind: Option<Ident>,
}

/// Conjunction of `@if` conditions guarding top-level items or a statement block: active when every
/// `(cond, expected)` term evaluates to `expected` (`@else` branches add the earlier conditions as `false`).
/// `span` is the guarded region (for inactive-code reporting).
#[derive(Clone, Debug)]
pub struct CfgGuard {
    pub terms: Vec<(ExprId, bool)>,
    pub span: Span,
}

impl Module {
    pub fn dotted(&self) -> String {
        self.path.iter().map(|i| i.name.as_str()).collect::<Vec<_>>().join(".")
    }

    /// C name prefix of a module (`game.player` -> `game_player`).
    pub fn c_prefix(&self) -> String {
        self.path.iter().map(|i| i.name.as_str()).collect::<Vec<_>>().join("_")
    }
}

/// Flat arena pools holding every AST node of all modules; nodes are addressed by Copy ids. Also holds the parser's
/// `@if` guards (per item and per statement branch), consumed by cfg.rs before binding.
#[derive(Default)]
pub struct AstPool {
    pub exprs: Vec<Expr>,
    pub stmts: Vec<Stmt>,
    pub decls: Vec<Decl>,
    pub types: Vec<TypeExpr>,
    pub modules: Vec<Module>,
    /// `@if` guards (conditional compilation); evaluated and removed by `cfg.rs` before binding.
    pub cfg_guards: Vec<CfgGuard>,
    /// Top-level items written inside an `@if` (index into `cfg_guards`).
    pub decl_guard: HashMap<DeclId, u32>,
    /// Statement blocks that are `@if` branches (index into `cfg_guards`); an active branch is spliced into
    /// its enclosing block, an inactive one dropped. An empty guard marks the wrapper of an `@if` chain.
    pub stmt_guard: HashMap<StmtId, u32>,
}

impl AstPool {
    pub fn add_expr(&mut self, kind: ExprKind, span: Span) -> ExprId {
        self.exprs.push(Expr { kind, span });
        ExprId(self.exprs.len() as u32 - 1)
    }

    pub fn add_stmt(&mut self, kind: StmtKind, span: Span) -> StmtId {
        self.stmts.push(Stmt { kind, span });
        StmtId(self.stmts.len() as u32 - 1)
    }

    pub fn add_decl(&mut self, decl: Decl) -> DeclId {
        self.decls.push(decl);
        DeclId(self.decls.len() as u32 - 1)
    }

    pub fn add_type(&mut self, kind: TypeExprKind, span: Span) -> TypeExprId {
        self.types.push(TypeExpr { kind, span });
        TypeExprId(self.types.len() as u32 - 1)
    }

    pub fn add_cfg_guard(&mut self, terms: Vec<(ExprId, bool)>, span: Span) -> u32 {
        self.cfg_guards.push(CfgGuard { terms, span });
        self.cfg_guards.len() as u32 - 1
    }

    pub fn add_module(&mut self, module: Module) -> ModuleId {
        self.modules.push(module);
        ModuleId(self.modules.len() as u32 - 1)
    }

    pub fn expr(&self, id: ExprId) -> &Expr {
        &self.exprs[id.idx()]
    }

    pub fn stmt(&self, id: StmtId) -> &Stmt {
        &self.stmts[id.idx()]
    }

    pub fn decl(&self, id: DeclId) -> &Decl {
        &self.decls[id.idx()]
    }

    /// Generic parameters of a function, struct or enum decl (empty otherwise).
    pub fn generics(&self, id: DeclId) -> &[GenericParam] {
        match &self.decl(id).kind {
            DeclKind::Func { generics, .. } | DeclKind::Struct { generics, .. } | DeclKind::Enum { generics, .. } => generics,
            _ => &[],
        }
    }

    pub fn ty(&self, id: TypeExprId) -> &TypeExpr {
        &self.types[id.idx()]
    }

    pub fn module(&self, id: ModuleId) -> &Module {
        &self.modules[id.idx()]
    }

    /// Whether control can never reach the end of statement `s`: every path returns or panics (E0318's check;
    /// the C emitter marks the end of an exhaustive `match` that always returns as `unreachable()`).
    pub fn always_returns(&self, s: StmtId) -> bool {
        match &self.stmt(s).kind {
            StmtKind::Return(_) | StmtKind::Panic(_) => true,
            StmtKind::Block(stmts) => stmts.iter().any(|s| self.always_returns(*s)),
            StmtKind::If { then, els: Some(els), .. } => self.always_returns(*then) && self.always_returns(*els),
            StmtKind::While { cond, body } => matches!(self.expr(*cond).kind, ExprKind::Bool(true)) && !self.contains_break(*body),
            StmtKind::Match { arms, .. } => !arms.is_empty() && arms.iter().all(|a| self.always_returns(a.body)),
            _ => false,
        }
    }

    /// Whether `s` contains a `break` (also one that belongs to a nested loop).
    pub fn contains_break(&self, s: StmtId) -> bool {
        match &self.stmt(s).kind {
            StmtKind::Break => true,
            StmtKind::Block(stmts) => stmts.iter().any(|s| self.contains_break(*s)),
            StmtKind::If { then, els, .. } => self.contains_break(*then) || els.is_some_and(|e| self.contains_break(e)),
            StmtKind::Match { arms, .. } => arms.iter().any(|a| self.contains_break(a.body)),
            StmtKind::Defer(inner) | StmtKind::ErrDefer(inner) => self.contains_break(*inner),
            _ => false,
        }
    }
}

// Deep copies used to monomorphize generic functions: every expression, statement and type expression
// of the body gets a fresh id so the binder can record per-instance types in its side tables.
impl AstPool {
    /// Calls `f` on every expression inside statement `s` (pre-order; `static_assert` conditions excluded).
    /// The parameter names a `@noescape` / `@escapes` use names: its string arguments, or every parameter
    /// (`params`) when it has none.
    pub fn pinned_param_names<'a>(&self, u: &AttrUse, params: impl Iterator<Item = &'a str>) -> Vec<String> {
        if u.args.is_empty() {
            return params.map(str::to_string).collect();
        }
        u.args
            .iter()
            .filter_map(|(_, e)| match &self.expr(*e).kind {
                ExprKind::Str(b) => Some(String::from_utf8_lossy(b).into_owned()),
                _ => None,
            })
            .collect()
    }

    pub fn walk_stmt(&self, s: StmtId, f: &mut dyn FnMut(ExprId)) {
        match &self.stmt(s).kind {
            StmtKind::Var { init, .. } => {
                if let Some(i) = init {
                    self.walk_expr(*i, f);
                }
            }
            StmtKind::Expr(e) | StmtKind::Panic(e) | StmtKind::Discard(e) | StmtKind::Return(Some(e)) => self.walk_expr(*e, f),
            StmtKind::If { cond, then, els } => {
                match cond {
                    IfCond::Expr(c) => self.walk_expr(*c, f),
                    IfCond::Unwrap { value, .. } => self.walk_expr(*value, f),
                }
                self.walk_stmt(*then, f);
                if let Some(e) = els {
                    self.walk_stmt(*e, f);
                }
            }
            StmtKind::While { cond, body } => {
                self.walk_expr(*cond, f);
                self.walk_stmt(*body, f);
            }
            StmtKind::For { kind, body } | StmtKind::ParFor { kind, body, .. } => {
                match kind {
                    ForKind::Range { start, end, .. } => {
                        self.walk_expr(*start, f);
                        self.walk_expr(*end, f);
                    }
                    ForKind::Iter { iter, .. } => self.walk_expr(*iter, f),
                    ForKind::CStyle { init, cond, step } => {
                        if let Some(i) = init {
                            self.walk_stmt(*i, f);
                        }
                        if let Some(c) = cond {
                            self.walk_expr(*c, f);
                        }
                        if let Some(st) = step {
                            self.walk_expr(*st, f);
                        }
                    }
                }
                self.walk_stmt(*body, f);
            }
            StmtKind::Scope(b) | StmtKind::Defer(b) | StmtKind::ErrDefer(b) => self.walk_stmt(*b, f),
            StmtKind::With { target, value, .. } => {
                self.walk_expr(*target, f);
                self.walk_expr(*value, f);
            }
            StmtKind::Match { scrutinee, arms } => {
                self.walk_expr(*scrutinee, f);
                for a in arms {
                    if let PatKind::Expr(e) = &a.pat {
                        self.walk_expr(*e, f);
                    }
                    self.walk_stmt(a.body, f);
                }
            }
            StmtKind::Assert { cond, msg } | StmtKind::DebugAssert { cond, msg } => {
                self.walk_expr(*cond, f);
                if let Some(m) = msg {
                    self.walk_expr(*m, f);
                }
            }
            StmtKind::AssertEq { lhs, rhs } => {
                self.walk_expr(*lhs, f);
                self.walk_expr(*rhs, f);
            }
            StmtKind::Block(stmts) => {
                for st in stmts {
                    self.walk_stmt(*st, f);
                }
            }
            StmtKind::StaticAssert { .. } | StmtKind::Return(None) | StmtKind::Break | StmtKind::Continue | StmtKind::Error => {}
        }
    }

    /// Calls `f` on `e` and every expression nested in it, pre-order. Exhaustive over `ExprKind` on purpose.
    pub fn walk_expr(&self, e: ExprId, f: &mut dyn FnMut(ExprId)) {
        f(e);
        match &self.expr(e).kind {
            ExprKind::Field { base, .. } => self.walk_expr(*base, f),
            ExprKind::Index { base, index } => {
                self.walk_expr(*base, f);
                self.walk_expr(*index, f);
            }
            ExprKind::Slice { base, start, end } => {
                self.walk_expr(*base, f);
                self.walk_expr(*start, f);
                self.walk_expr(*end, f);
            }
            ExprKind::ArrayLit(elems) => {
                for x in elems {
                    self.walk_expr(*x, f);
                }
            }
            ExprKind::Call { callee, args, .. } => {
                self.walk_expr(*callee, f);
                for a in args {
                    self.walk_expr(*a, f);
                }
            }
            ExprKind::Unary { operand, .. } | ExprKind::AddrOf { operand, .. } => self.walk_expr(*operand, f),
            ExprKind::Binary { lhs, rhs, .. } | ExprKind::Coalesce { lhs, rhs } => {
                self.walk_expr(*lhs, f);
                self.walk_expr(*rhs, f);
            }
            ExprKind::Assign { target, value, .. } => {
                self.walk_expr(*target, f);
                self.walk_expr(*value, f);
            }
            ExprKind::Cast { expr, .. } => self.walk_expr(*expr, f),
            ExprKind::StructLit { fields, .. } => {
                for (_, v) in fields {
                    self.walk_expr(*v, f);
                }
            }
            ExprKind::PtrSlice { ptr, len } => {
                self.walk_expr(*ptr, f);
                self.walk_expr(*len, f);
            }
            ExprKind::Spawn { call } => self.walk_expr(*call, f),
            ExprKind::Try { operand } => self.walk_expr(*operand, f),
            ExprKind::Catch { operand, handler, .. } => {
                self.walk_expr(*operand, f);
                self.walk_stmt(*handler, f);
            }
            ExprKind::Int(_)
            | ExprKind::Float(_)
            | ExprKind::Str(_)
            | ExprKind::Char(_)
            | ExprKind::Bool(_)
            | ExprKind::Null
            | ExprKind::Ident(_)
            | ExprKind::Collect { .. }
            | ExprKind::Fields { .. }
            | ExprKind::Schema { .. }
            | ExprKind::Embed { .. }
            | ExprKind::TypeLayout { .. }
            | ExprKind::Error => {}
        }
    }


    /// Deep-copies a function body (exprs, stmts, type exprs get fresh ids) so a generic instance can be type-checked
    /// with its own side-table entries.
    pub fn clone_func_decl(&mut self, d: DeclId) -> Decl {
        let decl = self.decl(d).clone();
        let DeclKind::Func { owner, name, generics, params, ret, body } = decl.kind else { return decl };
        let body = self.clone_stmt(body);
        Decl { kind: DeclKind::Func { owner, name, generics, params, ret, body }, is_pub: decl.is_pub, attrs: Vec::new(), doc: decl.doc.clone() }
    }

    fn clone_type(&mut self, t: TypeExprId) -> TypeExprId {
        let te = self.ty(t).clone();
        let kind = match te.kind {
            TypeExprKind::Generic { path, args } => TypeExprKind::Generic { path, args: args.into_iter().map(|a| self.clone_type(a)).collect() },
            TypeExprKind::Mut(i) => TypeExprKind::Mut(self.clone_type(i)),
            TypeExprKind::Fn { params, ret } => {
                let params = params.into_iter().map(|p| self.clone_type(p)).collect();
                TypeExprKind::Fn { params, ret: self.clone_type(ret) }
            }
            TypeExprKind::Ptr { inner, mutable, nullable } => TypeExprKind::Ptr { inner: self.clone_type(inner), mutable, nullable },
            TypeExprKind::Array { inner, len } => TypeExprKind::Array { inner: self.clone_type(inner), len },
            TypeExprKind::Slice { inner, mutable } => TypeExprKind::Slice { inner: self.clone_type(inner), mutable },
            k @ (TypeExprKind::Named(_) | TypeExprKind::Infer) => k,
        };
        self.add_type(kind, te.span)
    }

    fn clone_binding(&mut self, b: &Binding) -> Binding {
        Binding { mutable: b.mutable, ty: self.clone_type(b.ty), name: b.name.clone() }
    }

    fn clone_expr(&mut self, e: ExprId) -> ExprId {
        let ex = self.expr(e).clone();
        let kind = match ex.kind {
            ExprKind::Field { base, name } => ExprKind::Field { base: self.clone_expr(base), name },
            ExprKind::Index { base, index } => ExprKind::Index { base: self.clone_expr(base), index: self.clone_expr(index) },
            ExprKind::Slice { base, start, end } => ExprKind::Slice { base: self.clone_expr(base), start: self.clone_expr(start), end: self.clone_expr(end) },
            ExprKind::ArrayLit(elems) => ExprKind::ArrayLit(elems.into_iter().map(|x| self.clone_expr(x)).collect()),
            ExprKind::Call { callee, type_args, args } => ExprKind::Call {
                callee: self.clone_expr(callee),
                type_args: type_args.into_iter().map(|t| self.clone_type(t)).collect(),
                args: args.into_iter().map(|a| self.clone_expr(a)).collect(),
            },
            ExprKind::Unary { op, operand } => ExprKind::Unary { op, operand: self.clone_expr(operand) },
            ExprKind::AddrOf { mutable, operand } => ExprKind::AddrOf { mutable, operand: self.clone_expr(operand) },
            ExprKind::Binary { op, lhs, rhs } => ExprKind::Binary { op, lhs: self.clone_expr(lhs), rhs: self.clone_expr(rhs) },
            ExprKind::Assign { op, target, value } => ExprKind::Assign { op, target: self.clone_expr(target), value: self.clone_expr(value) },
            ExprKind::Cast { expr, ty } => ExprKind::Cast { expr: self.clone_expr(expr), ty: self.clone_type(ty) },
            ExprKind::StructLit { ty, fields } => {
                ExprKind::StructLit { ty: self.clone_type(ty), fields: fields.into_iter().map(|(n, v)| (n, self.clone_expr(v))).collect() }
            }
            ExprKind::Coalesce { lhs, rhs } => ExprKind::Coalesce { lhs: self.clone_expr(lhs), rhs: self.clone_expr(rhs) },
            ExprKind::Fields { ty, attr } => ExprKind::Fields { ty: self.clone_type(ty), attr },
            ExprKind::Schema { ty, attrs } => ExprKind::Schema { ty: self.clone_type(ty), attrs },
            ExprKind::TypeLayout { ty, kind } => ExprKind::TypeLayout { ty: self.clone_type(ty), kind },
            ExprKind::PtrSlice { ptr, len } => ExprKind::PtrSlice { ptr: self.clone_expr(ptr), len: self.clone_expr(len) },
            ExprKind::Spawn { call } => ExprKind::Spawn { call: self.clone_expr(call) },
            ExprKind::Try { operand } => ExprKind::Try { operand: self.clone_expr(operand) },
            ExprKind::Catch { operand, binding, handler } => {
                ExprKind::Catch { operand: self.clone_expr(operand), binding, handler: self.clone_stmt(handler) }
            }
            k @ (ExprKind::Int(_)
            | ExprKind::Float(_)
            | ExprKind::Str(_)
            | ExprKind::Char(_)
            | ExprKind::Bool(_)
            | ExprKind::Null
            | ExprKind::Ident(_)
            | ExprKind::Collect { .. }
            | ExprKind::Embed { .. }
            | ExprKind::Error) => k,
        };
        self.add_expr(kind, ex.span)
    }

    fn clone_for_kind(&mut self, kind: ForKind) -> ForKind {
        match kind {
            ForKind::Range { var, start, end } => ForKind::Range { var, start: self.clone_expr(start), end: self.clone_expr(end) },
            ForKind::Iter { index, var, by_ptr, mutable, iter } => ForKind::Iter { index, var, by_ptr, mutable, iter: self.clone_expr(iter) },
            ForKind::CStyle { init, cond, step } => ForKind::CStyle {
                init: init.map(|i| self.clone_stmt(i)),
                cond: cond.map(|c| self.clone_expr(c)),
                step: step.map(|s| self.clone_expr(s)),
            },
        }
    }

    fn clone_stmt(&mut self, s: StmtId) -> StmtId {
        let st = self.stmt(s).clone();
        let kind = match st.kind {
            StmtKind::Var { binding, init } => StmtKind::Var { binding: self.clone_binding(&binding), init: init.map(|i| self.clone_expr(i)) },
            StmtKind::Expr(e) => StmtKind::Expr(self.clone_expr(e)),
            StmtKind::If { cond, then, els } => {
                let cond = match cond {
                    IfCond::Expr(c) => IfCond::Expr(self.clone_expr(c)),
                    IfCond::Unwrap { binding, value } => IfCond::Unwrap { binding: self.clone_binding(&binding), value: self.clone_expr(value) },
                };
                StmtKind::If { cond, then: self.clone_stmt(then), els: els.map(|e| self.clone_stmt(e)) }
            }
            StmtKind::While { cond, body } => StmtKind::While { cond: self.clone_expr(cond), body: self.clone_stmt(body) },
            StmtKind::For { kind, body } => {
                let kind = self.clone_for_kind(kind);
                StmtKind::For { kind, body: self.clone_stmt(body) }
            }
            StmtKind::ParFor { kind, reduce, body } => {
                let kind = self.clone_for_kind(kind);
                StmtKind::ParFor { kind, reduce, body: self.clone_stmt(body) }
            }
            StmtKind::Scope(body) => StmtKind::Scope(self.clone_stmt(body)),
            StmtKind::Match { scrutinee, arms } => {
                let scrutinee = self.clone_expr(scrutinee);
                let arms = arms
                    .into_iter()
                    .map(|a| MatchArm {
                        pat: match a.pat {
                            PatKind::Expr(e) => PatKind::Expr(self.clone_expr(e)),
                            p => p,
                        },
                        pat_span: a.pat_span,
                        body: self.clone_stmt(a.body),
                    })
                    .collect();
                StmtKind::Match { scrutinee, arms }
            }
            StmtKind::Assert { cond, msg } => StmtKind::Assert { cond: self.clone_expr(cond), msg: msg.map(|m| self.clone_expr(m)) },
            StmtKind::AssertEq { lhs, rhs } => StmtKind::AssertEq { lhs: self.clone_expr(lhs), rhs: self.clone_expr(rhs) },
            StmtKind::DebugAssert { cond, msg } => StmtKind::DebugAssert { cond: self.clone_expr(cond), msg: msg.map(|m| self.clone_expr(m)) },
            StmtKind::StaticAssert { cond, msg } => StmtKind::StaticAssert { cond: self.clone_expr(cond), msg: msg.map(|m| self.clone_expr(m)) },
            StmtKind::Panic(msg) => StmtKind::Panic(self.clone_expr(msg)),
            StmtKind::Discard(e) => StmtKind::Discard(self.clone_expr(e)),
            StmtKind::Return(v) => StmtKind::Return(v.map(|v| self.clone_expr(v))),
            StmtKind::Defer(inner) => StmtKind::Defer(self.clone_stmt(inner)),
            StmtKind::ErrDefer(inner) => StmtKind::ErrDefer(self.clone_stmt(inner)),
            StmtKind::With { target, op, value } => StmtKind::With { target: self.clone_expr(target), op, value: self.clone_expr(value) },
            StmtKind::Block(stmts) => StmtKind::Block(stmts.into_iter().map(|s| self.clone_stmt(s)).collect()),
            k @ (StmtKind::Break | StmtKind::Continue | StmtKind::Error) => k,
        };
        self.add_stmt(kind, st.span)
    }
}
