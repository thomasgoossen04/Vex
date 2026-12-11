//! Compile-time attributes (`attribute`, `@Attr(...)`) and reflection (`@collect`, `@fields`).
//! Part of the binder: resolves attribute uses, checks their targets and arguments, and types the
//! reflection expressions. The C emitter turns `Sema::collected` / `Sema::reflects` into static arrays.

use super::*;

impl Binder<'_> {
    /// Pre-registers the empty `Attr.Entry` / `Attr.Field` struct before signature resolution so
    /// signatures declared earlier can reference it regardless of declaration order.
    pub(super) fn init_attribute_entry(&mut self, d: DeclId, target: &AttrTarget) {
        let kind = match target {
            AttrTarget::Any => AttrTargetKind::Any,
            AttrTarget::Struct => AttrTargetKind::Struct,
            AttrTarget::Fn(_) => AttrTargetKind::Fn(TypePool::ERROR),
        };
        let info = self.sema.structs[&d].clone();
        let span = self.decl_span(d);
        let entry_name = if kind == AttrTargetKind::Any { "Field" } else { "Entry" };
        let entry = self.synth_struct(entry_name, &format!("{}.{entry_name}", info.name), &format!("{}_{entry_name}", info.c_name), info.module, &[], span);
        let a = self.sema.attributes.get_mut(&d).unwrap();
        a.target = kind;
        a.entry = Some(entry);
    }

    /// Resolves the `for fn(...) -> R` / `for struct` target of an attribute and populates its entry struct
    /// (`Attr.Entry` for collectable attributes, `Attr.Field` for plain field attributes).
    pub(super) fn resolve_attribute_target(&mut self, d: DeclId, target: &AttrTarget) {
        let kind = match target {
            AttrTarget::Any => AttrTargetKind::Any,
            AttrTarget::Struct => AttrTargetKind::Struct,
            AttrTarget::Fn(te) => {
                let t = self.resolve_type(*te);
                if !matches!(self.sema.types.get(t), Type::Fn { .. } | Type::Error) {
                    self.err(Diagnostic::error("E0308", "attribute target must be a function type", self.ast.ty(*te).span, "expected `fn(...) -> R`"));
                }
                AttrTargetKind::Fn(t)
            }
        };
        let span = self.decl_span(d);
        let attr_ty = self.sema.types.intern(Type::Struct(d));
        let mut fields = vec![("attr", attr_ty), ("name", TypePool::STRING)];
        match kind {
            AttrTargetKind::Fn(ft) => fields.push(("func", ft)),
            AttrTargetKind::Struct => fields.extend([("size", TypePool::USIZE), ("align", TypePool::USIZE)]),
            AttrTargetKind::Any => fields.extend([("offset", TypePool::USIZE), ("size", TypePool::USIZE), ("type_name", TypePool::STRING)]),
        }
        let field_infos = fields.iter().map(|(n, t)| FieldInfo { name: (*n).into(), ty: *t, is_pub: true, span }).collect();
        let entry = self.sema.attributes[&d].entry.unwrap();
        self.sema.structs.get_mut(&entry).unwrap().fields = field_infos;
        self.sema.attributes.get_mut(&d).unwrap().target = kind;
    }

    pub(super) fn synth_struct(&mut self, ident: &str, name: &str, c_name: &str, module: ModuleId, fields: &[(&str, TypeId)], span: Span) -> DeclId {
        let decl = Decl {
            kind: DeclKind::Struct { name: Ident { name: ident.into(), span }, generics: Vec::new(), impls: Vec::new(), fields: Vec::new() },
            is_pub: true,
            attrs: Vec::new(),
            doc: None,
        };
        let d = self.reserve_decl(PendingDecl::Copy(decl));
        let fields = fields.iter().map(|(n, t)| FieldInfo { name: (*n).into(), ty: *t, is_pub: true, span }).collect();
        self.sema.structs.insert(d, StructInfo { name: name.into(), c_name: c_name.into(), module, is_pub: true, fields, generic: false, auto_pad: false });
        d
    }

    /// The built-in `FieldInfo { string name; usize offset; usize size; string type_name; }` returned by `@fields(T)`.
    pub(super) fn field_info_struct(&mut self, span: Span) -> DeclId {
        if let Some(d) = self.sema.field_info_decl {
            return d;
        }
        let fields = [("name", TypePool::STRING), ("offset", TypePool::USIZE), ("size", TypePool::USIZE), ("type_name", TypePool::STRING)];
        let d = self.synth_struct("FieldInfo", "FieldInfo", "vx_FieldInfo", self.module, &fields, span);
        self.sema.field_info_decl = Some(d);
        d
    }

    /// `Attr.Entry` / `Attr.Field` in type position.
    pub(super) fn attr_entry_type(&mut self, a: DeclId, name: &Ident) -> TypeId {
        let info = self.sema.attributes[&a].clone();
        let want = if info.target == AttrTargetKind::Any { "Field" } else { "Entry" };
        match info.entry {
            Some(e) if name.name == want => self.sema.types.intern(Type::Struct(e)),
            _ => {
                self.err(
                    Diagnostic::error("E0412", format!("attribute `{}` has no type `{}`", info.name, name.name), name.span, "not found")
                        .with_note(format!("the entry type of attribute `{}` is `{}.{want}`", info.name, info.name)),
                );
                TypePool::ERROR
            }
        }
    }

    pub(super) fn resolve_attr_path(&mut self, path: &[Ident]) -> Option<DeclId> {
        let span = path[0].span.to(path.last().unwrap().span);
        let item = match path.len() {
            1 => self.lookup_item(self.module, &path[0].name),
            2 => match self.lookup_item(self.module, &path[0].name) {
                Some(Item::Module(m)) => {
                    let it = self.lookup_item(m, &path[1].name);
                    if let Some(Item::Attr(a)) = it {
                        let is_pub = self.sema.attributes[&a].is_pub;
                        self.check_pub(is_pub, "attribute", &path[1], Some(a));
                    }
                    it
                }
                _ => None,
            },
            _ => None,
        };
        match item {
            Some(Item::Attr(a)) => Some(a),
            _ => {
                let name = path.iter().map(|i| i.name.as_str()).collect::<Vec<_>>().join(".");
                self.err(
                    Diagnostic::error("E0203", format!("cannot find attribute `{name}`"), span, "unknown attribute")
                        .with_help(format!("declare it with `attribute {} {{ ... }}`", path.last().unwrap().name)),
                );
                None
            }
        }
    }

    /// Checks `@Attr(args)` uses on a declaration and on its fields.
    pub(super) fn check_decl_attrs(&mut self, d: DeclId) {
        let decl = self.ast.decl(d).clone();
        let field_uses: Vec<(usize, AttrUse)> = match &decl.kind {
            DeclKind::Struct { fields, .. } => fields.iter().enumerate().flat_map(|(i, f)| f.attrs.iter().map(move |u| (i, u.clone()))).collect(),
            _ => Vec::new(),
        };
        if decl.attrs.is_empty() && field_uses.is_empty() {
            return;
        }
        self.scopes.clear();
        let mut bound = Vec::new();
        for u in &decl.attrs {
            if u.path.len() == 1 && u.path[0].name == "auto_pad" {
                if !u.args.is_empty() {
                    self.err(Diagnostic::error("E0061", "`@auto_pad` takes no arguments", u.span, "unexpected arguments"));
                }
                if !matches!(decl.kind, DeclKind::Struct { .. }) {
                    self.err(Diagnostic::error("E0840", "`@auto_pad` can only be attached to structs", u.span, "applies to structs only"));
                }
                continue;
            }
            if u.path.len() == 1 && u.path[0].name == "consumes" {
                self.check_consumes(d, &decl, u);
                continue;
            }
            if u.path.len() == 1 && matches!(u.path[0].name.as_str(), "noescape" | "escapes") {
                self.check_escape_pin(&decl, u);
                continue;
            }
            if u.path.len() == 1 && matches!(u.path[0].name.as_str(), "borrow" | "view") {
                let attr = u.path[0].name.as_str();
                if !u.args.is_empty() {
                    self.err(Diagnostic::error("E0061", format!("`@{attr}` takes no arguments"), u.span, "unexpected arguments"));
                }
                match &decl.kind {
                    DeclKind::Func { name, .. } => {
                        if let Some(&f) = self.sema.decl_func.get(&d) {
                            let finfo = self.sema.func(f);
                            if finfo.params.is_empty() || finfo.ret == TypePool::VOID {
                                self.err(Diagnostic::error(
                                    "E0840",
                                    format!("`@{attr}` function `{}` must take a receiver parameter and return a value", name.name),
                                    u.span,
                                    format!("invalid `@{attr}` signature"),
                                ));
                            }
                        }
                    }
                    _ => {
                        self.err(Diagnostic::error("E0840", format!("`@{attr}` can only be attached to functions"), u.span, "applies to functions only"));
                    }
                }
                continue;
            }
            let Some(a) = self.resolve_attr_path(&u.path) else { continue };
            let info = self.sema.attributes[&a].clone();
            let ok = match (&decl.kind, info.target) {
                (DeclKind::Func { .. }, AttrTargetKind::Any) => true,
                (DeclKind::Func { generics, name, .. }, AttrTargetKind::Fn(sig)) => {
                    let Some(&f) = self.sema.decl_func.get(&d) else { continue };
                    if !generics.is_empty() {
                        self.err(Diagnostic::error("E0840", format!("attribute `{}` cannot be attached to generic function `{}`", info.name, name.name), u.span, "generic functions have no single address"));
                        false
                    } else {
                        let finfo = self.sema.func(f).clone();
                        let params = finfo.params.iter().map(|p| p.ty).collect();
                        let fty = self.sema.types.intern(Type::Fn { params, ret: finfo.ret, nullable: false });
                        if fty != sig && !self.sema.types.is_lenient(sig) {
                            self.err(
                                Diagnostic::error("E0841", format!("function `{}` does not match the signature required by `@{}`", name.name, info.name), name.span, format!("this is `{}`", self.tn(fty)))
                                    .with_label(u.span, format!("requires `{}`", self.tn(sig))),
                            );
                            false
                        } else {
                            true
                        }
                    }
                }
                (DeclKind::Struct { generics, .. }, AttrTargetKind::Struct | AttrTargetKind::Any) => {
                    if !generics.is_empty() && info.target == AttrTargetKind::Struct {
                        self.err(Diagnostic::error("E0840", format!("attribute `{}` cannot be attached to a generic struct", info.name), u.span, "generic structs have no single layout"));
                        false
                    } else {
                        true
                    }
                }
                (_, target) => {
                    let what = match target {
                        AttrTargetKind::Fn(_) => "functions",
                        AttrTargetKind::Struct => "structs",
                        AttrTargetKind::Any => "functions, structs and fields",
                    };
                    self.err(Diagnostic::error("E0840", format!("attribute `{}` cannot be attached here", info.name), u.span, format!("`@{}` applies to {what}", info.name)));
                    false
                }
            };
            if let Some(b) = self.bind_attr_args(a, u)
                && ok
            {
                bound.push(b);
            }
        }
        if !bound.is_empty() {
            self.sema.decl_attrs.insert(d, bound);
        }
        for (i, u) in field_uses {
            if u.path.len() == 1 && u.path[0].name == "auto_pad" {
                if !u.args.is_empty() {
                    self.err(Diagnostic::error("E0061", "`@auto_pad` takes no arguments", u.span, "unexpected arguments"));
                }
                if !matches!(decl.kind, DeclKind::Struct { .. }) {
                    self.err(Diagnostic::error("E0840", "`@auto_pad` can only be attached to structs", u.span, "applies to structs only"));
                }
                continue;
            }
            if u.path.len() == 1 && matches!(u.path[0].name.as_str(), "borrow" | "view" | "consumes" | "noescape" | "escapes") {
                self.err(Diagnostic::error("E0840", format!("`@{}` can only be attached to functions", u.path[0].name), u.span, "applies to functions only"));
                continue;
            }
            let Some(a) = self.resolve_attr_path(&u.path) else { continue };
            let info = self.sema.attributes[&a].clone();
            if info.target != AttrTargetKind::Any {
                self.err(
                    Diagnostic::error("E0840", format!("attribute `{}` cannot be attached to a field", info.name), u.span, "only plain attributes (without `for`) apply to fields")
                        .with_help(format!("declare a separate `attribute {}Field {{ ... }}` for fields", info.name)),
                );
                continue;
            }
            if let Some(b) = self.bind_attr_args(a, &u) {
                self.sema.field_attrs.entry((d, i)).or_default().push(b);
            }
        }
    }

    /// `@consumes` / `@consumes("param")` on a function: at most one string argument naming a parameter that
    /// holds a pointer, slice or interface.
    fn check_consumes(&mut self, d: DeclId, decl: &Decl, u: &AttrUse) {
        let DeclKind::Func { params, .. } = &decl.kind else {
            self.err(Diagnostic::error("E0840", "`@consumes` can only be attached to functions", u.span, "applies to functions only"));
            return;
        };
        if u.args.len() > 1 || u.args.first().is_some_and(|(n, e)| n.is_some() || !matches!(self.ast.expr(*e).kind, ExprKind::Str(_))) {
            self.err(Diagnostic::error("E0061", "`@consumes` takes at most one argument, the parameter name as a string", u.span, "expected `@consumes` or `@consumes(\"name\")`"));
            return;
        }
        let idx = match u.args.first().map(|(_, e)| &self.ast.expr(*e).kind) {
            Some(ExprKind::Str(name)) => params.iter().position(|p| p.binding.name.name.as_bytes() == name.as_slice()),
            _ => (!params.is_empty()).then_some(0),
        };
        let Some(idx) = idx else {
            self.err(Diagnostic::error("E0840", "`@consumes` names no parameter of this function", u.span, "no such parameter"));
            return;
        };
        let p = &params[idx];
        let Some(ty) = self.sema.decl_func.get(&d).and_then(|&f| self.sema.func(f).params.get(idx)).map(|p| p.ty) else { return };
        if !matches!(self.sema.types.get(ty), Type::Ptr { .. } | Type::Slice { .. } | Type::Iface { .. } | Type::Param(_) | Type::Error) {
            self.err(Diagnostic::error("E0840", format!("`@consumes` parameter `{}` must be a pointer, slice or interface", p.binding.name.name), u.span, "nothing to free"));
        }
    }

    /// `@noescape` / `@escapes` with optional string arguments naming parameters (none: every parameter); a
    /// parameter may not be pinned both ways.
    fn check_escape_pin(&mut self, decl: &Decl, u: &AttrUse) {
        let attr = u.path[0].name.as_str();
        let DeclKind::Func { params, .. } = &decl.kind else {
            self.err(Diagnostic::error("E0840", format!("`@{attr}` can only be attached to functions"), u.span, "applies to functions only"));
            return;
        };
        for (n, e) in &u.args {
            let ExprKind::Str(name) = &self.ast.expr(*e).kind else {
                self.err(Diagnostic::error("E0061", format!("`@{attr}` takes parameter names as strings"), u.span, format!("expected `@{attr}` or `@{attr}(\"name\", ...)`")));
                return;
            };
            if n.is_some() || !params.iter().any(|p| p.binding.name.name.as_bytes() == name.as_slice()) {
                self.err(Diagnostic::error("E0840", format!("`@{attr}` names no parameter of this function"), self.ast.expr(*e).span, "no such parameter"));
            }
        }
        let other = if attr == "noescape" { "escapes" } else { "noescape" };
        let pinned = |v: &AttrUse| self.ast.pinned_param_names(v, params.iter().map(|p| p.binding.name.name.as_str()));
        if let Some(o) = decl.attrs.iter().find(|v| v.path.len() == 1 && v.path[0].name == other)
            && attr == "noescape"
        {
            let mine = pinned(u);
            if let Some(both) = pinned(o).into_iter().find(|n| mine.contains(n)) {
                self.err(Diagnostic::error("E0840", format!("parameter `{both}` is both `@noescape` and `@escapes`"), u.span, "conflicting attributes").with_label(o.span, "also pinned here"));
            }
        }
    }

    /// Type-checks attribute arguments (positional in field order, or `name: value`); all must be constants.
    fn bind_attr_args(&mut self, a: DeclId, u: &AttrUse) -> Option<BoundAttr> {
        let fields = self.sema.structs[&a].fields.clone();
        let aname = self.sema.attributes[&a].name.clone();
        let mut out: Vec<(usize, ExprId)> = Vec::new();
        let mut next_pos = 0usize;
        let mut ok = true;
        for (name, value) in &u.args {
            let idx = match name {
                Some(n) => match fields.iter().position(|f| f.name == n.name) {
                    Some(i) => i,
                    None => {
                        self.expr(*value, None);
                        self.err(Diagnostic::error("E0560", format!("attribute `{aname}` has no field named `{}`", n.name), n.span, "unknown field"));
                        ok = false;
                        continue;
                    }
                },
                None => {
                    let i = next_pos;
                    next_pos += 1;
                    if i >= fields.len() {
                        self.expr(*value, None);
                        self.err(Diagnostic::error(
                            "E0061",
                            format!("attribute `{aname}` has {} field{} but more arguments were supplied", fields.len(), if fields.len() == 1 { "" } else { "s" }),
                            self.ast.expr(*value).span,
                            "unexpected argument",
                        ));
                        ok = false;
                        continue;
                    }
                    i
                }
            };
            if out.iter().any(|(j, _)| *j == idx) {
                self.err(Diagnostic::error("E0062", format!("field `{}` specified more than once", fields[idx].name), self.ast.expr(*value).span, "used more than once"));
                ok = false;
                continue;
            }
            self.coerce(*value, fields[idx].ty);
            if !self.is_const_expr(*value) {
                self.err(Diagnostic::error("E0015", "attribute arguments must be constant expressions", self.ast.expr(*value).span, "not a compile-time constant"));
                ok = false;
            }
            out.push((idx, *value));
        }
        ok.then_some(BoundAttr { attr: a, args: out })
    }

    /// `@collect(Attr)`: every function / struct tagged with `Attr` as a `Attr.Entry[]` slice.
    pub(super) fn collect_expr(&mut self, e: ExprId, path: &[Ident]) -> TypeId {
        let Some(a) = self.resolve_attr_path(path) else { return TypePool::ERROR };
        let info = self.sema.attributes[&a].clone();
        if info.target == AttrTargetKind::Any {
            self.err(
                Diagnostic::error("E0842", format!("`@collect` needs an attribute declared `for fn(...)` or `for struct`, but `{}` has no target", info.name), self.ast.expr(e).span, "not collectable")
                    .with_help(format!("declare it as `attribute {} for fn(...) -> R {{ ... }}` or `attribute {} for struct {{ ... }}`", info.name, info.name)),
            );
            return TypePool::ERROR;
        }
        let Some(entry) = info.entry else { return TypePool::ERROR };
        self.sema.reflects.insert(e, Reflect::Collect { attr: a });
        let et = self.sema.types.intern(Type::Struct(entry));
        self.sema.types.slice(et, false)
    }

    /// `@fields(T)` → `FieldInfo[]`; `@fields(T, Attr)` → `Attr.Field[]` for the fields tagged `@Attr`.
    pub(super) fn fields_expr(&mut self, e: ExprId, ty: TypeExprId, attr: Option<&[Ident]>) -> TypeId {
        let t = self.resolve_type(ty);
        let span = self.ast.expr(e).span;
        let strukt = match self.sema.types.get(t) {
            Type::Struct(d) if !self.sema.structs[d].generic => *d,
            Type::Error => return TypePool::ERROR,
            _ => {
                self.err(Diagnostic::error("E0842", format!("`@fields` requires a struct type, found `{}`", self.tn(t)), self.ast.ty(ty).span, "not a struct"));
                return TypePool::ERROR;
            }
        };
        let (attr, entry) = match attr {
            Some(path) => {
                let Some(a) = self.resolve_attr_path(path) else { return TypePool::ERROR };
                let info = self.sema.attributes[&a].clone();
                if info.target != AttrTargetKind::Any {
                    self.err(Diagnostic::error("E0842", format!("attribute `{}` cannot be attached to fields, so `@fields` cannot select by it", info.name), span, "not a field attribute"));
                    return TypePool::ERROR;
                }
                (Some(a), info.entry.unwrap())
            }
            None => (None, self.field_info_struct(span)),
        };
        self.sema.reflects.insert(e, Reflect::Fields { strukt, attr });
        let et = self.sema.types.intern(Type::Struct(entry));
        self.sema.types.slice(et, false)
    }

    /// Records, per collectable attribute, the tagged items in module and source order.
    pub(super) fn finish_reflection(&mut self) {
        for mi in 0..self.ast.modules.len() {
            for &d in &self.ast.module(ModuleId(mi as u32)).decls {
                let Some(uses) = self.sema.decl_attrs.get(&d) else { continue };
                for (i, b) in uses.iter().enumerate() {
                    if self.sema.attributes[&b.attr].target != AttrTargetKind::Any {
                        self.sema.collected.entry(b.attr).or_default().push((d, i));
                    }
                }
            }
        }
    }
}
