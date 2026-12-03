//! Type checking for built-in SIMD vector types (`f32x4`, `i32x4`, `u8x16`, …),
//! their constructors, static helpers, methods, and lane shuffles.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SimdOp {
    Zero,
    Splat,
    Load,
    LoadSlice,
    Store,
    StoreSlice,
    Min,
    Max,
    Abs,
    Sqrt,
    Sum,
    Select,
    Swizzle,
    Shuffle,
}

impl Binder<'_> {
    /// Element-wise constructor `f32x4(a, b, c, d)` when `callee` is a built-in SIMD type name.
    pub(super) fn simd_constructor(&mut self, e: ExprId, callee: ExprId, args: &[ExprId]) -> Option<TypeId> {
        let ExprKind::Ident(bname) = &self.ast.expr(callee).kind.clone() else { return None };
        if self.lookup_local(bname).is_some() || self.lookup_item(self.module, bname).is_some() {
            return None;
        }
        let ty = self.sema.types.simd_from_name(bname)?;
        let (elem, lanes) = self.sema.types.simd_parts(ty)?;
        let span = self.ast.expr(e).span;
        self.sema.expr_res[callee.idx()] = Res::Namespace;
        if args.len() != lanes as usize {
            self.err(Diagnostic::error(
                "E0061",
                format!("`{bname}` takes {lanes} arguments but {} were supplied", args.len()),
                span,
                format!("expected {lanes} `{}` lane values", self.tn(elem)),
            ));
            for a in args {
                self.expr(*a, Some(elem));
            }
        } else {
            for a in args {
                self.coerce(*a, elem);
            }
        }
        self.sema.builtin_calls.insert(e, BuiltinCall::SimdNew(ty));
        Some(ty)
    }

    /// Static constructors on a SIMD type name: `f32x4.zero()`, `f32x4.splat(x)`, `f32x4.load(p)`, `f32x4.load_slice(s, off)`.
    pub(super) fn simd_static(&mut self, e: ExprId, base: ExprId, bname: &str, name: &Ident, args: &[ExprId]) -> Option<TypeId> {
        let ty = self.sema.types.simd_from_name(bname)?;
        let (elem, lanes) = self.sema.types.simd_parts(ty)?;
        let span = self.ast.expr(e).span;
        self.sema.expr_res[base.idx()] = Res::Namespace;
        match name.name.as_str() {
            "zero" => {
                if !args.is_empty() {
                    self.err(Diagnostic::error("E0061", format!("`{bname}.zero()` takes 0 arguments"), span, "unexpected arguments"));
                    for a in args {
                        self.expr(*a, None);
                    }
                }
                self.sema.builtin_calls.insert(e, BuiltinCall::Simd(SimdOp::Zero, ty));
                Some(ty)
            }
            "splat" => {
                if args.len() != 1 {
                    self.err(Diagnostic::error("E0061", format!("`{bname}.splat` takes 1 argument but {} were supplied", args.len()), span, format!("expected `{}`", self.tn(elem))));
                    for a in args {
                        self.expr(*a, None);
                    }
                } else {
                    self.coerce(args[0], elem);
                }
                self.sema.builtin_calls.insert(e, BuiltinCall::Simd(SimdOp::Splat, ty));
                Some(ty)
            }
            "load" => {
                let ptr_ty = self.sema.types.ptr(elem, false, false);
                if args.len() != 1 {
                    self.err(Diagnostic::error("E0061", format!("`{bname}.load` takes 1 argument but {} were supplied", args.len()), span, format!("expected `{}`", self.tn(ptr_ty))));
                    for a in args {
                        self.expr(*a, None);
                    }
                } else {
                    self.coerce(args[0], ptr_ty);
                }
                self.sema.builtin_calls.insert(e, BuiltinCall::Simd(SimdOp::Load, ty));
                Some(ty)
            }
            "load_slice" => {
                let slice_ty = self.sema.types.slice(elem, false);
                if args.len() != 2 {
                    self.err(Diagnostic::error(
                        "E0061",
                        format!("`{bname}.load_slice` takes 2 arguments (`{}`, `usize`) but {} were supplied", self.tn(slice_ty), args.len()),
                        span,
                        format!("expected slice and offset (reads {lanes} lanes)"),
                    ));
                    for a in args {
                        self.expr(*a, None);
                    }
                } else {
                    self.coerce(args[0], slice_ty);
                    self.coerce(args[1], TypePool::USIZE);
                }
                self.sema.builtin_calls.insert(e, BuiltinCall::Simd(SimdOp::LoadSlice, ty));
                Some(ty)
            }
            _ => {
                self.err(Diagnostic::error("E0599", format!("no associated function `{}` on `{bname}`", name.name), name.span, "unknown associated function"));
                for a in args {
                    self.expr(*a, None);
                }
                Some(TypePool::ERROR)
            }
        }
    }

    /// Instance methods on a SIMD vector value: `store`, `store_slice`, `min`, `max`, `abs`, `sqrt`, `sum`, `select`, `swizzle`, `shuffle`.
    pub(super) fn simd_method(&mut self, e: ExprId, target: TypeId, name: &Ident, args: &[ExprId]) -> Option<TypeId> {
        let (elem, lanes) = self.sema.types.simd_parts(target)?;
        let span = self.ast.expr(e).span;
        let tname = self.tn(target);
        match name.name.as_str() {
            "store" => {
                let ptr_ty = self.sema.types.ptr(elem, true, false);
                if args.len() != 1 {
                    self.err(Diagnostic::error("E0061", format!("`{tname}.store` takes 1 argument but {} were supplied", args.len()), span, format!("expected `{}`", self.tn(ptr_ty))));
                    for a in args {
                        self.expr(*a, None);
                    }
                } else {
                    self.coerce(args[0], ptr_ty);
                }
                self.sema.builtin_calls.insert(e, BuiltinCall::Simd(SimdOp::Store, target));
                Some(TypePool::VOID)
            }
            "store_slice" => {
                let slice_ty = self.sema.types.slice(elem, true);
                if args.len() != 2 {
                    self.err(Diagnostic::error(
                        "E0061",
                        format!("`{tname}.store_slice` takes 2 arguments (`{}`, `usize`) but {} were supplied", self.tn(slice_ty), args.len()),
                        span,
                        "expected mutable slice and offset",
                    ));
                    for a in args {
                        self.expr(*a, None);
                    }
                } else {
                    self.coerce(args[0], slice_ty);
                    self.coerce(args[1], TypePool::USIZE);
                }
                self.sema.builtin_calls.insert(e, BuiltinCall::Simd(SimdOp::StoreSlice, target));
                Some(TypePool::VOID)
            }
            "min" | "max" => {
                let op = if name.name == "min" { SimdOp::Min } else { SimdOp::Max };
                if args.len() != 1 {
                    self.err(Diagnostic::error("E0061", format!("`{tname}.{}` takes 1 argument but {} were supplied", name.name, args.len()), span, format!("expected `{tname}`")));
                    for a in args {
                        self.expr(*a, None);
                    }
                } else {
                    self.coerce(args[0], target);
                }
                self.sema.builtin_calls.insert(e, BuiltinCall::Simd(op, target));
                Some(target)
            }
            "abs" => {
                if !self.sema.types.is_float(elem) && !matches!(self.sema.types.get(elem), Type::Int(k) if k.signed()) {
                    self.err(Diagnostic::error("E0599", format!("`abs` is not available on unsigned vector `{tname}`"), name.span, "unsigned element type"));
                    return Some(TypePool::ERROR);
                }
                if !args.is_empty() {
                    self.err(Diagnostic::error("E0061", format!("`{tname}.abs()` takes 0 arguments"), span, "unexpected arguments"));
                    for a in args {
                        self.expr(*a, None);
                    }
                }
                self.sema.builtin_calls.insert(e, BuiltinCall::Simd(SimdOp::Abs, target));
                Some(target)
            }
            "sqrt" => {
                if !self.sema.types.is_float(elem) {
                    self.err(Diagnostic::error("E0599", format!("`sqrt` is only available on floating-point vectors, not `{tname}`"), name.span, "not a float vector"));
                    return Some(TypePool::ERROR);
                }
                if !args.is_empty() {
                    self.err(Diagnostic::error("E0061", format!("`{tname}.sqrt()` takes 0 arguments"), span, "unexpected arguments"));
                    for a in args {
                        self.expr(*a, None);
                    }
                }
                self.sema.builtin_calls.insert(e, BuiltinCall::Simd(SimdOp::Sqrt, target));
                Some(target)
            }
            "sum" => {
                if !args.is_empty() {
                    self.err(Diagnostic::error("E0061", format!("`{tname}.sum()` takes 0 arguments"), span, "unexpected arguments"));
                    for a in args {
                        self.expr(*a, None);
                    }
                }
                self.sema.builtin_calls.insert(e, BuiltinCall::Simd(SimdOp::Sum, target));
                Some(elem)
            }
            "select" => {
                let is_signed_int = matches!(self.sema.types.get(elem), Type::Int(k) if k.signed());
                if !is_signed_int {
                    self.err(Diagnostic::error(
                        "E0599",
                        format!("`select` must be called on a signed integer mask vector, not `{tname}`"),
                        name.span,
                        "expected mask vector (from a SIMD comparison)",
                    ));
                    for a in args {
                        self.expr(*a, None);
                    }
                    return Some(TypePool::ERROR);
                }
                if args.len() != 2 {
                    self.err(Diagnostic::error("E0061", format!("`{tname}.select` takes 2 arguments but {} were supplied", args.len()), span, "expected `(true_val, false_val)`"));
                    for a in args {
                        self.expr(*a, None);
                    }
                    return Some(TypePool::ERROR);
                }
                let t_ty = self.expr(args[0], None);
                self.coerce(args[1], t_ty);
                if self.sema.types.is_lenient(t_ty) {
                    return Some(t_ty);
                }
                let expected_mask = self.sema.types.simd_mask_type(t_ty);
                if expected_mask != Some(target) {
                    self.err(Diagnostic::error(
                        "E0308",
                        format!("mask `{tname}` cannot select values of type `{}`", self.tn(t_ty)),
                        self.ast.expr(args[0]).span,
                        "lane count and element width must match mask",
                    ));
                    return Some(TypePool::ERROR);
                }
                self.sema.builtin_calls.insert(e, BuiltinCall::Simd(SimdOp::Select, t_ty));
                Some(t_ty)
            }
            "swizzle" => {
                if args.len() != lanes as usize {
                    self.err(Diagnostic::error(
                        "E0061",
                        format!("`{tname}.swizzle` takes {lanes} constant lane indices but {} were supplied", args.len()),
                        span,
                        format!("expected {lanes} lane indices in `0..{lanes}`"),
                    ));
                    for a in args {
                        self.expr(*a, Some(TypePool::INT));
                    }
                    return Some(target);
                }
                let indices = self.check_simd_indices(args, lanes as i64);
                self.sema.simd_shuffles.insert(e, indices);
                self.sema.builtin_calls.insert(e, BuiltinCall::Simd(SimdOp::Swizzle, target));
                Some(target)
            }
            "shuffle" => {
                let want = lanes as usize + 1;
                if args.len() != want {
                    self.err(Diagnostic::error(
                        "E0061",
                        format!("`{tname}.shuffle` takes {want} arguments (`other` plus {lanes} lane indices) but {} were supplied", args.len()),
                        span,
                        format!("expected `({tname}, i0, ...)`"),
                    ));
                    for a in args {
                        self.expr(*a, None);
                    }
                    return Some(target);
                }
                self.coerce(args[0], target);
                let indices = self.check_simd_indices(&args[1..], (lanes as i64) * 2);
                self.sema.simd_shuffles.insert(e, indices);
                self.sema.builtin_calls.insert(e, BuiltinCall::Simd(SimdOp::Shuffle, target));
                Some(target)
            }
            _ => {
                self.err(Diagnostic::error("E0599", format!("no method named `{}` on `{tname}`", name.name), name.span, "unknown method"));
                for a in args {
                    self.expr(*a, None);
                }
                Some(TypePool::ERROR)
            }
        }
    }

    fn check_simd_indices(&mut self, args: &[ExprId], max_exclusive: i64) -> Vec<i32> {
        let mut out = Vec::with_capacity(args.len());
        for &a in args {
            let t = self.expr(a, Some(TypePool::INT));
            let sp = self.ast.expr(a).span;
            if !self.sema.types.is_integer(t) && !self.sema.types.is_lenient(t) {
                self.err(Diagnostic::error("E0308", "SIMD shuffle lane index must be an integer", sp, format!("found `{}`", self.tn(t))));
                out.push(0);
                continue;
            }
            match self.eval_const_int(a) {
                Some(v) if v >= 0 && v < max_exclusive => out.push(v as i32),
                Some(v) => {
                    self.err(Diagnostic::error(
                        "E0820",
                        format!("SIMD lane index `{v}` is out of bounds (must be in `0..{max_exclusive}`)"),
                        sp,
                        "lane index out of bounds",
                    ));
                    out.push(0);
                }
                None => {
                    self.err(Diagnostic::error("E0015", "SIMD shuffle lane index must be a compile-time integer constant", sp, "not a constant integer"));
                    out.push(0);
                }
            }
        }
        out
    }

    /// Type check binary operator when either operand is a SIMD vector.
    pub(super) fn simd_binary(&mut self, op: BinOp, lt: TypeId, rt: TypeId, lhs: ExprId, rhs: ExprId, span: Span) -> TypeId {
        if lt != rt {
            self.err(
                Diagnostic::error("E0369", format!("cannot apply `{}` to `{}` and `{}`", op.symbol(), self.tn(lt), self.tn(rt)), span, "SIMD operands must have the same vector type")
                    .with_label(self.ast.expr(lhs).span, format!("`{}`", self.tn(lt)))
                    .with_label(self.ast.expr(rhs).span, format!("`{}`", self.tn(rt))),
            );
            return TypePool::ERROR;
        }
        let (elem, _) = self.sema.types.simd_parts(lt).unwrap();
        if op.is_comparison() {
            return self.sema.types.simd_mask_type(lt).unwrap_or(TypePool::ERROR);
        }
        if (op.is_bitwise() || op == BinOp::Rem) && !self.sema.types.is_integer(elem) {
            self.err(Diagnostic::error(
                "E0369",
                format!("cannot apply `{}` to floating-point vector `{}`", op.symbol(), self.tn(lt)),
                span,
                "only supported on integer SIMD vectors",
            ));
            return TypePool::ERROR;
        }
        lt
    }
}
