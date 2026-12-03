//! `@sizeof(T)` / `@alignof(T)` and `@slice(ptr, len)` typing. Part of the binder: the C emitter
//! lowers them to `sizeof`/`alignof` and a slice compound literal; the analyzer null-checks the
//! pointer of `@slice` and carries its origin over to the slice.

use super::*;

impl Binder<'_> {
    /// `@sizeof(T)` / `@alignof(T)` → `usize`. `T` may be a type parameter inside a generic body:
    /// every instance is re-checked with the concrete type, which the emitter reads from `type_expr_ty`.
    pub(super) fn type_layout_expr(&mut self, ty: TypeExprId, kind: LayoutKind, span: Span) -> TypeId {
        let t = self.resolve_type(ty);
        if matches!(self.sema.types.get(t), Type::Void | Type::Null) {
            let name = if kind == LayoutKind::Size { "@sizeof" } else { "@alignof" };
            self.err(
                Diagnostic::error("E0844", format!("`{name}` of type `{}`, which has no size", self.tn(t)), span, "type has no size")
                    .with_help("`void` is only usable behind a pointer"),
            );
        }
        TypePool::USIZE
    }

    /// `@slice(ptr, len)`: `T*` → `T[]`, `mut T*` → `mut T[]` (read-only where a `T[]` is expected).
    /// Nullable pointers type-check here and are rejected by the analyzer (E0801).
    pub(super) fn ptr_slice_expr(&mut self, ptr: ExprId, len: ExprId, expected: Option<TypeId>) -> TypeId {
        let pt = self.expr(ptr, None);
        let lt = self.expr(len, Some(TypePool::USIZE));
        if !self.sema.types.is_integer(lt) && !self.sema.types.is_lenient(lt) {
            self.err(Diagnostic::error("E0308", "slice length must be an integer", self.ast.expr(len).span, format!("found `{}`", self.tn(lt))));
        }
        match self.sema.types.get(pt).clone() {
            Type::Ptr { pointee, .. } if pointee == TypePool::VOID => {
                self.err(
                    Diagnostic::error("E0845", "cannot build a slice from a `void` pointer", self.ast.expr(ptr).span, "element type unknown")
                        .with_help("cast it to a typed pointer first: `@slice(p as mut T*, n)`"),
                );
                TypePool::ERROR
            }
            Type::Ptr { pointee, mutable, .. } => {
                let expect_ro = expected.is_some_and(|x| matches!(self.sema.types.get(x), Type::Slice { mutable: false, .. }));
                self.sema.types.slice(pointee, mutable && !expect_ro)
            }
            Type::Error | Type::CUnknown => pt,
            _ => {
                self.err(Diagnostic::error("E0845", format!("`@slice` needs a pointer, found `{}`", self.tn(pt)), self.ast.expr(ptr).span, "not a pointer")
                    .with_help("to slice an array or slice, use `xs[lo..hi]`"));
                TypePool::ERROR
            }
        }
    }
}
