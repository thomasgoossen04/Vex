//! Error handling sugar over `std.core`'s `Option<T>`, `Result<T, E>` and `Status<E>`: `try e`,
//! `e catch (name) handler` and `??` with a default value (spec/25-error-handling.md).
//! Part of the binder: type checking and position rules only; the C emitter lowers them.

use super::*;

/// Which `std.core` type an operand of `try` / `catch` / `??` is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TryKind {
    Option,
    Result,
    Status,
}

/// The layout of an `Option` / `Result` / `Status` instance as `try` sees it.
#[derive(Clone, Copy, Debug)]
pub struct TryShape {
    pub kind: TryKind,
    /// The enum instance.
    pub decl: DeclId,
    /// Variant index of `Some` / `Ok`.
    pub ok: usize,
    /// Variant index of `None` / `Err`.
    pub fail: usize,
    /// The success payload (`value`), `void` for `Status`.
    pub value: TypeId,
    /// The failure payload (`error`), `void` for `Option`.
    pub error: TypeId,
}

impl Sema {
    /// The `try` shape of `t` when it is an instance of `std.core.Option`, `Result` or `Status`.
    pub fn try_shape(&self, ast: &AstPool, t: TypeId) -> Option<TryShape> {
        let Type::Enum(d) = self.types.get(t) else { return None };
        let d = *d;
        let info = self.enums.get(&d)?;
        let origin = self.enums.get(&self.origin(d))?;
        let path = &ast.module(origin.module).path;
        if path.len() != 2 || path[0].name != "std" || path[1].name != "core" {
            return None;
        }
        let variant = |name: &str| info.variants.iter().position(|v| v.name == name);
        let field = |vi: usize, name: &str| info.variants[vi].fields.iter().find(|f| f.name == name).map(|f| f.ty);
        let (kind, ok, fail) = match origin.name.as_str() {
            "Option" => (TryKind::Option, variant("Some")?, variant("None")?),
            "Result" => (TryKind::Result, variant("Ok")?, variant("Err")?),
            "Status" => (TryKind::Status, variant("Ok")?, variant("Err")?),
            _ => return None,
        };
        let value = if kind == TryKind::Status { TypePool::VOID } else { field(ok, "value")? };
        let error = if kind == TryKind::Option { TypePool::VOID } else { field(fail, "error")? };
        Some(TryShape { kind, decl: d, ok, fail, value, error })
    }
}

impl Binder<'_> {
    /// Runs `f` with `try` / `catch` forbidden (they would run conditionally or repeatedly): `why` is the label.
    pub(super) fn without_try<R>(&mut self, why: &'static str, f: impl FnOnce(&mut Self) -> R) -> R {
        let saved = self.no_try.replace(why);
        let r = f(self);
        self.no_try = saved;
        r
    }

    /// E0882 when `try` / `catch` (`kw`) appears where it cannot run exactly once before its statement.
    fn check_try_position(&mut self, kw: &str, span: Span) -> bool {
        let Some(why) = self.no_try else { return true };
        self.err(
            Diagnostic::error("E0882", format!("`{kw}` cannot be used here"), span, why)
                .with_help(format!("move it into its own statement first: `var x = {kw} ...;`")),
        );
        false
    }

    /// The operand's shape, or E0880.
    fn operand_shape(&mut self, kw: &str, operand: ExprId) -> Option<TryShape> {
        let t = self.sema.ty(operand);
        if self.sema.types.is_lenient(t) {
            return None;
        }
        let shape = self.sema.try_shape(self.ast, t);
        if shape.is_none() {
            self.err(
                Diagnostic::error("E0880", format!("`{kw}` needs an `Option`, `Result` or `Status`"), self.ast.expr(operand).span, format!("this has type `{}`", self.tn(t)))
                    .with_help("these come from `std.core` (`import std.core.*;`); a nullable pointer `T?` is unwrapped with `if (T* x = p)` or `??`"),
            );
        }
        shape
    }

    /// `try operand`: the success value; the failure must fit the function's return type (E0881).
    pub(super) fn check_try(&mut self, operand: ExprId, span: Span) -> TypeId {
        let placed = self.check_try_position("try", span);
        self.expr(operand, None);
        if placed && self.in_defer {
            self.err(Diagnostic::error("E0805", "cannot use `try` inside a `defer`", span, "deferred code cannot return"));
        } else if placed && self.par_loop.is_some() {
            self.err(
                Diagnostic::error("E0906", "cannot use `try` inside a `parallel for` body", span, "iterations run as independent jobs")
                    .with_help("handle the failure per element with `catch ... continue;` or collect it in the result"),
            );
        }
        let Some(shape) = self.operand_shape("try", operand) else { return TypePool::ERROR };
        let ret = self.current_ret;
        if self.sema.types.is_lenient(ret) {
            return shape.value;
        }
        let fits = match (shape.kind, self.sema.try_shape(self.ast, ret)) {
            (TryKind::Option, Some(r)) => r.kind == TryKind::Option,
            (_, Some(r)) => r.kind != TryKind::Option && r.error == shape.error,
            (_, None) => false,
        };
        if !fits {
            let ret_shape = self.sema.try_shape(self.ast, ret);
            let what = match shape.kind {
                TryKind::Option => "an `Option`".to_string(),
                _ => {
                    let name = self.tn(shape.error);
                    format!("{} `{name}` error", super::concurrency::article(&name))
                }
            };
            let mut d = if self.in_test {
                Diagnostic::error("E0881", "`try` cannot pass a failure out of a test", span, "tests return nothing")
                    .with_help("use `.unwrap()` / `.expect(\"...\")`, or `catch` to handle the failure")
            } else {
                Diagnostic::error("E0881", format!("`try` cannot pass {what} up from a function returning `{}`", self.tn(ret)), span, "the failure does not fit the return type")
            };
            if !self.in_test {
                d = match (shape.kind, ret_shape) {
                    (TryKind::Option, Some(_)) => d.with_help("turn the missing value into an error: `x catch return err(MyError.Missing);`"),
                    (_, Some(r)) if r.kind == TryKind::Option => d.with_help("drop the error: `x catch return none();`"),
                    (_, Some(r)) => d.with_help(format!("convert the error to `{}`: `x catch (e) return err(convert(e));`", self.tn(r.error))),
                    (TryKind::Option, None) => d.with_help("return an `Option<T>`, or handle the failure with `catch` or `??`"),
                    (_, None) => d.with_help(format!("return a `Result<T, {0}>` or `Status<{0}>`, or handle the failure with `catch`", self.tn(shape.error))),
                };
            }
            self.err(d);
        }
        shape.value
    }

    /// `operand catch (binding) handler`: the success value; the handler sees the error and must not fall through.
    pub(super) fn check_catch(&mut self, e: ExprId, operand: ExprId, binding: Option<&Ident>, handler: StmtId, span: Span) -> TypeId {
        self.check_try_position("catch", span);
        self.expr(operand, None);
        let shape = self.operand_shape("catch", operand);
        self.scopes.push(HashMap::new());
        if let Some(b) = binding {
            match shape {
                Some(s) if s.kind == TryKind::Option => {
                    self.err(
                        Diagnostic::error("E0880", "an `Option` has no error to bind", b.span, "`None` carries no value")
                            .with_help("drop the binding: `x catch return ...;`"),
                    );
                }
                _ => {
                    let ty = shape.map(|s| s.error).unwrap_or(TypePool::ERROR);
                    let l = self.declare_local(b, ty, false, false);
                    self.sema.catch_locals.insert(e, l);
                }
            }
        }
        self.stmt(handler);
        self.scopes.pop();
        if !self.always_exits(handler, false) {
            self.err(
                Diagnostic::error("E0883", "a `catch` handler must not fall through", self.ast.stmt(handler).span, "control can reach the end of the handler")
                    .with_help("end it with `return`, `break`, `continue` or `panic(...)`; use `??` to substitute a default value"),
            );
        }
        shape.map(|s| s.value).unwrap_or(TypePool::ERROR)
    }

    /// Whether `s` always leaves the current flow (`return`, `panic`, or `break` / `continue` of an enclosing
    /// loop; inside a `match`, `break` only leaves the `match`).
    fn always_exits(&self, s: StmtId, in_match: bool) -> bool {
        match &self.ast.stmt(s).kind {
            StmtKind::Return(_) | StmtKind::Panic(_) => true,
            StmtKind::Break | StmtKind::Continue => !in_match,
            StmtKind::Block(stmts) => stmts.iter().any(|s| self.always_exits(*s, in_match)),
            StmtKind::If { then, els: Some(els), .. } => self.always_exits(*then, in_match) && self.always_exits(*els, in_match),
            StmtKind::While { .. } => self.ast.always_returns(s),
            StmtKind::Match { arms, .. } => !arms.is_empty() && arms.iter().all(|a| self.always_exits(a.body, true)),
            _ => false,
        }
    }

    /// `lhs ?? rhs` where `lhs` is an `Option` / `Result` (`lt`): the success value, else `rhs` (a value of the
    /// payload type, or another `lhs`-typed value, which keeps the result wrapped).
    pub(super) fn coalesce_value(&mut self, shape: TryShape, lt: TypeId, lhs: ExprId, rhs: ExprId) -> TypeId {
        if shape.kind == TryKind::Status {
            self.without_try("the right side of `??` is only evaluated on failure", |b| b.expr(rhs, None));
            self.err(
                Diagnostic::error("E0880", "`??` needs an `Option` or `Result` on its left side", self.ast.expr(lhs).span, "a `Status` carries no value to fall back from")
                    .with_help("handle the failure with `catch`, or pass it up with `try`"),
            );
            return TypePool::ERROR;
        }
        let rt = self.without_try("the right side of `??` is only evaluated on failure", |b| b.expr(rhs, Some(shape.value)));
        if rt == lt {
            lt
        } else if self.compat(rt, shape.value).is_ok() {
            self.check_coerce(rhs, rt, shape.value);
            shape.value
        } else {
            self.err(Diagnostic::error("E0308", "mismatched types", self.ast.expr(rhs).span, format!("expected `{}`, found `{}`", self.tn(shape.value), self.tn(rt))));
            TypePool::ERROR
        }
    }
}
