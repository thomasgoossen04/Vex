//! Binder support for `@cpp_import`: namespace/type resolution, overload resolution,
//! default arguments, POD struct fields, `T.new(...)` / `obj.delete()`, methods, and `enum class`.

use super::{Binder, Item, RecvAdjust, Res};
use crate::ast::{ExprId, Ident};
use crate::cpp_import::{CppParam, CppParamKind};
use crate::cpp_shim::{CppShimItem, CppShimKind};
use crate::diagnostics::Diagnostic;
use crate::span::Span;
use crate::types::{Type, TypeId, TypePool};

impl<'a> Binder<'a> {
    pub(super) fn intern_cpp_shim(
        &mut self,
        kind: CppShimKind,
        params: Vec<(TypeId, CppParamKind)>,
        ret: (TypeId, CppParamKind),
    ) -> usize {
        if let Some(idx) = self
            .sema
            .cpp_shims
            .iter()
            .position(|s| s.kind == kind && s.params == params && s.ret == ret)
        {
            return idx;
        }
        let idx = self.sema.cpp_shims.len();
        self.sema.cpp_shims.push(CppShimItem {
            c_name: format!("vx_cpp_fn_{idx}"),
            kind,
            params,
            ret,
        });
        idx
    }

    /// Marks any `Type::CppRecord` reachable from `ty` as used so its typedef is emitted.
    pub(super) fn mark_cpp_type_used(&mut self, ty: TypeId) {
        match self.sema.types.get(ty).clone() {
            Type::CppRecord { header, record } => {
                self.sema.cpp_used_records.insert((header, record));
            }
            Type::Ptr { pointee, .. } => self.mark_cpp_type_used(pointee),
            _ => {}
        }
    }

    /// Resolves a multi-segment type path rooted at a C++ namespace (`alias.ns1.ns2.Type`).
    pub(super) fn resolve_cpp_type_path(&mut self, header: usize, start_ns: usize, rest: &[Ident]) -> TypeId {
        let mut ns = start_ns;
        for seg in &rest[..rest.len() - 1] {
            if let Some(&child) = self.sema.cpp_headers[header].namespaces[ns].children.get(&seg.name) {
                ns = child;
            } else {
                let hname = self.sema.cpp_headers[header].header.clone();
                self.err(Diagnostic::error(
                    "E0433",
                    format!("cannot find namespace `{}` in C++ header `{hname}`", seg.name),
                    seg.span,
                    "unknown C++ namespace",
                ));
                return TypePool::ERROR;
            }
        }
        let last = rest.last().unwrap();
        let ns_ref = &self.sema.cpp_headers[header].namespaces[ns];
        if let Some(&rec) = ns_ref.records.get(&last.name) {
            self.sema.cpp_used_records.insert((header, rec));
            return self.sema.types.intern(Type::CppRecord { header, record: rec });
        }
        if let Some(&ei) = ns_ref.enums.get(&last.name) {
            return self.sema.types.intern(Type::CppEnum { header, enum_idx: ei });
        }
        let scope = ns_ref.qualified.clone();
        if self.sema.cpp_headers[header].lookup_typedef(&scope, &last.name).is_some() {
            let mut types = std::mem::take(&mut self.sema.types);
            let t = self.sema.cpp_headers[header].resolve_type(header, &scope, &last.name, &mut types);
            self.sema.types = types;
            self.mark_cpp_type_used(t);
            return t;
        }
        let hname = self.sema.cpp_headers[header].header.clone();
        self.err(Diagnostic::error(
            "E0412",
            format!("cannot find type `{}` in C++ header `{hname}`", last.name),
            last.span,
            "not declared by the header",
        ));
        TypePool::ERROR
    }

    /// Resolves a namespace step `base.name` for `namespace_of` when `base` is a C++ namespace.
    pub(super) fn cpp_namespace_step(&self, header: usize, ns: usize, name: &str) -> Option<Item> {
        let ns_ref = &self.sema.cpp_headers[header].namespaces[ns];
        if let Some(&child) = ns_ref.children.get(name) {
            return Some(Item::CppNs { header, ns: child });
        }
        if let Some(&rec) = ns_ref.records.get(name) {
            return Some(Item::CppRecord { header, record: rec });
        }
        if let Some(&ei) = ns_ref.enums.get(name) {
            return Some(Item::CppEnum { header, enum_idx: ei });
        }
        None
    }

    /// Resolves a value access `ns.name` on a `CppNs`, `CppRecord`, or `CppEnum`.
    pub(super) fn cpp_ns_member(&mut self, e: ExprId, ns: Item, name: &Ident) -> TypeId {
        match ns {
            Item::CppNs { header, ns: ns_idx } => {
                if name.name.is_empty() {
                    return TypePool::ERROR;
                }
                let ns_ref = &self.sema.cpp_headers[header].namespaces[ns_idx];
                if let Some(&(ei, ref cq)) = ns_ref.enum_consts.get(&name.name) {
                    let cq = cq.clone();
                    let ty = self.sema.types.intern(Type::CppEnum { header, enum_idx: ei });
                    let idx = self.intern_cpp_shim(
                        CppShimKind::EnumConst { qualified_expr: cq },
                        Vec::new(),
                        (ty, CppParamKind::Direct),
                    );
                    self.sema.expr_res[e.idx()] = Res::CppValue(idx);
                    return ty;
                }
                if let Some(var) = ns_ref.vars.get(&name.name).cloned() {
                    let mut types = std::mem::take(&mut self.sema.types);
                    let (ty, rk) = self.sema.cpp_headers[header].resolve_return(header, &var.ns_scope, &var.qual_type, &mut types);
                    self.sema.types = types;
                    self.mark_cpp_type_used(ty);
                    let idx = self.intern_cpp_shim(
                        CppShimKind::GlobalRead { qualified_name: var.qualified_name },
                        Vec::new(),
                        (ty, rk),
                    );
                    self.sema.expr_res[e.idx()] = Res::CppValue(idx);
                    return ty;
                }
                if ns_ref.children.contains_key(&name.name)
                    || ns_ref.records.contains_key(&name.name)
                    || ns_ref.enums.contains_key(&name.name)
                {
                    self.sema.expr_res[e.idx()] = Res::Namespace;
                    return TypePool::ERROR;
                }
                let hname = self.sema.cpp_headers[header].header.clone();
                self.err(Diagnostic::error(
                    "E0425",
                    format!("cannot find `{}` in C++ header `{hname}`", name.name),
                    name.span,
                    "not declared by the header",
                ));
                TypePool::ERROR
            }
            Item::CppEnum { header, enum_idx } => {
                let en = &self.sema.cpp_headers[header].enums[enum_idx];
                if en.constants.iter().any(|c| c == &name.name) {
                    let expr = if en.scoped || !en.qualified_name.is_empty() {
                        format!("{}::{}", en.qualified_name, name.name)
                    } else if en.ns_scope.is_empty() {
                        name.name.clone()
                    } else {
                        format!("{}::{}", en.ns_scope, name.name)
                    };
                    let ty = self.sema.types.intern(Type::CppEnum { header, enum_idx });
                    let idx = self.intern_cpp_shim(
                        CppShimKind::EnumConst { qualified_expr: expr },
                        Vec::new(),
                        (ty, CppParamKind::Direct),
                    );
                    self.sema.expr_res[e.idx()] = Res::CppValue(idx);
                    return ty;
                }
                let ename = en.qualified_name.clone();
                self.err(Diagnostic::error(
                    "E0599",
                    format!("no variant `{}` on C++ enum `{ename}`", name.name),
                    name.span,
                    "unknown enum constant",
                ));
                TypePool::ERROR
            }
            Item::CppRecord { header, record } => {
                let rname = self.sema.cpp_headers[header].records[record].qualified_name.clone();
                self.err(Diagnostic::error(
                    "E0425",
                    format!("cannot access `{}` as a value on C++ class `{rname}`", name.name),
                    name.span,
                    "expected a static method or `.new(...)`",
                ));
                TypePool::ERROR
            }
            _ => TypePool::ERROR,
        }
    }

    /// Resolves a call `ns.name(args...)` where `ns` is a `CppNs` or `CppRecord`.
    pub(super) fn cpp_ns_call(&mut self, e: ExprId, callee: ExprId, ns: Item, name: &Ident, args: &[ExprId]) -> TypeId {
        let span = self.ast.expr(e).span;
        self.set(callee, TypePool::ERROR);
        match ns {
            Item::CppNs { header, ns: ns_idx } => {
                let funcs = self.sema.cpp_headers[header].namespaces[ns_idx].funcs.get(&name.name).cloned();
                let Some(overloads) = funcs else {
                    let hname = self.sema.cpp_headers[header].header.clone();
                    self.err(Diagnostic::error(
                        "E0425",
                        format!("cannot find function `{}` in C++ header `{hname}`", name.name),
                        name.span,
                        "not declared by the header",
                    ));
                    for a in args {
                        self.expr(*a, None);
                    }
                    return TypePool::ERROR;
                };
                let cands: Vec<OverloadCand> = overloads
                    .into_iter()
                    .map(|f| OverloadCand {
                        scope: f.ns_scope,
                        params: f.params,
                        ret: f.ret,
                        kind: CppShimKind::FreeFunc { qualified_name: f.qualified_name },
                    })
                    .collect();
                self.resolve_cpp_overload(e, header, &name.name, span, &cands, args, RecvAdjust::None)
            }
            Item::CppRecord { header, record } => {
                let rec = self.sema.cpp_headers[header].records[record].clone();
                self.sema.cpp_used_records.insert((header, record));
                if name.name == "new" {
                    if rec.is_abstract {
                        self.err(Diagnostic::error(
                            "E0599",
                            format!("cannot construct abstract C++ class `{}` with `.new(...)`", rec.qualified_name),
                            name.span,
                            "abstract class (has pure virtual methods)",
                        ));
                        for a in args {
                            self.expr(*a, None);
                        }
                        return TypePool::ERROR;
                    }
                    if rec.ctors.is_empty() {
                        self.err(Diagnostic::error(
                            "E0599",
                            format!("C++ class `{}` has no public constructor", rec.qualified_name),
                            name.span,
                            "no public constructor",
                        ));
                        for a in args {
                            self.expr(*a, None);
                        }
                        return TypePool::ERROR;
                    }
                    let rec_ty = self.sema.types.intern(Type::CppRecord { header, record });
                    let ret_ptr = self.sema.types.ptr(rec_ty, true, false);
                    let cands: Vec<OverloadCand> = rec
                        .ctors
                        .into_iter()
                        .map(|c| OverloadCand {
                            scope: rec.ns_scope.clone(),
                            params: c.params,
                            ret: String::new(),
                            kind: CppShimKind::Ctor { header, record, record_qname: rec.qualified_name.clone() },
                        })
                        .collect();
                    return self.resolve_cpp_overload_with_ret(e, header, &format!("{}.new", rec.name), span, &cands, args, RecvAdjust::None, Some((ret_ptr, CppParamKind::Direct)));
                }
                let static_methods: Vec<_> = rec
                    .methods
                    .get(&name.name)
                    .map(|ms| ms.iter().filter(|m| m.is_static).cloned().collect())
                    .unwrap_or_default();
                if static_methods.is_empty() {
                    self.err(Diagnostic::error(
                        "E0599",
                        format!("no static method `{}` on C++ class `{}`", name.name, rec.qualified_name),
                        name.span,
                        "unknown static method",
                    ));
                    for a in args {
                        self.expr(*a, None);
                    }
                    return TypePool::ERROR;
                }
                let cands: Vec<OverloadCand> = static_methods
                    .into_iter()
                    .map(|m| OverloadCand {
                        scope: rec.ns_scope.clone(),
                        params: m.params,
                        ret: m.ret,
                        kind: CppShimKind::StaticMethod { record_qname: rec.qualified_name.clone(), method: m.name },
                    })
                    .collect();
                self.resolve_cpp_overload(e, header, &format!("{}.{}", rec.name, name.name), span, &cands, args, RecvAdjust::None)
            }
            _ => {
                for a in args {
                    self.expr(*a, None);
                }
                TypePool::ERROR
            }
        }
    }

    /// Resolves an instance method call `obj.method(args...)` or `obj.delete()` on a C++ record.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn cpp_method_call(
        &mut self,
        e: ExprId,
        base: ExprId,
        bt: TypeId,
        header: usize,
        record: usize,
        name: &Ident,
        args: &[ExprId],
    ) -> TypeId {
        let span = self.ast.expr(e).span;
        let rec = self.sema.cpp_headers[header].records[record].clone();
        self.sema.cpp_used_records.insert((header, record));
        let ptr_info = self.sema.types.pointee(bt);

        if name.name == "delete" {
            if !args.is_empty() {
                self.err(Diagnostic::error("E0061", "`.delete()` takes no arguments", span, "expected 0 arguments"));
                for a in args {
                    self.expr(*a, None);
                }
                return TypePool::VOID;
            }
            if !rec.has_public_dtor {
                self.err(Diagnostic::error(
                    "E0599",
                    format!("C++ class `{}` does not have a public destructor", rec.qualified_name),
                    name.span,
                    "destructor is private or deleted",
                ));
                return TypePool::VOID;
            }
            match ptr_info {
                Some((_, true, _)) => {}
                Some((_, false, _)) => {
                    self.err(Diagnostic::error(
                        "E0596",
                        format!("cannot call `.delete()` on an immutable pointer `{}`", self.tn(bt)),
                        self.ast.expr(base).span,
                        "requires a `mut` pointer",
                    ));
                }
                None => {
                    self.err(Diagnostic::error(
                        "E0599",
                        format!("`.delete()` can only be called on a pointer to `{}`, not a value", rec.qualified_name),
                        name.span,
                        "expected pointer receiver",
                    ));
                    return TypePool::VOID;
                }
            }
            let idx = self.intern_cpp_shim(
                CppShimKind::Dtor { header, record, record_qname: rec.qualified_name },
                Vec::new(),
                (TypePool::VOID, CppParamKind::Direct),
            );
            self.sema.cpp_calls.insert(e, (idx, RecvAdjust::None));
            return TypePool::VOID;
        }

        let inst_methods: Vec<_> = rec
            .methods
            .get(&name.name)
            .map(|ms| ms.iter().filter(|m| !m.is_static).cloned().collect())
            .unwrap_or_default();
        if inst_methods.is_empty() {
            self.err(Diagnostic::error(
                "E0599",
                format!("no method named `{}` found for C++ class `{}`", name.name, rec.qualified_name),
                name.span,
                "unknown method",
            ));
            for a in args {
                self.expr(*a, None);
            }
            return TypePool::ERROR;
        }

        // If receiver is an immutable pointer, prefer const overloads; if none are const, report E0596.
        let recv_is_const_ptr = matches!(ptr_info, Some((_, false, _)));
        let filtered: Vec<_> = if recv_is_const_ptr {
            let const_only: Vec<_> = inst_methods.iter().filter(|m| m.is_const).cloned().collect();
            if const_only.is_empty() {
                self.err(Diagnostic::error(
                    "E0596",
                    format!("cannot call non-const C++ method `{}` on immutable pointer `{}`", name.name, self.tn(bt)),
                    name.span,
                    "method requires a mutable receiver",
                ));
                inst_methods
            } else {
                const_only
            }
        } else {
            inst_methods
        };

        let all_const = filtered.iter().all(|m| m.is_const);
        let adjust = match ptr_info {
            Some(_) => RecvAdjust::None,
            None if all_const => RecvAdjust::AddrOf,
            None => RecvAdjust::AddrOfMut,
        };

        let cands: Vec<OverloadCand> = filtered
            .into_iter()
            .map(|m| OverloadCand {
                scope: rec.ns_scope.clone(),
                params: m.params,
                ret: m.ret,
                kind: CppShimKind::Method {
                    header,
                    record,
                    record_qname: rec.qualified_name.clone(),
                    method: m.name,
                    is_const: m.is_const,
                },
            })
            .collect();
        self.resolve_cpp_overload(e, header, &format!("{}.{}", rec.name, name.name), span, &cands, args, adjust)
    }

    #[allow(clippy::too_many_arguments)]
    fn resolve_cpp_overload(
        &mut self,
        e: ExprId,
        header: usize,
        label: &str,
        span: Span,
        cands: &[OverloadCand],
        args: &[ExprId],
        adjust: RecvAdjust,
    ) -> TypeId {
        self.resolve_cpp_overload_with_ret(e, header, label, span, cands, args, adjust, None)
    }

    #[allow(clippy::too_many_arguments)]
    fn resolve_cpp_overload_with_ret(
        &mut self,
        e: ExprId,
        header: usize,
        label: &str,
        span: Span,
        cands: &[OverloadCand],
        args: &[ExprId],
        adjust: RecvAdjust,
        fixed_ret: Option<(TypeId, CppParamKind)>,
    ) -> TypeId {
        let arity_matches: Vec<usize> = cands
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                let min_args = c.params.iter().take_while(|p| !p.has_default).count();
                args.len() >= min_args && args.len() <= c.params.len()
            })
            .map(|(i, _)| i)
            .collect();

        if arity_matches.is_empty() {
            let expected = if cands.len() == 1 {
                let min_a = cands[0].params.iter().take_while(|p| !p.has_default).count();
                let max_a = cands[0].params.len();
                if min_a == max_a { format!("{max_a}") } else { format!("{min_a}..={max_a}") }
            } else {
                "a matching overload".to_string()
            };
            self.err(Diagnostic::error(
                "E0061",
                format!("`{label}` takes {expected} argument(s), but {} were supplied", args.len()),
                span,
                "wrong number of arguments",
            ));
            for a in args {
                self.expr(*a, None);
            }
            return TypePool::ERROR;
        }

        // Resolve parameter types for every arity-matching candidate.
        let mut resolved_cands: Vec<(usize, Vec<(TypeId, CppParamKind)>)> = Vec::new();
        for &ci in &arity_matches {
            let c = &cands[ci];
            let mut types = std::mem::take(&mut self.sema.types);
            let mut ps = Vec::with_capacity(args.len());
            for p in &c.params[..args.len()] {
                ps.push(self.sema.cpp_headers[header].resolve_param(header, &c.scope, &p.qual_type, &mut types));
            }
            self.sema.types = types;
            resolved_cands.push((ci, ps));
        }

        let chosen_idx = if resolved_cands.len() == 1 {
            0
        } else {
            // Multiple overloads match by arity: type-check args and pick the best-scoring overload.
            let arg_tys: Vec<TypeId> = args.iter().map(|&a| self.expr(a, None)).collect();
            let mut best: Option<(i32, usize)> = None;
            let mut ambiguous = false;
            for (ri, (_, ps)) in resolved_cands.iter().enumerate() {
                let mut score = 0i32;
                let mut ok = true;
                for (idx, (&at, (pt, _))) in arg_tys.iter().zip(ps.iter()).enumerate() {
                    if at == *pt {
                        score += 3;
                    } else if self.compat(at, *pt).is_ok() || self.is_str_lit_for_cstr(args[idx], *pt) {
                        score += 1;
                    } else {
                        ok = false;
                        break;
                    }
                }
                if ok {
                    match best {
                        None => best = Some((score, ri)),
                        Some((bs, _)) if score > bs => {
                            best = Some((score, ri));
                            ambiguous = false;
                        }
                        Some((bs, _)) if score == bs => ambiguous = true,
                        _ => {}
                    }
                }
            }
            match best {
                Some((_, ri)) if !ambiguous => ri,
                Some(_) => {
                    self.err(Diagnostic::error(
                        "E0308",
                        format!("ambiguous call to overloaded C++ function `{label}`"),
                        span,
                        "multiple overloads match",
                    ));
                    return TypePool::ERROR;
                }
                None => {
                    self.err(Diagnostic::error(
                        "E0308",
                        format!("no matching C++ overload for `{label}` with these argument types"),
                        span,
                        "no matching overload",
                    ));
                    return TypePool::ERROR;
                }
            }
        };

        let (ci, params) = resolved_cands.swap_remove(chosen_idx);
        let cand = &cands[ci];
        // Coerce each argument against the chosen overload's parameter types.
        for (&a, &(pt, _)) in args.iter().zip(params.iter()) {
            self.coerce(a, pt);
            self.mark_cpp_type_used(pt);
        }
        let (ret_ty, ret_kind) = match fixed_ret {
            Some(r) => r,
            None => {
                let mut types = std::mem::take(&mut self.sema.types);
                let r = self.sema.cpp_headers[header].resolve_return(header, &cand.scope, &cand.ret, &mut types);
                self.sema.types = types;
                r
            }
        };
        self.mark_cpp_type_used(ret_ty);
        let shim_idx = self.intern_cpp_shim(cand.kind.clone(), params, (ret_ty, ret_kind));
        self.sema.cpp_calls.insert(e, (shim_idx, adjust));
        ret_ty
    }

    fn is_str_lit_for_cstr(&self, arg: ExprId, target: TypeId) -> bool {
        matches!(self.ast.expr(arg).kind, crate::ast::ExprKind::Str(_))
            && matches!(self.sema.types.pointee(target), Some((p, _, _)) if matches!(self.sema.types.get(p), Type::CChar))
    }
}

struct OverloadCand {
    scope: String,
    params: Vec<CppParam>,
    ret: String,
    kind: CppShimKind,
}
