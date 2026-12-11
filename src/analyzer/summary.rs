//! Escape summaries of functions (docs/internals/escape-summaries.md): what each pointer-like parameter may
//! flow into, the callees of a call expression, and the bottom-up (callees first) analysis order.

use crate::ast::*;
use crate::binder::{AttrTargetKind, FuncId, RecvAdjust, Res, Sema};
use crate::span::Span;
use crate::types::{Type, TypeId};
use std::collections::{HashMap, HashSet};

/// The first evidence for a summary fact, for diagnostics: the hops from the parameter to where it ends
/// up, each a span with a label (`passed to `keep`` at the call, then `stored into `G`` in `keep`).
#[derive(Clone, Debug)]
pub struct Why {
    pub hops: Vec<(Span, String)>,
}

impl Why {
    /// A fact observed directly in the function.
    pub fn at(span: Span, text: impl Into<String>) -> Why {
        Why { hops: vec![(span, text.into())] }
    }

    /// A fact observed through a call: `text` labels the argument, then the callee's hops follow.
    pub fn via(span: Span, text: impl Into<String>, inner: &Why) -> Why {
        let mut hops = vec![(span, text.into())];
        hops.extend(inner.hops.iter().take(7).cloned());
        Why { hops }
    }

    /// The last hop's label (where the value finally ends up).
    pub fn last(&self) -> &str {
        self.hops.last().map(|h| h.1.as_str()).unwrap_or("")
    }
}

/// What a function may do with one of its parameters.
#[derive(Clone, Debug, Default)]
pub struct ParamSummary {
    /// Stored somewhere long-lived (a global, the heap, `ctx`, a detached job).
    pub escapes: Option<Why>,
    /// Stored into memory reachable from these other parameters.
    pub flows: Vec<(usize, Why)>,
    /// May be (part of) the return value.
    pub returned: bool,
}

impl ParamSummary {
    /// Same facts (evidence ignored).
    fn same(&self, o: &ParamSummary) -> bool {
        let targets = |s: &ParamSummary| s.flows.iter().map(|(j, _)| *j).collect::<HashSet<_>>();
        self.escapes.is_some() == o.escapes.is_some() && self.returned == o.returned && targets(self) == targets(o)
    }

    /// Nothing escapes, flows or is returned.
    pub fn is_local(&self) -> bool {
        self.escapes.is_none() && self.flows.is_empty() && !self.returned
    }
}

/// Summaries of every analyzed function, keyed by the generic definition for instances.
#[derive(Clone, Debug, Default)]
pub struct Summaries {
    pub funcs: HashMap<FuncId, Vec<ParamSummary>>,
    /// Address-taken functions by signature (parameter types, return type): the possible targets of a
    /// function-pointer call.
    addr_taken: HashMap<(Vec<TypeId>, TypeId), Vec<FuncId>>,
    /// Implementations of each interface method `(interface, method index)`.
    iface_impls: HashMap<(DeclId, usize), Vec<FuncId>>,
    /// Implementations of interface methods by name (targets of calls on bounded type parameters).
    impls_by_name: HashMap<String, Vec<FuncId>>,
}

/// Indexes of the parameters of function decl `d` pinned by attribute `attr` (`noescape` or `escapes`),
/// with the attribute's span.
pub fn pinned_params(ast: &AstPool, d: DeclId, attr: &str) -> Option<(Span, Vec<usize>)> {
    let decl = ast.decl(d);
    let DeclKind::Func { params, .. } = &decl.kind else { return None };
    let u = decl.attrs.iter().find(|u| u.path.len() == 1 && u.path[0].name == attr)?;
    let names = ast.pinned_param_names(u, params.iter().map(|p| p.binding.name.name.as_str()));
    let idx = params.iter().enumerate().filter(|(_, p)| names.contains(&p.binding.name.name)).map(|(i, _)| i).collect();
    Some((u.span, idx))
}

/// Whether two summaries of one function state the same facts.
pub fn same(a: &[ParamSummary], b: &[ParamSummary]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.same(y))
}

/// The function whose body is analyzed for `f`: the generic definition of an instance.
pub fn def_of(sema: &Sema, mut f: FuncId) -> FuncId {
    for _ in 0..8 {
        match &sema.func(f).inst {
            Some((g, _)) if *g != f => f = *g,
            _ => break,
        }
    }
    f
}

/// The functions a call may run and how its operands map to their parameters.
pub struct CallTargets {
    pub funcs: Vec<FuncId>,
    /// The call has a receiver that is parameter 0 of the targets (methods, interface and bound calls);
    /// `args[i]` is then parameter `i + 1`.
    pub receiver: Option<(ExprId, RecvAdjust)>,
}

impl Summaries {
    /// Indexes the functions whose address is taken (function values and `for fn` attribute items).
    pub fn new(ast: &AstPool, sema: &Sema) -> Summaries {
        let mut callees: HashSet<ExprId> = HashSet::new();
        for e in &ast.exprs {
            if let ExprKind::Call { callee, .. } = &e.kind {
                callees.insert(*callee);
            }
        }
        let mut taken: HashSet<FuncId> = HashSet::new();
        for (i, r) in sema.expr_res.iter().enumerate() {
            if let Res::Func(f) = r
                && !callees.contains(&ExprId(i as u32))
            {
                taken.insert(*f);
            }
        }
        for (a, items) in &sema.collected {
            if matches!(sema.attributes.get(a).map(|i| i.target), Some(AttrTargetKind::Fn(_))) {
                for (item, _) in items {
                    if let Some(&f) = sema.decl_func.get(item) {
                        taken.insert(f);
                    }
                }
            }
        }
        let mut addr_taken: HashMap<(Vec<TypeId>, TypeId), Vec<FuncId>> = HashMap::new();
        let mut taken: Vec<FuncId> = taken.into_iter().collect();
        taken.sort_by_key(|f| f.0);
        for f in taken {
            let info = sema.func(f);
            if info.decl.is_some() {
                addr_taken.entry((info.params.iter().map(|p| p.ty).collect(), info.ret)).or_default().push(def_of(sema, f));
            }
        }
        let mut iface_impls: HashMap<(DeclId, usize), Vec<FuncId>> = HashMap::new();
        let mut impls_by_name: HashMap<String, Vec<FuncId>> = HashMap::new();
        for imp in sema.impls.values().flatten() {
            for (idx, &f) in imp.methods.iter().enumerate() {
                iface_impls.entry((imp.iface, idx)).or_default().push(def_of(sema, f));
                if let Some(m) = sema.ifaces.get(&imp.iface).and_then(|i| i.methods.get(idx)) {
                    impls_by_name.entry(m.name.clone()).or_default().push(def_of(sema, f));
                }
            }
        }
        for v in iface_impls.values_mut().chain(impls_by_name.values_mut()) {
            v.sort_by_key(|f| f.0);
            v.dedup();
        }
        Summaries { funcs: HashMap::new(), addr_taken, iface_impls, impls_by_name }
    }

    /// What call `e` (an `ExprKind::Call`) may run. Built-ins, C and C++ functions have no targets (they are
    /// trusted).
    pub fn targets(&self, ast: &AstPool, sema: &Sema, e: ExprId) -> CallTargets {
        let none = CallTargets { funcs: Vec::new(), receiver: None };
        let ExprKind::Call { callee, .. } = &ast.expr(e).kind else { return none };
        if sema.builtin_calls.contains_key(&e) || sema.cpp_calls.contains_key(&e) {
            return none;
        }
        let recv = || match &ast.expr(*callee).kind {
            ExprKind::Field { base, .. } => Some(*base),
            _ => None,
        };
        if let Some(mc) = sema.method_calls.get(&e) {
            let Some(r) = recv() else { return none };
            let f = sema.func(mc.func);
            if f.decl.is_none() {
                return none;
            }
            return CallTargets { funcs: vec![def_of(sema, mc.func)], receiver: Some((r, mc.adjust)) };
        }
        if let Some(key) = sema.iface_calls.get(&e) {
            let Some(r) = recv() else { return none };
            let funcs = self.iface_impls.get(key).cloned().unwrap_or_default();
            return CallTargets { funcs, receiver: Some((r, RecvAdjust::None)) };
        }
        if sema.bound_calls.contains_key(&e) {
            let (Some(r), ExprKind::Field { name, .. }) = (recv(), &ast.expr(*callee).kind) else { return none };
            let funcs = self.impls_by_name.get(&name.name).cloned().unwrap_or_default();
            return CallTargets { funcs, receiver: Some((r, RecvAdjust::None)) };
        }
        if let Res::Func(f) = sema.expr_res[callee.idx()] {
            if sema.func(f).decl.is_none() {
                return none;
            }
            return CallTargets { funcs: vec![def_of(sema, f)], receiver: None };
        }
        if let Type::Fn { params, ret, .. } = sema.types.get(sema.ty(*callee)) {
            let funcs = self.addr_taken.get(&(params.clone(), *ret)).cloned().unwrap_or_default();
            return CallTargets { funcs, receiver: None };
        }
        none
    }

    /// Whether any target may return parameter `k`.
    pub fn returns(&self, targets: &[FuncId], k: usize) -> bool {
        targets.iter().any(|f| self.funcs.get(f).and_then(|s| s.get(k)).is_some_and(|p| p.returned))
    }

    /// Whether any target stores parameter `k` somewhere (escapes or flows).
    pub fn stores(&self, targets: &[FuncId], k: usize) -> bool {
        targets.iter().any(|f| self.funcs.get(f).and_then(|s| s.get(k)).is_some_and(|p| p.escapes.is_some() || !p.flows.is_empty()))
    }

    /// The union of the targets' summaries for parameter `k` (`None` when no target has a summary).
    pub fn param(&self, targets: &[FuncId], k: usize) -> Option<ParamSummary> {
        let mut out: Option<ParamSummary> = None;
        for f in targets {
            let Some(p) = self.funcs.get(f).and_then(|s| s.get(k)) else { continue };
            let o = out.get_or_insert_with(ParamSummary::default);
            if o.escapes.is_none() {
                o.escapes = p.escapes.clone();
            }
            for (j, why) in &p.flows {
                if !o.flows.iter().any(|(x, _)| x == j) {
                    o.flows.push((*j, why.clone()));
                }
            }
            o.returned |= p.returned;
        }
        out
    }
}

/// A function (or test) to analyze: its declaration and, for functions, its id.
pub type Node = (DeclId, Option<FuncId>);

/// The functions to analyze, grouped into strongly connected components of the call graph, callees
/// first, each with whether it is recursive. Each function is `(decl, func)`; tests have no `FuncId`.
pub fn order(ast: &AstPool, sema: &Sema, sums: &Summaries, decls: &[DeclId]) -> Vec<(Vec<Node>, bool)> {
    let nodes: Vec<Node> = decls.iter().map(|&d| (d, sema.decl_func.get(&d).copied())).collect();
    let index_of: HashMap<FuncId, usize> = nodes.iter().enumerate().filter_map(|(i, (_, f))| f.map(|f| (f, i))).collect();
    let mut edges: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
    for (i, (d, _)) in nodes.iter().enumerate() {
        let body = match &ast.decl(*d).kind {
            DeclKind::Func { body, .. } | DeclKind::Test { body, .. } => *body,
            _ => continue,
        };
        let mut calls = Vec::new();
        ast.walk_stmt(body, &mut |e| {
            if matches!(ast.expr(e).kind, ExprKind::Call { .. }) {
                calls.push(e);
            }
        });
        for c in calls {
            for f in sums.targets(ast, sema, c).funcs {
                if let Some(&j) = index_of.get(&f) {
                    edges[i].push(j);
                }
            }
        }
        edges[i].sort_unstable();
        edges[i].dedup();
    }
    tarjan(&edges)
        .into_iter()
        .map(|scc| {
            let recursive = scc.len() > 1 || edges[scc[0]].contains(&scc[0]);
            (scc.into_iter().map(|i| nodes[i]).collect(), recursive)
        })
        .collect()
}

/// Strongly connected components, each emitted after every component it has edges to (iterative Tarjan).
fn tarjan(edges: &[Vec<usize>]) -> Vec<Vec<usize>> {
    let n = edges.len();
    let mut index = vec![usize::MAX; n];
    let mut low = vec![0; n];
    let mut on_stack = vec![false; n];
    let mut stack = Vec::new();
    let mut out = Vec::new();
    let mut next = 0;
    for root in 0..n {
        if index[root] != usize::MAX {
            continue;
        }
        let mut work: Vec<(usize, usize)> = vec![(root, 0)];
        while let Some(top) = work.len().checked_sub(1) {
            let (v, ei) = work[top];
            if ei == 0 && index[v] == usize::MAX {
                index[v] = next;
                low[v] = next;
                next += 1;
                stack.push(v);
                on_stack[v] = true;
            }
            if let Some(&w) = edges[v].get(ei) {
                work[top].1 += 1;
                if index[w] == usize::MAX {
                    work.push((w, 0));
                } else if on_stack[w] {
                    low[v] = low[v].min(index[w]);
                }
                continue;
            }
            work.pop();
            if let Some(&(parent, _)) = work.last() {
                low[parent] = low[parent].min(low[v]);
            }
            if low[v] == index[v] {
                let mut scc = Vec::new();
                loop {
                    let w = stack.pop().unwrap();
                    on_stack[w] = false;
                    scc.push(w);
                    if w == v {
                        break;
                    }
                }
                scc.reverse();
                out.push(scc);
            }
        }
    }
    out
}
