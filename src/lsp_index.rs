//! Spatial interval index mapping `(FileId, byte_offset)` to the innermost `AstPool` node,
//! plus symbol target resolution for Go-to-Definition, Find References, Hover, and Rename.

use crate::ast::*;
use crate::binder::{FuncId, GlobalId, Item, LocalId, Res, Sema};
use crate::span::{FileId, Span};
use crate::types::Type;
use std::collections::HashMap;

/// A reference to an AST node indexed in SpanIndex.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeRef {
    Expr(ExprId),
    Stmt(StmtId),
    Decl(DeclId),
    TypeExpr(TypeExprId),
    Import { module_id: ModuleId, decl_id: DeclId },
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SymbolTarget {
    Local(LocalId),
    Global(GlobalId),
    Func(FuncId),
    Struct(DeclId),
    Field { struct_decl: DeclId, field_name: String },
    Enum(DeclId),
    Variant { enum_decl: DeclId, variant_idx: usize },
    Module(ModuleId),
}

#[derive(Clone, Debug)]
struct SpanEntry {
    span: Span,
    node: NodeRef,
}

/// Spatial interval index mapping (FileId, byte_offset) to innermost AST nodes.
#[derive(Default)]
pub struct SpanIndex {
    by_file: HashMap<FileId, Vec<SpanEntry>>,
    decl_spans: HashMap<DeclId, Span>,
    decl_module: HashMap<DeclId, ModuleId>,
}

impl SpanIndex {
    pub fn build(ast: &AstPool) -> Self {
        let mut by_file: HashMap<FileId, Vec<SpanEntry>> = HashMap::new();
        let mut decl_spans: HashMap<DeclId, Span> = HashMap::new();
        let mut decl_module: HashMap<DeclId, ModuleId> = HashMap::new();

        for (mi, module) in ast.modules.iter().enumerate() {
            let mid = ModuleId(mi as u32);
            for &d in &module.decls {
                decl_module.insert(d, mid);
                let decl = ast.decl(d);
                if let Some(span) = compute_decl_span(ast, decl) {
                    decl_spans.insert(d, span);
                    let node = if matches!(decl.kind, DeclKind::Import { .. }) {
                        NodeRef::Import { module_id: mid, decl_id: d }
                    } else {
                        NodeRef::Decl(d)
                    };
                    by_file.entry(span.file_id).or_default().push(SpanEntry { span, node });
                }
            }
        }

        for (i, t) in ast.types.iter().enumerate() {
            by_file.entry(t.span.file_id).or_default().push(SpanEntry {
                span: t.span,
                node: NodeRef::TypeExpr(TypeExprId(i as u32)),
            });
        }
        for (i, s) in ast.stmts.iter().enumerate() {
            by_file.entry(s.span.file_id).or_default().push(SpanEntry {
                span: s.span,
                node: NodeRef::Stmt(StmtId(i as u32)),
            });
        }
        for (i, e) in ast.exprs.iter().enumerate() {
            by_file.entry(e.span.file_id).or_default().push(SpanEntry {
                span: e.span,
                node: NodeRef::Expr(ExprId(i as u32)),
            });
        }

        for entries in by_file.values_mut() {
            entries.sort_by_key(|e| (e.span.end.saturating_sub(e.span.start), node_priority(e.node)));
        }

        SpanIndex {
            by_file,
            decl_spans,
            decl_module,
        }
    }

    pub fn decl_span(&self, d: DeclId) -> Option<Span> {
        self.decl_spans.get(&d).copied()
    }

    pub fn decl_module(&self, d: DeclId) -> Option<ModuleId> {
        self.decl_module.get(&d).copied()
    }

    /// Queries the innermost AST node covering `(file_id, byte_offset)`.
    pub fn query(&self, file_id: FileId, byte_offset: u32) -> Option<NodeRef> {
        let entries = self.by_file.get(&file_id)?;
        entries
            .iter()
            .find(|e| e.span.start <= byte_offset && byte_offset <= e.span.end)
            .map(|e| e.node)
    }

    /// Queries all enclosing AST nodes at `(file_id, byte_offset)` ordered from innermost to outermost.
    pub fn query_stack(&self, file_id: FileId, byte_offset: u32) -> Vec<NodeRef> {
        let Some(entries) = self.by_file.get(&file_id) else {
            return Vec::new();
        };
        entries
            .iter()
            .filter(|e| e.span.start <= byte_offset && byte_offset <= e.span.end)
            .map(|e| e.node)
            .collect()
    }
}

fn node_priority(node: NodeRef) -> u8 {
    match node {
        NodeRef::Expr(_) => 0,
        NodeRef::TypeExpr(_) => 1,
        NodeRef::Import { .. } => 2,
        NodeRef::Stmt(_) => 3,
        NodeRef::Decl(_) => 4,
    }
}

pub fn compute_decl_span(ast: &AstPool, decl: &Decl) -> Option<Span> {
    match &decl.kind {
        DeclKind::Func { name, ret, body, .. } => {
            let start = ast.ty(*ret).span.min_start(name.span);
            Some(start.to(ast.stmt(*body).span))
        }
        DeclKind::Struct { name, fields, .. } => {
            let mut span = name.span;
            for f in fields {
                span = span.to(f.name.span);
            }
            Some(span)
        }
        DeclKind::Enum { name, variants, .. } => {
            let mut span = name.span;
            for v in variants {
                span = span.to(v.span);
            }
            Some(span)
        }
        DeclKind::Distinct { name, base } => Some(name.span.to(ast.ty(*base).span)),
        DeclKind::Test { body, .. } => Some(ast.stmt(*body).span),
        DeclKind::StaticAssert { span, .. } => Some(*span),
        DeclKind::Global { binding, init } => {
            let mut span = ast.ty(binding.ty).span.to(binding.name.span);
            if let Some(i) = init {
                span = span.to(ast.expr(*i).span);
            }
            Some(span)
        }
        DeclKind::Import { path, glob, alias } => {
            let first = path.first()?.span;
            let last = alias
                .as_ref()
                .map(|a| a.span)
                .or(*glob)
                .or_else(|| path.last().map(|p| p.span))?;
            Some(first.to(last))
        }
        DeclKind::CImport { header_span, alias, .. } | DeclKind::CppImport { header_span, alias, .. } => Some(header_span.to(alias.span)),
        DeclKind::Interface { name, methods } => Some(methods.iter().fold(name.span, |s, m| s.to(m.span))),
        DeclKind::Attribute { name, fields, .. } => Some(fields.iter().fold(name.span, |s, f| s.to(f.name.span))),
        DeclKind::Context { span, .. } => Some(*span),
    }
}

trait SpanExt {
    fn min_start(self, other: Span) -> Span;
}

impl SpanExt for Span {
    fn min_start(self, other: Span) -> Span {
        if self.file_id == other.file_id {
            self.to(other)
        } else {
            other
        }
    }
}

/// Resolves the semantic `SymbolTarget` and identifier `Span` at `(file_id, byte_offset)`.
pub fn resolve_symbol_at(
    ast: &AstPool,
    sema: &Sema,
    index: &SpanIndex,
    module_by_path: &HashMap<String, ModuleId>,
    file_id: FileId,
    byte_offset: u32,
) -> Option<(SymbolTarget, Span)> {
    let stack = index.query_stack(file_id, byte_offset);

    for node in &stack {
        match *node {
            NodeRef::Expr(e) => {
                // Check if `e` is the callee of an enclosing method call
                for parent in &stack {
                    if let NodeRef::Expr(call_e) = *parent
                        && let ExprKind::Call { callee, .. } = &ast.expr(call_e).kind
                        && *callee == e
                        && let Some(mc) = sema.method_calls.get(&call_e)
                    {
                        let span = match &ast.expr(e).kind {
                            ExprKind::Field { name, .. } => name.span,
                            _ => ast.expr(e).span,
                        };
                        return Some((SymbolTarget::Func(mc.func), span));
                    }
                }
                if let Some(mc) = sema.method_calls.get(&e)
                    && let ExprKind::Call { callee, .. } = &ast.expr(e).kind
                    && let ExprKind::Field { name, .. } = &ast.expr(*callee).kind
                    && name.span.start <= byte_offset
                    && byte_offset <= name.span.end
                {
                    return Some((SymbolTarget::Func(mc.func), name.span));
                }

                match &ast.expr(e).kind {
                    ExprKind::Ident(_) => match &sema.expr_res.get(e.idx())? {
                        Res::Local(l) => return Some((SymbolTarget::Local(*l), ast.expr(e).span)),
                        Res::Global(g) => return Some((SymbolTarget::Global(*g), ast.expr(e).span)),
                        Res::Func(f) => return Some((SymbolTarget::Func(*f), ast.expr(e).span)),
                        Res::EnumVariant(ed, vidx) => return Some((SymbolTarget::Variant { enum_decl: *ed, variant_idx: *vidx }, ast.expr(e).span)),
                        Res::EnumType => {
                            if let Type::Enum(d) = sema.types.get(sema.ty(e)) {
                                return Some((SymbolTarget::Enum(*d), ast.expr(e).span));
                            }
                        }
                        Res::Namespace => {
                            // Could be an imported module identifier
                            if let ExprKind::Ident(name) = &ast.expr(e).kind {
                                for m_items in &sema.module_items {
                                    if let Some(Item::Module(m)) = m_items.get(name) {
                                        return Some((SymbolTarget::Module(*m), ast.expr(e).span));
                                    }
                                }
                            }
                        }
                        _ => {}
                    },
                    ExprKind::Field { base, name } => {
                        if name.span.start <= byte_offset && byte_offset <= name.span.end {
                            match &sema.expr_res.get(e.idx())? {
                                Res::Func(f) => return Some((SymbolTarget::Func(*f), name.span)),
                                Res::Global(g) => return Some((SymbolTarget::Global(*g), name.span)),
                                Res::EnumVariant(ed, vidx) => return Some((SymbolTarget::Variant { enum_decl: *ed, variant_idx: *vidx }, name.span)),
                                Res::EnumType => {
                                    if let Type::Enum(d) = sema.types.get(sema.ty(e)) {
                                        return Some((SymbolTarget::Enum(*d), name.span));
                                    }
                                }
                                _ => {
                                    if let Some(sd) = sema.struct_of(sema.ty(*base))
                                        && sema.structs.contains_key(&sd)
                                    {
                                        return Some((
                                            SymbolTarget::Field {
                                                struct_decl: sd,
                                                field_name: name.name.clone(),
                                            },
                                            name.span,
                                        ));
                                    }
                                }
                            }
                        }
                    }
                    ExprKind::StructLit { ty, fields } => {
                        for (fname, _) in fields {
                            if fname.span.start <= byte_offset
                                && byte_offset <= fname.span.end
                                && let Type::Struct(sd) = sema.types.get(sema.ty(e))
                            {
                                return Some((
                                    SymbolTarget::Field {
                                        struct_decl: *sd,
                                        field_name: fname.name.clone(),
                                    },
                                    fname.span,
                                ));
                            }
                        }
                        let tspan = ast.ty(*ty).span;
                        if tspan.start <= byte_offset && byte_offset <= tspan.end {
                            if let Res::EnumVariant(ed, vidx) = sema.expr_res[e.idx()] {
                                return Some((SymbolTarget::Variant { enum_decl: ed, variant_idx: vidx }, tspan));
                            }
                            if let Type::Struct(sd) = sema.types.get(sema.ty(e)) {
                                return Some((SymbolTarget::Struct(*sd), tspan));
                            }
                        }
                    }
                    _ => {}
                }
            }
            NodeRef::TypeExpr(te) => {
                if let Some(&tid) = sema.type_expr_ty.get(&te) {
                    let target_ty = unwrap_inner_type(&sema.types, tid);
                    match sema.types.get(target_ty) {
                        Type::Struct(d) => return Some((SymbolTarget::Struct(*d), ast.ty(te).span)),
                        Type::Enum(d) => return Some((SymbolTarget::Enum(*d), ast.ty(te).span)),
                        Type::Distinct(d) => return Some((SymbolTarget::Struct(*d), ast.ty(te).span)),
                        _ => {}
                    }
                }
            }
            NodeRef::Stmt(s) => match &ast.stmt(s).kind {
                StmtKind::Var { binding, .. } | StmtKind::If { cond: IfCond::Unwrap { binding, .. }, .. } => {
                    if binding.name.span.start <= byte_offset
                        && byte_offset <= binding.name.span.end
                        && let Some(&l) = sema.stmt_local.get(&s)
                    {
                        return Some((SymbolTarget::Local(l), binding.name.span));
                    }
                }
                StmtKind::For {
                    kind: ForKind::Range { var, .. } | ForKind::Iter { var, .. },
                    ..
                } => {
                    if var.span.start <= byte_offset
                        && byte_offset <= var.span.end
                        && let Some(fl) = sema.for_locals.get(&s)
                    {
                        return Some((SymbolTarget::Local(fl.var), var.span));
                    }
                }
                StmtKind::Match { arms, .. } => {
                    if let Some(bound_arms) = sema.match_arms.get(&s) {
                        for (arm, bpat) in arms.iter().zip(bound_arms.iter()) {
                            if let (PatKind::Variant { path, bindings }, crate::binder::BoundPat::Variant { enum_decl, variant_idx, bindings: b_locals }) = (&arm.pat, bpat) {
                                for (b_ident, (_, lid, _)) in bindings.iter().zip(b_locals.iter()) {
                                    if b_ident.span.start <= byte_offset && byte_offset <= b_ident.span.end {
                                        return Some((SymbolTarget::Local(*lid), b_ident.span));
                                    }
                                }
                                if let Some(last) = path.last()
                                    && last.span.start <= byte_offset
                                    && byte_offset <= last.span.end
                                {
                                    return Some((
                                        SymbolTarget::Variant {
                                            enum_decl: *enum_decl,
                                            variant_idx: *variant_idx,
                                        },
                                        last.span,
                                    ));
                                }
                            }
                        }
                    }
                }
                _ => {}
            },
            NodeRef::Import { decl_id, .. } => {
                if let DeclKind::Import { path, .. } = &ast.decl(decl_id).kind {
                    let dotted = path.iter().map(|i| i.name.as_str()).collect::<Vec<_>>().join(".");
                    if let Some(&m) = module_by_path.get(&dotted) {
                        let span = path.first().unwrap().span.to(path.last().unwrap().span);
                        return Some((SymbolTarget::Module(m), span));
                    }
                    if path.len() >= 2 {
                        let parent_dotted = path[..path.len() - 1].iter().map(|i| i.name.as_str()).collect::<Vec<_>>().join(".");
                        if let Some(&m) = module_by_path.get(&parent_dotted) {
                            let item_ident = path.last().unwrap();
                            if item_ident.span.start <= byte_offset && byte_offset <= item_ident.span.end {
                                match sema.module_items.get(m.idx()).and_then(|items| items.get(&item_ident.name)).copied() {
                                    Some(Item::Struct(d)) => return Some((SymbolTarget::Struct(d), item_ident.span)),
                                    Some(Item::Enum(d)) => return Some((SymbolTarget::Enum(d), item_ident.span)),
                                    Some(Item::Func(f)) => return Some((SymbolTarget::Func(f), item_ident.span)),
                                    Some(Item::Global(g)) => return Some((SymbolTarget::Global(g), item_ident.span)),
                                    _ => {}
                                }
                            }
                            let span = path.first().unwrap().span.to(path[path.len() - 2].span);
                            return Some((SymbolTarget::Module(m), span));
                        }
                    }
                }
            }
            NodeRef::Decl(d) => match &ast.decl(d).kind {
                DeclKind::Func { owner, name, params, .. } => {
                    if let Some(o) = owner
                        && o.span.start <= byte_offset
                        && byte_offset <= o.span.end
                        && let Some(&f) = sema.decl_func.get(&d)
                        && let Some(od) = sema.func(f).owner
                    {
                        let target = if sema.structs.contains_key(&od) {
                            Some(SymbolTarget::Struct(od))
                        } else if sema.enums.contains_key(&od) {
                            Some(SymbolTarget::Enum(od))
                        } else {
                            None
                        };
                        if let Some(t) = target {
                            return Some((t, o.span));
                        }
                    }
                    if name.span.start <= byte_offset
                        && byte_offset <= name.span.end
                        && let Some(&f) = sema.decl_func.get(&d)
                    {
                        return Some((SymbolTarget::Func(f), name.span));
                    }
                    if let Some(plocals) = sema.param_locals.get(&d) {
                        for (p, &lid) in params.iter().zip(plocals.iter()) {
                            if p.binding.name.span.start <= byte_offset && byte_offset <= p.binding.name.span.end {
                                return Some((SymbolTarget::Local(lid), p.binding.name.span));
                            }
                        }
                    }
                }
                DeclKind::Struct { name, fields, .. } => {
                    if name.span.start <= byte_offset && byte_offset <= name.span.end {
                        return Some((SymbolTarget::Struct(d), name.span));
                    }
                    for f in fields {
                        if f.name.span.start <= byte_offset && byte_offset <= f.name.span.end {
                            return Some((
                                SymbolTarget::Field {
                                    struct_decl: d,
                                    field_name: f.name.name.clone(),
                                },
                                f.name.span,
                            ));
                        }
                    }
                }
                DeclKind::Enum { name, variants, .. } => {
                    if name.span.start <= byte_offset && byte_offset <= name.span.end {
                        return Some((SymbolTarget::Enum(d), name.span));
                    }
                    for (vidx, v) in variants.iter().enumerate() {
                        if v.name.span.start <= byte_offset && byte_offset <= v.name.span.end {
                            return Some((
                                SymbolTarget::Variant {
                                    enum_decl: d,
                                    variant_idx: vidx,
                                },
                                v.name.span,
                            ));
                        }
                    }
                }
                DeclKind::Global { binding, .. } => {
                    if binding.name.span.start <= byte_offset
                        && byte_offset <= binding.name.span.end
                        && let Some(&g) = sema.decl_global.get(&d)
                    {
                        return Some((SymbolTarget::Global(g), binding.name.span));
                    }
                }
                _ => {}
            },
        }
    }
    None
}

fn unwrap_inner_type(pool: &crate::types::TypePool, mut t: crate::types::TypeId) -> crate::types::TypeId {
    loop {
        match pool.get(t) {
            Type::Ptr { pointee, .. } | Type::Array { elem: pointee, .. } | Type::Slice { elem: pointee, .. } => {
                t = *pointee;
            }
            _ => return t,
        }
    }
}

/// Returns the definition `Span` for a `SymbolTarget`.
pub fn definition_span(
    ast: &AstPool,
    sema: &Sema,
    module_files: &HashMap<ModuleId, (FileId, std::path::PathBuf)>,
    target: &SymbolTarget,
) -> Option<Span> {
    match target {
        SymbolTarget::Local(l) => Some(sema.local(*l).span),
        SymbolTarget::Global(g) => Some(sema.global(*g).span),
        SymbolTarget::Func(f) => {
            let decl = sema.func(*f).decl?;
            Some(ast.decl(decl).name()?.span)
        }
        SymbolTarget::Struct(d) | SymbolTarget::Enum(d) => Some(ast.decl(*d).name()?.span),
        SymbolTarget::Field { struct_decl, field_name } => {
            let info = sema.structs.get(struct_decl)?;
            info.fields.iter().find(|f| &f.name == field_name).map(|f| f.span)
        }
        SymbolTarget::Variant { enum_decl, variant_idx } => {
            let info = sema.enums.get(enum_decl)?;
            info.variants.get(*variant_idx).map(|v| v.span)
        }
        SymbolTarget::Module(m) => {
            if let Some(first) = ast.module(*m).path.first() {
                let last = ast.module(*m).path.last().unwrap_or(first);
                return Some(first.span.to(last.span));
            }
            let (fid, _) = module_files.get(m)?;
            Some(Span::new(*fid, 0, 0))
        }
    }
}

/// Finds all reference spans (and optionally the definition span) for a `SymbolTarget` across all loaded modules.
pub fn find_all_references(
    ast: &AstPool,
    sema: &Sema,
    module_files: &HashMap<ModuleId, (FileId, std::path::PathBuf)>,
    target: &SymbolTarget,
    include_declaration: bool,
) -> Vec<Span> {
    let mut spans = Vec::new();
    if include_declaration
        && let Some(def) = definition_span(ast, sema, module_files, target)
    {
        spans.push(def);
    }

    // 1. Scan expressions
    for (i, ex) in ast.exprs.iter().enumerate() {
        let eid = ExprId(i as u32);
        let res = &sema.expr_res[i];
        match (target, res) {
            (SymbolTarget::Local(tl), Res::Local(rl)) if tl == rl => {
                spans.push(ex.span);
            }
            (SymbolTarget::Global(tg), Res::Global(rg)) if tg == rg => {
                let sp = match &ex.kind {
                    ExprKind::Field { name, .. } => name.span,
                    _ => ex.span,
                };
                spans.push(sp);
            }
            (SymbolTarget::Func(tf), Res::Func(rf)) if tf == rf => {
                let sp = match &ex.kind {
                    ExprKind::Field { name, .. } => name.span,
                    _ => ex.span,
                };
                spans.push(sp);
            }
            (SymbolTarget::Variant { enum_decl: ted, variant_idx: tv }, Res::EnumVariant(red, rv))
                if ted == red && tv == rv =>
            {
                let sp = match &ex.kind {
                    ExprKind::Field { name, .. } => name.span,
                    ExprKind::StructLit { ty, .. } => match &ast.ty(*ty).kind {
                        TypeExprKind::Named(path) => path.last().map(|p| p.span).unwrap_or(ex.span),
                        _ => ex.span,
                    },
                    _ => ex.span,
                };
                spans.push(sp);
            }
            _ => {}
        }

        // Method calls
        if let SymbolTarget::Func(tf) = target
            && let Some(mc) = sema.method_calls.get(&eid)
            && mc.func == *tf
            && let ExprKind::Call { callee, .. } = &ex.kind
            && let ExprKind::Field { name, .. } = &ast.expr(*callee).kind
        {
            spans.push(name.span);
        }

        // Struct fields in Field access or StructLit
        if let SymbolTarget::Field { struct_decl, field_name } = target {
            match &ex.kind {
                ExprKind::Field { base, name }
                    if &name.name == field_name
                        && !matches!(sema.expr_res[i], Res::Func(_) | Res::Global(_) | Res::EnumVariant(_, _))
                        && !sema.method_calls.values().any(|_| false) =>
                {
                    if sema.struct_of(sema.ty(*base)) == Some(*struct_decl) {
                        // Make sure this isn't a method call callee
                        let is_method = ast.exprs.iter().enumerate().any(|(ci, cex)| {
                            matches!(&cex.kind, ExprKind::Call { callee, .. } if *callee == eid)
                                && sema.method_calls.contains_key(&ExprId(ci as u32))
                        });
                        if !is_method {
                            spans.push(name.span);
                        }
                    }
                }
                ExprKind::StructLit { fields, .. }
                    if sema.struct_of(sema.ty(eid)) == Some(*struct_decl) =>
                {
                    for (fname, _) in fields {
                        if &fname.name == field_name {
                            spans.push(fname.span);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    // 2. Scan TypeExprs for Struct or Enum references
    if matches!(target, SymbolTarget::Struct(_) | SymbolTarget::Enum(_)) {
        for (i, texpr) in ast.types.iter().enumerate() {
            let teid = TypeExprId(i as u32);
            if let TypeExprKind::Named(path) = &texpr.kind
                && let Some(&tid) = sema.type_expr_ty.get(&teid)
            {
                let matches_target = match (target, sema.types.get(tid)) {
                    (SymbolTarget::Struct(sd), Type::Struct(td)) => sd == td,
                    (SymbolTarget::Enum(ed), Type::Enum(td)) => ed == td,
                    _ => false,
                };
                if matches_target && let Some(last) = path.last() {
                    spans.push(last.span);
                }
            }
        }
    }

    // 3. Scan Match arms for Enum variant patterns
    if let SymbolTarget::Variant { enum_decl, variant_idx } = target {
        for (s, bound_arms) in &sema.match_arms {
            if let StmtKind::Match { arms, .. } = &ast.stmt(*s).kind {
                for (arm, bpat) in arms.iter().zip(bound_arms.iter()) {
                    if let (PatKind::Variant { path, .. }, crate::binder::BoundPat::Variant { enum_decl: ed, variant_idx: vidx, .. }) = (&arm.pat, bpat)
                        && ed == enum_decl
                        && vidx == variant_idx
                        && let Some(last) = path.last()
                    {
                        spans.push(last.span);
                    }
                }
            }
        }
    }

    spans.sort_by_key(|s| (s.file_id.0, s.start, s.end));
    spans.dedup();
    spans
}
