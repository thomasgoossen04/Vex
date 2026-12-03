//! Tree shaking: which functions, globals and interface glue (thunks + vtable of one `struct S : I`) a
//! program can reach from its roots. The single-translation-unit C emitter (`c_emitter::emit`) leaves out
//! everything else, so a program importing `std.io` only carries the parts of std it calls.
//!
//! Roots: `main` (or every test in test mode), all functions and globals of custom-kind modules (their
//! emitter's C snippets and `link` renames may name any of them), functions listed in `@collect` tables,
//! attribute arguments (reflection tables) and `context` field initializers. From a function, its body; from
//! a global, its initializer. An interface coercion `S* -> I` makes the `S : I` glue and all its methods live.
//! A program without `main` outside test mode is a library: everything is kept.

use std::collections::HashSet;

use crate::ast::{AstPool, DeclId, DeclKind, ExprId};
use crate::binder::{AttrTargetKind, Coercion, FuncId, Res, Sema};

/// The live part of a program (see the module docs).
pub struct Reach {
    funcs: Vec<bool>,
    globals: Vec<bool>,
    impls: HashSet<(DeclId, DeclId)>,
}

impl Reach {
    /// Whether function `f` is reachable.
    pub fn func(&self, f: FuncId) -> bool {
        self.funcs[f.0 as usize]
    }

    /// Whether global `gi` (index into `Sema::globals`) is reachable.
    pub fn global(&self, gi: usize) -> bool {
        self.globals[gi]
    }

    /// Whether the thunks and vtable of `strukt : iface` are needed.
    pub fn impl_glue(&self, strukt: DeclId, iface: DeclId) -> bool {
        self.impls.contains(&(strukt, iface))
    }
}

/// Computes what is reachable from the program's roots; `None` for a library (no `main`, not `test_mode`),
/// where every item must be kept.
pub fn compute(ast: &AstPool, sema: &Sema, test_mode: bool) -> Option<Reach> {
    let mut w = Walk { ast, sema, reach: Reach { funcs: vec![false; sema.funcs.len()], globals: vec![false; sema.globals.len()], impls: HashSet::new() }, funcs: Vec::new(), globals: Vec::new() };
    if test_mode {
        for t in &sema.tests {
            if let DeclKind::Test { body, .. } = &ast.decl(t.decl).kind {
                w.stmt(*body);
            }
        }
    } else {
        let main = (0..sema.funcs.len()).find(|&i| sema.funcs[i].is_main && sema.funcs[i].decl.is_some())?;
        w.func(FuncId(main as u32));
    }
    for (i, f) in sema.funcs.iter().enumerate() {
        if f.module.is_some_and(|m| ast.modules[m.0 as usize].kind.is_some()) {
            w.func(FuncId(i as u32));
        }
    }
    for (gi, g) in sema.globals.iter().enumerate() {
        if ast.modules[g.module.0 as usize].kind.is_some() {
            w.global(gi);
        }
    }
    for (a, items) in &sema.collected {
        if matches!(sema.attributes.get(a).map(|i| i.target), Some(AttrTargetKind::Fn(_))) {
            for (item, _) in items {
                if let Some(&f) = sema.decl_func.get(item) {
                    w.func(f);
                }
            }
        }
    }
    for b in sema.decl_attrs.values().chain(sema.field_attrs.values()).flatten() {
        for (_, e) in &b.args {
            w.expr(*e);
        }
    }
    for f in &sema.ctx_fields {
        if let Some((d, fi)) = f.decl
            && let DeclKind::Context { fields, .. } = &ast.decl(d).kind
            && let Some(init) = fields[fi].init
        {
            w.expr(init);
        }
    }
    w.run();
    Some(w.reach)
}

struct Walk<'a> {
    ast: &'a AstPool,
    sema: &'a Sema,
    reach: Reach,
    /// Newly reached functions / globals whose body / initializer is not walked yet.
    funcs: Vec<FuncId>,
    globals: Vec<usize>,
}

impl Walk<'_> {
    fn func(&mut self, f: FuncId) {
        if !std::mem::replace(&mut self.reach.funcs[f.0 as usize], true) {
            self.funcs.push(f);
        }
    }

    fn global(&mut self, gi: usize) {
        if !std::mem::replace(&mut self.reach.globals[gi], true) {
            self.globals.push(gi);
        }
    }

    fn stmt(&mut self, s: crate::ast::StmtId) {
        let mut found = Vec::new();
        self.ast.walk_stmt(s, &mut |e| found.push(e));
        found.into_iter().for_each(|e| self.visit(e));
    }

    fn expr(&mut self, e: ExprId) {
        let mut found = Vec::new();
        self.ast.walk_expr(e, &mut |x| found.push(x));
        found.into_iter().for_each(|x| self.visit(x));
    }

    /// Marks what the single expression `e` (not its children) refers to.
    fn visit(&mut self, e: ExprId) {
        let sema = self.sema;
        match sema.expr_res[e.idx()] {
            Res::Func(f) => self.func(f),
            Res::Global(g) => self.global(g.0 as usize),
            _ => {}
        }
        if let Some(mc) = sema.method_calls.get(&e) {
            self.func(mc.func);
        }
        if let Some(sp) = sema.spawns.get(&e) {
            self.func(sp.func);
        }
        if let Some(Coercion::ToIface { iface, strukt }) = sema.coercions.get(&e).copied()
            && self.reach.impls.insert((strukt, iface))
            && let Some(imp) = sema.impls.get(&strukt).and_then(|v| v.iter().find(|i| i.iface == iface))
        {
            for &f in &imp.methods {
                self.func(f);
            }
        }
    }

    fn run(&mut self) {
        loop {
            if let Some(f) = self.funcs.pop() {
                let info = self.sema.func(f);
                if !info.generic
                    && let Some(d) = info.decl
                    && let DeclKind::Func { body, .. } = &self.ast.decl(d).kind
                {
                    self.stmt(*body);
                }
            } else if let Some(gi) = self.globals.pop() {
                if let DeclKind::Global { init: Some(init), .. } = &self.ast.decl(self.sema.globals[gi].decl).kind {
                    self.expr(*init);
                }
            } else {
                break;
            }
        }
    }
}
