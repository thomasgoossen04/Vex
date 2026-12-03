//! Lowers one module's declarations and function bodies into the `ModuleIR` text that module kind
//! emitters read (`std.emit`, protocol version 4: build defines, types, typed expressions, statements,
//! structs, enums, functions with bodies and globals with initializers, plus attributes and doc comments).
//! Generic definitions and instances, tests and compiler-made decls are left out; structs come in
//! `Sema::struct_order` (by-value dependency) order.

use crate::ast::{AstPool, DeclKind, ExprId, ExprKind, ForKind, IfCond, LayoutKind, ModuleId, PatKind, StmtId, StmtKind, UnOp};
use crate::binder::{BoundAttr, BoundPat, RecvAdjust, Res, Sema};
use crate::module_kinds::{PROTOCOL_VERSION, put_str};
use crate::span::{SourceMap, Span};
use crate::types::{IntKind, Type, TypeId};
use std::collections::HashMap;
use std::fmt::Write;

struct IrBuilder<'a> {
    ast: &'a AstPool,
    sema: &'a Sema,
    module: ModuleId,
    /// Struct / enum decl -> index into the IR's own struct / enum table.
    local: HashMap<crate::ast::DeclId, usize>,
    types: Vec<String>,
    type_ids: HashMap<TypeId, u32>,
    exprs: Vec<String>,
    stmts: Vec<String>,
}

/// The IR of module `m` (of kind `kind`), ready to be piped into the kind's emitter.
pub fn module_ir(ast: &AstPool, sema: &Sema, sources: &SourceMap, m: ModuleId, kind: &str, defines: &[(String, String)]) -> String {
    let module = ast.module(m);
    let file = module.path.first().map(|i| i.span.file_id).unwrap_or_default();
    let mut b = IrBuilder {
        ast,
        sema,
        module: m,
        local: HashMap::new(),
        types: Vec::new(),
        type_ids: HashMap::new(),
        exprs: Vec::new(),
        stmts: Vec::new(),
    };

    let structs: Vec<_> = sema
        .struct_order
        .iter()
        .copied()
        .filter(|d| sema.structs.get(d).is_some_and(|s| s.module == m && !s.generic && !sema.inst_of.contains_key(d) && !sema.synthetic_decls.contains(d)))
        .collect();
    let mut enums: Vec<_> = sema
        .enums
        .iter()
        .filter(|(d, e)| e.module == m && !e.generic && !sema.inst_of.contains_key(d) && !sema.synthetic_decls.contains(d))
        .map(|(d, _)| *d)
        .collect();
    enums.sort();
    for (i, d) in structs.iter().enumerate() {
        b.local.insert(*d, i);
    }
    for (i, d) in enums.iter().enumerate() {
        b.local.insert(*d, i);
    }

    let mut body = String::new();
    for d in &structs {
        let s = &sema.structs[d];
        let _ = write!(body, "struct ");
        put_str(&mut body, &s.name);
        put_str(&mut body, &s.c_name);
        let _ = write!(body, "{} ", u8::from(s.is_pub));
        b.span(&mut body, ast.decl(*d).name().map(|n| n.span).unwrap_or_default());
        put_str(&mut body, ast.decl(*d).doc.as_deref().unwrap_or(""));
        let _ = writeln!(body, "{}", s.fields.len());
        for (fi, f) in s.fields.iter().enumerate() {
            let t = b.ty(f.ty);
            let _ = write!(body, "field ");
            put_str(&mut body, &f.name);
            let _ = writeln!(body, "{t} {}", u8::from(f.is_pub));
            b.attrs(&mut body, sema.field_attrs.get(&(*d, fi)));
        }
        let extra: &[&str] = if s.auto_pad { &["auto_pad"] } else { &[] };
        b.attrs_with_extra(&mut body, sema.decl_attrs.get(d), extra);
    }
    for d in &enums {
        let e = &sema.enums[d];
        let _ = write!(body, "enum ");
        put_str(&mut body, &e.name);
        put_str(&mut body, &e.c_name);
        let _ = write!(body, "{} {} ", u8::from(e.is_pub), u8::from(e.is_tagged));
        b.span(&mut body, ast.decl(*d).name().map(|n| n.span).unwrap_or_default());
        put_str(&mut body, ast.decl(*d).doc.as_deref().unwrap_or(""));
        let _ = writeln!(body, "{}", e.variants.len());
        for v in &e.variants {
            let _ = write!(body, "variant ");
            put_str(&mut body, &v.name);
            put_str(&mut body, &v.c_tag);
            let _ = writeln!(body, "{}", v.discr);
        }
        b.attrs(&mut body, sema.decl_attrs.get(d));
    }
    for f in &sema.funcs {
        let Some(d) = f.decl else { continue };
        if f.module != Some(m) || f.generic || f.inst.is_some() || sema.synthetic_decls.contains(&d) {
            continue;
        }
        let DeclKind::Func { body: fn_body, .. } = ast.decl(d).kind else {
            continue;
        };
        let ret = b.ty(f.ret);
        let params: Vec<(String, u32, bool)> = f.params.iter().map(|p| (p.name.clone(), b.ty(p.ty), p.mutable)).collect();
        let body_idx = b.lower_stmt(fn_body) as i64;
        let _ = write!(body, "func ");
        put_str(&mut body, &f.name);
        put_str(&mut body, &f.c_name);
        let _ = write!(body, "{} {} ", u8::from(f.is_pub), u8::from(f.self_kind.is_some()));
        b.span(&mut body, ast.decl(d).name().map(|n| n.span).unwrap_or_default());
        put_str(&mut body, ast.decl(d).doc.as_deref().unwrap_or(""));
        let _ = writeln!(body, "{ret} {} {body_idx}", params.len());
        for (name, t, mutable) in params {
            let _ = write!(body, "param ");
            put_str(&mut body, &name);
            let _ = writeln!(body, "{t} {}", u8::from(mutable));
        }
        b.attrs(&mut body, sema.decl_attrs.get(&d));
    }
    for g in &sema.globals {
        if g.module != m {
            continue;
        }
        let t = b.ty(g.ty);
        let init_idx = match &ast.decl(g.decl).kind {
            DeclKind::Global { init: Some(e), .. } => b.lower_expr(*e) as i64,
            _ => -1,
        };
        let _ = write!(body, "global ");
        put_str(&mut body, &g.name);
        put_str(&mut body, &g.c_name);
        let _ = write!(body, "{} {} {t} {init_idx} ", u8::from(g.is_pub), u8::from(g.mutable));
        b.span(&mut body, g.span);
        put_str(&mut body, ast.decl(g.decl).doc.as_deref().unwrap_or(""));
        let _ = writeln!(body);
        b.attrs(&mut body, sema.decl_attrs.get(&g.decl));
    }

    let mut out = format!("vexir {PROTOCOL_VERSION}\nmodule ");
    put_str(&mut out, &module.dotted());
    put_str(&mut out, kind);
    put_str(&mut out, &module.c_prefix());
    put_str(&mut out, &sources.get(file).name);
    out.push('\n');
    for (k, v) in defines {
        out.push_str("define ");
        put_str(&mut out, k);
        put_str(&mut out, v);
        out.push('\n');
    }
    for t in &b.types {
        let _ = writeln!(out, "type {t}");
    }
    for e in &b.exprs {
        let _ = writeln!(out, "expr {e}");
    }
    for s in &b.stmts {
        let _ = writeln!(out, "stmt {s}");
    }
    out.push_str(&body);
    out.push_str("end\n");
    out
}

impl IrBuilder<'_> {
    fn span(&self, out: &mut String, s: Span) {
        let _ = write!(out, "{} {} {} ", s.file_id.0, s.start, s.end);
    }

    fn push_expr(&mut self, line: String) -> u32 {
        let id = self.exprs.len() as u32;
        self.exprs.push(line);
        id
    }

    fn push_stmt(&mut self, line: String) -> u32 {
        let id = self.stmts.len() as u32;
        self.stmts.push(line);
        id
    }

    fn lower_expr(&mut self, id: ExprId) -> u32 {
        let expr = self.ast.expr(id);
        let span = expr.span;
        let ty = self.sema.expr_ty.get(id.idx()).copied().map(|t| self.ty(t)).unwrap_or(0);
        let mut line = String::new();
        let _ = write!(line, "{ty} ");
        self.span(&mut line, span);

        // Check resolved references first (handles both `Ident` and `mod.item` / `Enum.Variant`).
        if let Some(res) = self.sema.expr_res.get(id.idx()) {
            match res {
                Res::Local(l) => {
                    line.push_str("local ");
                    put_str(&mut line, &self.sema.locals[l.0 as usize].name);
                    return self.push_expr(line);
                }
                Res::Global(g) => {
                    let info = &self.sema.globals[g.0 as usize];
                    // Another module's constant is not in this IR: inline its initializer.
                    if info.module != self.module
                        && !info.mutable
                        && let DeclKind::Global { init: Some(init), .. } = self.ast.decl(info.decl).kind
                    {
                        return self.lower_expr(init);
                    }
                    line.push_str("global ");
                    put_str(&mut line, &info.name);
                    put_str(&mut line, &info.c_name);
                    return self.push_expr(line);
                }
                Res::Func(f) => {
                    let info = self.sema.func(*f);
                    let owner = info.module.map(|m| self.ast.module(m).dotted()).unwrap_or_default();
                    let is_local = info.module == Some(self.module);
                    let (name, c_name) = (info.name.clone(), info.c_name.clone());
                    let type_args = info.inst.as_ref().map(|(_, args)| args.clone()).unwrap_or_default();
                    let type_args: Vec<u32> = type_args.into_iter().map(|t| self.ty(t)).collect();
                    line.push_str("func ");
                    put_str(&mut line, &name);
                    put_str(&mut line, &c_name);
                    put_str(&mut line, &owner);
                    let _ = write!(line, "{} {}", u8::from(is_local), type_args.len());
                    for t in type_args {
                        let _ = write!(line, " {t}");
                    }
                    return self.push_expr(line);
                }
                Res::EnumVariant(ed, vi) => {
                    let e = &self.sema.enums[ed];
                    let v = &e.variants[*vi];
                    line.push_str("enum_var ");
                    put_str(&mut line, &e.c_name);
                    put_str(&mut line, &v.name);
                    let _ = write!(line, "{}", v.discr);
                    return self.push_expr(line);
                }
                _ => {}
            }
        }

        match &expr.kind {
            ExprKind::Int(v) => {
                let _ = write!(line, "int {v}");
            }
            ExprKind::Float(v) => {
                line.push_str("float ");
                put_str(&mut line, &format!("{v:?}"));
            }
            ExprKind::Bool(v) => {
                let _ = write!(line, "bool {}", u8::from(*v));
            }
            ExprKind::Char(c) => {
                let _ = write!(line, "char {c}");
            }
            ExprKind::Str(bytes) => {
                line.push_str("str ");
                put_str(&mut line, &String::from_utf8_lossy(bytes));
            }
            ExprKind::Null => {
                line.push_str("null");
            }
            ExprKind::Unary { op, operand } => {
                let op_str = match op {
                    UnOp::Neg => "-",
                    UnOp::Not => "!",
                    UnOp::BitNot => "~",
                    UnOp::Deref => "*",
                };
                let o = self.lower_expr(*operand);
                line.push_str("unary ");
                put_str(&mut line, op_str);
                let _ = write!(line, "{o}");
            }
            ExprKind::AddrOf { mutable, operand } => {
                let o = self.lower_expr(*operand);
                let _ = write!(line, "addrof {} {o}", u8::from(*mutable));
            }
            ExprKind::Binary { op, lhs, rhs } => {
                let l = self.lower_expr(*lhs);
                let r = self.lower_expr(*rhs);
                line.push_str("binary ");
                put_str(&mut line, op.symbol());
                let _ = write!(line, "{l} {r}");
            }
            ExprKind::Assign { op, target, value } => {
                let l = self.lower_expr(*target);
                let r = self.lower_expr(*value);
                let op_str = op.map(|o| o.symbol()).unwrap_or("");
                line.push_str("assign ");
                put_str(&mut line, op_str);
                let _ = write!(line, "{l} {r}");
            }
            ExprKind::Cast { expr: inner, .. } => {
                let o = self.lower_expr(*inner);
                let _ = write!(line, "cast {o}");
            }
            ExprKind::Field { base, name } => {
                let b_ty = self.sema.expr_ty.get(base.idx()).copied();
                let is_ptr = b_ty.is_some_and(|t| matches!(self.sema.types.get(t), Type::Ptr { .. }));
                let b_id = self.lower_expr(*base);
                let _ = write!(line, "field {b_id} ");
                put_str(&mut line, &name.name);
                let _ = write!(line, "{}", u8::from(is_ptr));
            }
            ExprKind::Index { base, index } => {
                let b_id = self.lower_expr(*base);
                let i_id = self.lower_expr(*index);
                let _ = write!(line, "index {b_id} {i_id}");
            }
            ExprKind::Slice { base, start, end } => {
                let b_id = self.lower_expr(*base);
                let s_id = self.lower_expr(*start);
                let e_id = self.lower_expr(*end);
                let _ = write!(line, "slice {b_id} {s_id} {e_id}");
            }
            ExprKind::Call { callee, args, .. } => {
                if let Some(mc) = self.sema.method_calls.get(&id).copied() {
                    let info = self.sema.func(mc.func);
                    let mname = info.name.clone();
                    let mcname = info.c_name.clone();
                    let mowner = info.module.map(|m| self.ast.module(m).dotted()).unwrap_or_default();
                    let adj: u8 = match mc.adjust {
                        RecvAdjust::None => 0,
                        RecvAdjust::AddrOf => 1,
                        RecvAdjust::AddrOfMut => 2,
                        RecvAdjust::Deref => 3,
                    };
                    // Receiver is the `base` of `ExprKind::Field` callee.
                    let recv_expr = match &self.ast.expr(*callee).kind {
                        ExprKind::Field { base, .. } => self.lower_expr(*base),
                        _ => self.lower_expr(*callee),
                    };
                    let lowered_args: Vec<u32> = args.iter().map(|a| self.lower_expr(*a)).collect();
                    let _ = write!(line, "call {recv_expr} ");
                    put_str(&mut line, &mname);
                    put_str(&mut line, &mcname);
                    put_str(&mut line, &mowner);
                    let _ = write!(line, "{adj} {}", lowered_args.len());
                    for a in lowered_args {
                        let _ = write!(line, " {a}");
                    }
                } else {
                    let c_id = self.lower_expr(*callee);
                    let lowered_args: Vec<u32> = args.iter().map(|a| self.lower_expr(*a)).collect();
                    let _ = write!(line, "call {c_id} ");
                    put_str(&mut line, "");
                    put_str(&mut line, "");
                    put_str(&mut line, "");
                    let _ = write!(line, "0 {}", lowered_args.len());
                    for a in lowered_args {
                        let _ = write!(line, " {a}");
                    }
                }
            }
            ExprKind::StructLit { fields, .. } => {
                let lowered: Vec<(String, u32)> = fields.iter().map(|(n, e)| (n.name.clone(), self.lower_expr(*e))).collect();
                let _ = write!(line, "struct_lit {}", lowered.len());
                for (fname, fe) in lowered {
                    line.push(' ');
                    put_str(&mut line, &fname);
                    let _ = write!(line, "{fe}");
                }
            }
            ExprKind::ArrayLit(elems) => {
                let lowered: Vec<u32> = elems.iter().map(|e| self.lower_expr(*e)).collect();
                let _ = write!(line, "array_lit {}", lowered.len());
                for e in lowered {
                    let _ = write!(line, " {e}");
                }
            }
            ExprKind::TypeLayout { ty: te, kind } => {
                let target_ty = self.sema.type_expr_ty.get(te).copied().map(|t| self.ty(t)).unwrap_or(0);
                let kw = match kind {
                    LayoutKind::Size => "sizeof",
                    LayoutKind::Align => "alignof",
                };
                let _ = write!(line, "{kw} {target_ty}");
            }
            _ => {
                line.push_str("other ");
                put_str(&mut line, "expr");
            }
        }
        self.push_expr(line)
    }

    fn lower_stmt(&mut self, id: StmtId) -> u32 {
        let stmt = self.ast.stmt(id);
        let span = stmt.span;
        let mut line = String::new();
        self.span(&mut line, span);

        match &stmt.kind {
            StmtKind::Block(stmts) => {
                let ids: Vec<u32> = stmts.iter().map(|s| self.lower_stmt(*s)).collect();
                let _ = write!(line, "block {}", ids.len());
                for s in ids {
                    let _ = write!(line, " {s}");
                }
            }
            StmtKind::Var { binding, init } => {
                let var_ty = self
                    .sema
                    .stmt_local
                    .get(&id)
                    .map(|l| self.sema.locals[l.0 as usize].ty)
                    .or_else(|| self.sema.type_expr_ty.get(&binding.ty).copied())
                    .map(|t| self.ty(t))
                    .unwrap_or(0);
                let init_id = init.map(|e| self.lower_expr(e) as i64).unwrap_or(-1);
                line.push_str("var ");
                put_str(&mut line, &binding.name.name);
                let _ = write!(line, "{var_ty} {} {init_id}", u8::from(binding.mutable));
            }
            StmtKind::Expr(e) => {
                let e_id = self.lower_expr(*e);
                let _ = write!(line, "expr {e_id}");
            }
            StmtKind::Discard(e) => {
                let e_id = self.lower_expr(*e);
                let _ = write!(line, "discard {e_id}");
            }
            StmtKind::Return(e) => {
                let e_id = e.map(|x| self.lower_expr(x) as i64).unwrap_or(-1);
                let _ = write!(line, "return {e_id}");
            }
            StmtKind::If { cond, then, els } => {
                match cond {
                    IfCond::Expr(c) => {
                        let c_id = self.lower_expr(*c);
                        let t_id = self.lower_stmt(*then);
                        let e_id = els.map(|s| self.lower_stmt(s) as i64).unwrap_or(-1);
                        let _ = write!(line, "if {c_id} {t_id} {e_id}");
                    }
                    IfCond::Unwrap { .. } => {
                        line.push_str("other ");
                        put_str(&mut line, "if_unwrap");
                    }
                }
            }
            StmtKind::While { cond, body } => {
                let c_id = self.lower_expr(*cond);
                let b_id = self.lower_stmt(*body);
                let _ = write!(line, "while {c_id} {b_id}");
            }
            StmtKind::For { kind, body } => match kind {
                ForKind::Range { var, start, end } => {
                    let var_ty = self
                        .sema
                        .for_locals
                        .get(&id)
                        .map(|fl| self.sema.locals[fl.var.0 as usize].ty)
                        .or_else(|| self.sema.expr_ty.get(start.idx()).copied())
                        .map(|t| self.ty(t))
                        .unwrap_or(0);
                    let s_id = self.lower_expr(*start);
                    let e_id = self.lower_expr(*end);
                    let b_id = self.lower_stmt(*body);
                    line.push_str("for_range ");
                    put_str(&mut line, &var.name);
                    let _ = write!(line, "{var_ty} {s_id} {e_id} {b_id}");
                }
                ForKind::CStyle { init, cond, step } => {
                    let i_id = init.map(|s| self.lower_stmt(s) as i64).unwrap_or(-1);
                    let c_id = cond.map(|e| self.lower_expr(e) as i64).unwrap_or(-1);
                    let st_id = step.map(|e| self.lower_expr(e) as i64).unwrap_or(-1);
                    let b_id = self.lower_stmt(*body);
                    let _ = write!(line, "for_c {i_id} {c_id} {st_id} {b_id}");
                }
                ForKind::Iter { .. } => {
                    line.push_str("other ");
                    put_str(&mut line, "for_iter");
                }
            },
            StmtKind::Break => {
                line.push_str("break");
            }
            StmtKind::Continue => {
                line.push_str("continue");
            }
            StmtKind::Defer(body) => {
                let b_id = self.lower_stmt(*body);
                let _ = write!(line, "defer {b_id}");
            }
            StmtKind::ErrDefer(body) => {
                let b_id = self.lower_stmt(*body);
                let _ = write!(line, "errdefer {b_id}");
            }
            StmtKind::With { target, op, value } => {
                let t_id = self.lower_expr(*target);
                let v_id = self.lower_expr(*value);
                let sym = op.map(|o| o.symbol()).unwrap_or("");
                let _ = write!(line, "with {t_id} ");
                put_str(&mut line, &format!("{sym}="));
                let _ = write!(line, " {v_id}");
            }
            StmtKind::Match { scrutinee, arms } => {
                let sc_id = self.lower_expr(*scrutinee);
                let bound = self.sema.match_arms.get(&id).cloned();
                let mut lowered_arms: Vec<(u8, i64, u32)> = Vec::new();
                for (i, arm) in arms.iter().enumerate() {
                    let b_id = self.lower_stmt(arm.body);
                    let pat = bound.as_ref().and_then(|v| v.get(i));
                    match pat {
                        Some(BoundPat::Wildcard) => lowered_arms.push((0, 0, b_id)),
                        Some(BoundPat::Variant { enum_decl, variant_idx, .. }) => {
                            let discr = self.sema.enums[enum_decl].variants[*variant_idx].discr;
                            lowered_arms.push((1, discr, b_id));
                        }
                        Some(BoundPat::Expr(e)) => {
                            let e_id = self.lower_expr(*e) as i64;
                            lowered_arms.push((2, e_id, b_id));
                        }
                        None => match &arm.pat {
                            PatKind::Wildcard => lowered_arms.push((0, 0, b_id)),
                            PatKind::Expr(e) => {
                                let e_id = self.lower_expr(*e) as i64;
                                lowered_arms.push((2, e_id, b_id));
                            }
                            PatKind::Variant { .. } => lowered_arms.push((0, 0, b_id)),
                        },
                    }
                }
                let _ = write!(line, "match {sc_id} {}", lowered_arms.len());
                for (pk, pv, b_id) in lowered_arms {
                    let _ = write!(line, " {pk} {pv} {b_id}");
                }
            }
            _ => {
                line.push_str("other ");
                put_str(&mut line, "stmt");
            }
        }
        self.push_stmt(line)
    }

    /// Index of `t` in the type table, adding it (and the types it refers to) on first use.
    fn ty(&mut self, t: TypeId) -> u32 {
        if let Some(i) = self.type_ids.get(&t) {
            return *i;
        }
        let name = self.sema.type_name(t);
        let mut line = String::new();
        match self.sema.types.get(t).clone() {
            Type::Void => prim(&mut line, "void"),
            Type::Bool => prim(&mut line, "bool"),
            Type::CChar => prim(&mut line, "char"),
            Type::F32 => prim(&mut line, "f32"),
            Type::F64 => prim(&mut line, "f64"),
            Type::Int(k) => prim(
                &mut line,
                match k {
                    IntKind::I32 => "i32",
                    IntKind::U32 => "u32",
                    k => k.vex_name(),
                },
            ),
            Type::String => line.push_str("string"),
            Type::Ptr { pointee, mutable, nullable } => {
                let e = self.ty(pointee);
                let _ = write!(line, "ptr {} {} {e} ", u8::from(mutable), u8::from(nullable));
                put_str(&mut line, &name);
            }
            Type::Slice { elem, mutable } => {
                let e = self.ty(elem);
                let _ = write!(line, "slice {} {e} ", u8::from(mutable));
                put_str(&mut line, &name);
            }
            Type::Array { elem, len } => {
                let e = self.ty(elem);
                let _ = write!(line, "array {len} {e} ");
                put_str(&mut line, &name);
            }
            Type::Simd { elem, lanes } => {
                let e = self.ty(elem);
                let _ = write!(line, "simd {lanes} {e} ");
                put_str(&mut line, &name);
            }
            Type::Struct(d) | Type::Enum(d) => {
                let (kw, c_name, owner) = match self.sema.structs.get(&d) {
                    Some(s) => ("struct", s.c_name.clone(), s.module),
                    None => {
                        let e = &self.sema.enums[&d];
                        ("enum", e.c_name.clone(), e.module)
                    }
                };
                let _ = write!(line, "{kw} ");
                put_str(&mut line, &name);
                put_str(&mut line, &c_name);
                put_str(&mut line, &self.ast.module(owner).dotted());
                let local = if owner == self.module { self.local.get(&d).map(|i| *i as i64).unwrap_or(-1) } else { -1 };
                let _ = write!(line, "{local}");
            }
            Type::Distinct(d) => {
                let info = &self.sema.distincts[&d];
                let base_id = self.ty(info.base);
                let _ = write!(line, "distinct {base_id} ");
                put_str(&mut line, &name);
                put_str(&mut line, &info.c_name);
                put_str(&mut line, &self.ast.module(info.module).dotted());
            }
            _ => {
                line.push_str("other ");
                put_str(&mut line, &name);
            }
        }
        let i = self.types.len() as u32;
        self.types.push(line);
        self.type_ids.insert(t, i);
        i
    }

    /// `<n>` then one `attr <name> <nargs> (<field> <value>)*` line per attribute use.
    fn attrs(&self, out: &mut String, attrs: Option<&Vec<BoundAttr>>) {
        self.attrs_with_extra(out, attrs, &[]);
    }

    fn attrs_with_extra(&self, out: &mut String, attrs: Option<&Vec<BoundAttr>>, extra: &[&str]) {
        let attrs = attrs.map(Vec::as_slice).unwrap_or(&[]);
        let _ = writeln!(out, "{}", attrs.len() + extra.len());
        for a in attrs {
            let info = &self.sema.attributes[&a.attr];
            let fields: Vec<String> = match &self.ast.decl(a.attr).kind {
                DeclKind::Attribute { fields, .. } => fields.iter().map(|f| f.name.name.clone()).collect(),
                _ => Vec::new(),
            };
            out.push_str("attr ");
            put_str(out, &info.name);
            let _ = write!(out, "{} ", a.args.len());
            for (fi, e) in &a.args {
                put_str(out, fields.get(*fi).map(String::as_str).unwrap_or(""));
                put_str(out, &literal_text(self.ast, *e));
            }
            out.push('\n');
        }
        for &name in extra {
            out.push_str("attr ");
            put_str(out, name);
            out.push_str("0 \n");
        }
    }
}

fn prim(line: &mut String, name: &str) {
    line.push_str("prim ");
    put_str(line, name);
}

/// The value of a constant attribute argument as text (string contents unquoted).
fn literal_text(ast: &AstPool, e: crate::ast::ExprId) -> String {
    match &ast.expr(e).kind {
        ExprKind::Str(b) => String::from_utf8_lossy(b).into_owned(),
        ExprKind::Int(v) => v.to_string(),
        ExprKind::Float(v) => v.to_string(),
        ExprKind::Bool(v) => v.to_string(),
        ExprKind::Char(c) => (*c as char).to_string(),
        ExprKind::Unary { op: crate::ast::UnOp::Neg, operand } => format!("-{}", literal_text(ast, *operand)),
        _ => String::new(),
    }
}
