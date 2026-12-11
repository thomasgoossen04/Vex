//! User generics (monomorphization), interfaces (conformance, interface and bound method calls) and
//! function pointers. Part of the binder: everything here is name resolution and type checking.

use super::*;

impl Binder<'_> {
    pub(super) fn register_type_params(&mut self, d: DeclId, generics: &[GenericParam]) {
        if generics.is_empty() {
            return;
        }
        let mut idxs = Vec::new();
        for (i, g) in generics.iter().enumerate() {
            if generics[..i].iter().any(|p| p.name.name == g.name.name) {
                self.err(Diagnostic::error("E0403", format!("the type parameter `{}` is declared twice", g.name.name), g.name.span, "already used"));
            }
            idxs.push(self.sema.type_params.len() as u32);
            self.sema.type_params.push(TypeParamInfo { name: g.name.name.clone(), owner: d, bounds: Vec::new(), ops: OpBound::None, plain: false });
        }
        self.sema.generic_params.insert(d, idxs);
    }

    pub(super) fn resolve_bounds(&mut self, d: DeclId) {
        let Some(idxs) = self.sema.generic_params.get(&d).cloned() else { return };
        let generics = self.ast.generics(d).to_vec();
        for (g, idx) in generics.iter().zip(idxs) {
            for path in &g.bounds {
                if path.len() == 1
                    && let Some(ob) = OpBound::from_name(&path[0].name)
                {
                    let info = &mut self.sema.type_params[idx as usize];
                    info.ops = info.ops.max(ob);
                    continue;
                }
                if path.len() == 1 && path[0].name == "plain" {
                    self.sema.type_params[idx as usize].plain = true;
                    continue;
                }
                if let Some(i) = self.resolve_iface_path(path) {
                    self.sema.type_params[idx as usize].bounds.push(i);
                }
            }
        }
    }

    pub(super) fn resolve_iface_path(&mut self, path: &[Ident]) -> Option<DeclId> {
        let span = path[0].span.to(path.last().unwrap().span);
        let item = match path.len() {
            1 => self.lookup_item(self.module, &path[0].name),
            2 => match self.lookup_item(self.module, &path[0].name) {
                Some(Item::Module(m)) => self.lookup_item(m, &path[1].name),
                _ => None,
            },
            _ => None,
        };
        match item {
            Some(Item::Iface(i)) => {
                if path.len() == 2 {
                    let is_pub = self.sema.ifaces[&i].is_pub;
                    self.check_pub(is_pub, "interface", &path[1], Some(i));
                }
                Some(i)
            }
            Some(_) => {
                self.err(Diagnostic::error("E0404", format!("expected interface, found `{}`", path.last().unwrap().name), span, "not an interface"));
                None
            }
            None => {
                self.err(Diagnostic::error("E0412", format!("cannot find interface `{}` in this scope", path.last().unwrap().name), span, "not found"));
                None
            }
        }
    }

    /// Type environment for checking a generic definition: each parameter name maps to its `Type::Param`.
    pub(super) fn env_for(&mut self, d: DeclId) -> Vec<(String, TypeId)> {
        let Some(idxs) = self.sema.generic_params.get(&d).cloned() else { return Vec::new() };
        idxs.into_iter().map(|i| (self.sema.type_params[i as usize].name.clone(), self.sema.types.intern(Type::Param(i)))).collect()
    }

    fn param_names(&self, d: DeclId) -> Vec<String> {
        self.sema.generic_params.get(&d).map(|v| v.iter().map(|i| self.sema.type_params[*i as usize].name.clone()).collect()).unwrap_or_default()
    }

    pub(super) fn missing_type_args(&mut self, d: DeclId, name: &Ident) -> TypeId {
        let params = self.param_names(d).join(", ");
        self.err(
            Diagnostic::error("E0107", format!("missing type arguments for generic type `{}`", name.name), name.span, format!("expected `{}<{params}>`", name.name))
                .with_help(format!("write the type arguments, e.g. `{}<int>`", name.name)),
        );
        TypePool::ERROR
    }

    /// `Name<A, B>` / `mod.Name<A>` for a user generic struct or enum.
    pub(super) fn resolve_generic_type(&mut self, path: &[Ident], args: &[TypeExprId], span: Span) -> TypeId {
        let last = path.last().unwrap();
        let item = match path.len() {
            1 => self.lookup_item(self.module, &last.name),
            2 => match self.lookup_item(self.module, &path[0].name) {
                Some(Item::Module(m)) => {
                    let it = self.lookup_item(m, &last.name);
                    if let Some(i @ (Item::Struct(_) | Item::Enum(_))) = it {
                        let (is_pub, what, decl) = self.item_vis_info(i);
                        self.check_pub(is_pub, what, last, decl);
                    }
                    it
                }
                _ => None,
            },
            _ => None,
        };
        let origin = match item {
            Some(Item::Struct(d) | Item::Enum(d)) if self.sema.generic_params.contains_key(&d) => d,
            Some(Item::Struct(_) | Item::Enum(_)) => {
                self.err(Diagnostic::error("E0107", format!("type `{}` is not generic", last.name), span, "unexpected type arguments"));
                return TypePool::ERROR;
            }
            _ => {
                self.err(Diagnostic::error("E0412", format!("cannot find generic type `{}` in this scope", last.name), last.span, "not found in this scope"));
                return TypePool::ERROR;
            }
        };
        let own = self.sema.generic_params[&origin].clone();
        if args.len() != own.len() {
            self.err(Diagnostic::error(
                "E0107",
                format!("`{}` takes {} type argument{} but {} were supplied", last.name, own.len(), if own.len() == 1 { "" } else { "s" }, args.len()),
                span,
                format!("expected `{}<{}>`", last.name, self.param_names(origin).join(", ")),
            ));
            return TypePool::ERROR;
        }
        let mut targs = Vec::new();
        for (a, p) in args.iter().zip(own) {
            let t = self.resolve_type(*a);
            if t == TypePool::ERROR {
                return TypePool::ERROR;
            }
            if t == TypePool::VOID {
                self.err(Diagnostic::error("E0277", "type arguments cannot be `void`", self.ast.ty(*a).span, "invalid type argument"));
                return TypePool::ERROR;
            }
            if self.defer_bounds {
                self.pending_bounds.push((t, p, self.ast.ty(*a).span));
            } else if !self.check_bound(t, p, self.ast.ty(*a).span) {
                return TypePool::ERROR;
            }
            targs.push(t);
        }
        let inst = self.instantiate_type(origin, targs);
        self.decl_type(inst)
    }

    pub(super) fn decl_type(&mut self, d: DeclId) -> TypeId {
        if self.sema.enums.contains_key(&d) { self.sema.types.intern(Type::Enum(d)) } else { self.sema.types.intern(Type::Struct(d)) }
    }

    /// Returns the instance of generic struct/enum `origin` for `args`, creating it (fields resolved with the
    /// arguments substituted) on first use. Instances whose arguments still mention type parameters are
    /// "abstract": they type-check generic bodies but are never emitted.
    pub(super) fn instantiate_type(&mut self, origin: DeclId, args: Vec<TypeId>) -> DeclId {
        if let Some(&d) = self.sema.insts.get(&(origin, args.clone())) {
            return d;
        }
        let decl = self.ast.decl(origin).clone();
        let d = self.reserve_decl(PendingDecl::Copy(decl.clone()));
        self.sema.insts.insert((origin, args.clone()), d);
        self.sema.inst_of.insert(d, Inst { origin, args: args.clone() });
        let is_abstract = args.iter().any(|a| self.sema.has_param(*a));
        let arg_names = args.iter().map(|a| self.tn(*a)).collect::<Vec<_>>().join(", ");
        let mangled = args.iter().map(|a| self.mangle(*a)).collect::<Vec<_>>().join("_");
        let saved_module = self.module;
        let saved_env = std::mem::take(&mut self.type_env);
        let names = self.param_names(origin);
        self.type_env = names.into_iter().zip(args.iter().copied()).collect();
        // Errors in field types are reported once on the generic definition.
        let diag_len = self.diags.list.len();
        match &decl.kind {
            DeclKind::Struct { fields, .. } => {
                let base = self.sema.structs[&origin].clone();
                self.module = base.module;
                self.sema.structs.insert(
                    d,
                    StructInfo {
                        name: format!("{}<{arg_names}>", base.name),
                        c_name: format!("{}__{mangled}", base.c_name),
                        module: base.module,
                        is_pub: base.is_pub,
                        fields: Vec::new(),
                        generic: is_abstract,
                        auto_pad: base.auto_pad,
                    },
                );
                let infos = self.struct_fields(fields, "struct");
                self.sema.structs.get_mut(&d).unwrap().fields = infos;
            }
            DeclKind::Enum { name, variants, .. } => {
                let base = self.sema.enums[&origin].clone();
                self.module = base.module;
                let c_name = format!("{}__{mangled}", base.c_name);
                self.sema.enums.insert(
                    d,
                    EnumInfo {
                        name: format!("{}<{arg_names}>", base.name),
                        c_name: c_name.clone(),
                        module: base.module,
                        is_pub: base.is_pub,
                        is_tagged: base.is_tagged,
                        variants: Vec::new(),
                        generic: is_abstract,
                    },
                );
                let vinfos = self.enum_variants(&c_name, base.is_tagged, name, variants);
                self.sema.enums.get_mut(&d).unwrap().variants = vinfos;
            }
            _ => {}
        }
        self.diags.list.truncate(diag_len);
        self.module = saved_module;
        self.type_env = saved_env;
        d
    }

    /// C-identifier-safe spelling of a type, used to name generic instances (`game_max__int`).
    pub(super) fn mangle(&self, t: TypeId) -> String {
        match self.sema.types.get(t) {
            Type::Int(k) => k.vex_name().into(),
            Type::F32 => "f32".into(),
            Type::F64 => "f64".into(),
            Type::Bool => "bool".into(),
            Type::CChar => "char".into(),
            Type::String => "string".into(),
            Type::Void => "void".into(),
            Type::Arena => "Arena".into(),
            Type::Ptr { pointee, mutable, nullable } => {
                format!("{}{}ptr_{}", if *mutable { "m" } else { "" }, if *nullable { "n" } else { "" }, self.mangle(*pointee))
            }
            Type::Array { elem, len } => format!("arr{len}_{}", self.mangle(*elem)),
            Type::Slice { elem, mutable } => format!("{}slice_{}", if *mutable { "m" } else { "" }, self.mangle(*elem)),
            Type::Atomic(e) => format!("atomic_{}", self.mangle(*e)),
            Type::Mutex(e) => format!("Mutex_{}", self.mangle(*e)),
            Type::Job(e) => format!("Job_{}", self.mangle(*e)),
            Type::Simd { elem, lanes } => self.sema.types.simd_vex_name(*elem, *lanes),
            Type::Struct(d) => self.sema.structs[d].c_name.clone(),
            Type::Enum(d) => self.sema.enums[d].c_name.clone(),
            Type::Distinct(d) => self.sema.distincts[d].c_name.clone(),
            Type::Iface { decl, mutable, nullable } => {
                format!("{}{}{}", if *mutable { "m" } else { "" }, if *nullable { "n" } else { "" }, self.sema.ifaces[decl].c_name)
            }
            Type::Fn { .. } => format!("fn{}", t.0),
            Type::CNamed(n) => n.replace(' ', "_"),
            Type::CppRecord { header, record } => format!("cppr_{header}_{record}"),
            Type::CppEnum { header, enum_idx } => format!("cppe_{header}_{enum_idx}"),
            Type::Param(i) => format!("P{i}"),
            Type::Error | Type::Null | Type::CUnknown => "x".into(),
        }
    }

    /// Replaces type parameters in `t` according to `map`, instantiating generic structs/enums as needed.
    pub(super) fn subst(&mut self, t: TypeId, map: &HashMap<u32, TypeId>) -> TypeId {
        if map.is_empty() {
            return t;
        }
        match self.sema.types.get(t).clone() {
            Type::Param(p) => map.get(&p).copied().unwrap_or(t),
            Type::Ptr { pointee, mutable, nullable } => {
                let p = self.subst(pointee, map);
                self.sema.types.ptr(p, mutable, nullable)
            }
            Type::Array { elem, len } => {
                let e = self.subst(elem, map);
                self.sema.types.array(e, len)
            }
            Type::Slice { elem, mutable } => {
                let e = self.subst(elem, map);
                self.sema.types.slice(e, mutable)
            }
            Type::Atomic(e) => {
                let e = self.subst(e, map);
                self.sema.types.intern(Type::Atomic(e))
            }
            Type::Mutex(e) => {
                let e = self.subst(e, map);
                self.sema.types.intern(Type::Mutex(e))
            }
            Type::Job(e) => {
                let e = self.subst(e, map);
                self.sema.types.intern(Type::Job(e))
            }
            Type::Fn { params, ret, nullable } => {
                let params = params.iter().map(|p| self.subst(*p, map)).collect();
                let ret = self.subst(ret, map);
                self.sema.types.intern(Type::Fn { params, ret, nullable })
            }
            Type::Struct(d) | Type::Enum(d) if self.sema.inst_of.contains_key(&d) => {
                let inst = self.sema.inst_of[&d].clone();
                let args = inst.args.iter().map(|a| self.subst(*a, map)).collect();
                let nd = self.instantiate_type(inst.origin, args);
                self.decl_type(nd)
            }
            _ => t,
        }
    }

    /// Structural matching of a generic parameter type against an argument type, binding `own` parameters.
    pub(super) fn unify(&self, pat: TypeId, actual: TypeId, own: &[u32], map: &mut HashMap<u32, TypeId>) {
        if pat == actual {
            return;
        }
        let types = &self.sema.types;
        match (types.get(pat), types.get(actual)) {
            (Type::Param(p), a) if own.contains(p) => {
                if !map.contains_key(p) && !matches!(a, Type::Null | Type::Error | Type::CUnknown | Type::Void) {
                    map.insert(*p, actual);
                }
            }
            (Type::Ptr { pointee: a, .. }, Type::Ptr { pointee: b, .. })
            | (Type::Slice { elem: a, .. }, Type::Slice { elem: b, .. } | Type::Array { elem: b, .. })
            | (Type::Array { elem: a, .. }, Type::Array { elem: b, .. })
            | (Type::Atomic(a), Type::Atomic(b))
            | (Type::Mutex(a), Type::Mutex(b))
            | (Type::Job(a), Type::Job(b)) => self.unify(*a, *b, own, map),
            (Type::Slice { elem: a, .. }, Type::Ptr { pointee: b, .. }) => {
                if let Type::Array { elem: eb, .. } = types.get(*b) {
                    self.unify(*a, *eb, own, map);
                }
            }
            (Type::Fn { params: pa, ret: ra, .. }, Type::Fn { params: pb, ret: rb, .. }) if pa.len() == pb.len() => {
                for (a, b) in pa.iter().zip(pb) {
                    self.unify(*a, *b, own, map);
                }
                self.unify(*ra, *rb, own, map);
            }
            (Type::Struct(a) | Type::Enum(a), Type::Struct(b) | Type::Enum(b)) => {
                if let (Some(ia), Some(ib)) = (self.sema.inst_of.get(a), self.sema.inst_of.get(b))
                    && ia.origin == ib.origin
                {
                    for (x, y) in ia.args.iter().zip(&ib.args) {
                        self.unify(*x, *y, own, map);
                    }
                }
            }
            _ => {}
        }
    }

    /// Does type `t` satisfy interface `iface` as a generic argument?
    fn satisfies(&self, t: TypeId, iface: DeclId) -> bool {
        match self.sema.types.get(t) {
            Type::Struct(sd) => self.sema.impls.get(sd).is_some_and(|v| v.iter().any(|i| i.iface == iface)),
            Type::Iface { decl, nullable: false, .. } => *decl == iface,
            Type::Param(q) => self.sema.type_params[*q as usize].bounds.contains(&iface),
            Type::Error => true,
            _ => false,
        }
    }

    /// Can a pointer to `pointee` be converted to interface `iface`?
    pub(super) fn implements(&self, pointee: TypeId, iface: DeclId) -> bool {
        matches!(self.sema.types.get(pointee), Type::Struct(_) | Type::Param(_)) && self.satisfies(pointee, iface)
    }

    /// Reports E0830 if a type argument does not satisfy the parameter's interface bounds or operator bound (only
    /// primitives satisfy eq/ord/num).
    /// Operator bound of a type parameter type (`OpBound::None` for anything else).
    pub(super) fn param_ops(&self, t: TypeId) -> OpBound {
        match self.sema.types.get(t) {
            Type::Param(p) => self.sema.type_params[*p as usize].ops,
            _ => OpBound::None,
        }
    }

    /// Strongest operator bound a concrete type argument satisfies.
    fn ops_of(&self, t: TypeId) -> OpBound {
        match self.sema.types.get(t) {
            Type::Int(_) | Type::F32 | Type::F64 => OpBound::Num,
            Type::CChar => OpBound::Ord,
            Type::Bool | Type::String | Type::Ptr { .. } => OpBound::Eq,
            Type::Enum(d) if !self.sema.enums[d].is_tagged => OpBound::Eq,
            Type::Distinct(_) => self.ops_of(self.sema.underlying(t)),
            Type::Struct(_) if self.sema.is_eq(t) => OpBound::Eq,
            Type::Param(p) => self.sema.type_params[*p as usize].ops,
            Type::Error => OpBound::Num,
            _ => OpBound::None,
        }
    }

    /// Binary operator where an operand is a type parameter: both sides must be the same `T`, and the
    /// operator must be allowed by its `eq` / `ord` / `num` bound.
    pub(super) fn param_binary(&mut self, op: BinOp, lt: TypeId, rt: TypeId, lhs: ExprId, rhs: ExprId, span: Span) -> TypeId {
        let result = if op.is_comparison() { TypePool::BOOL } else { lt };
        if lt != rt {
            self.err(
                Diagnostic::error("E0369", format!("cannot apply `{}` to `{}` and `{}`", op.symbol(), self.tn(lt), self.tn(rt)), span, "operands must have the same type")
                    .with_label(self.ast.expr(lhs).span, format!("`{}`", self.tn(lt)))
                    .with_label(self.ast.expr(rhs).span, format!("`{}`", self.tn(rt)))
                    .with_help("generic operators need both operands of the same type parameter; only the literals `0` and `1` adapt to it"),
            );
            return result;
        }
        let need = match op {
            BinOp::Eq | BinOp::Ne => OpBound::Eq,
            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => OpBound::Ord,
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem => OpBound::Num,
            _ => {
                self.err(Diagnostic::error("E0369", format!("operator `{}` is not available on generic type `{}`", op.symbol(), self.tn(lt)), span, "not supported in generics"));
                return result;
            }
        };
        let have = self.param_ops(lt);
        if have < need {
            let name = self.tn(lt);
            self.err(
                Diagnostic::error("E0369", format!("cannot apply `{}` to `{name}` and `{name}`", op.symbol()), span, format!("`{name}` has no `{}` bound", need.name()))
                    .with_help(format!("add the bound to the type parameter, e.g. `<{name}: {}>`", need.name())),
            );
        }
        result
    }

    /// Whether every byte pattern of the right size is a valid value of `t` and the value holds no pointer
    /// (the `plain` bound): integers, floats, `char`, SIMD vectors, distinct types of those, and arrays and
    /// structs of plain types.
    pub(super) fn is_plain(&self, t: TypeId) -> bool {
        self.plain_depth(t, 0)
    }

    fn plain_depth(&self, t: TypeId, depth: u32) -> bool {
        if depth > 32 {
            return false;
        }
        match self.sema.types.get(t) {
            Type::Int(_) | Type::F32 | Type::F64 | Type::CChar | Type::Simd { .. } | Type::Error => true,
            Type::Distinct(_) => self.plain_depth(self.sema.underlying(t), depth + 1),
            Type::Array { elem, .. } => self.plain_depth(*elem, depth + 1),
            Type::Struct(d) => self.sema.structs.get(d).is_some_and(|s| !s.fields.is_empty() && s.fields.iter().all(|f| self.plain_depth(f.ty, depth + 1))),
            Type::Param(p) => {
                let info = &self.sema.type_params[*p as usize];
                info.plain || info.ops >= OpBound::Ord
            }
            _ => false,
        }
    }

    pub(super) fn check_bound(&mut self, t: TypeId, p: u32, span: Span) -> bool {
        let info = self.sema.type_params[p as usize].clone();
        let mut ok = true;
        if info.plain && !self.is_plain(t) {
            ok = false;
            self.err(
                Diagnostic::error("E0830", format!("type `{}` does not satisfy the bound `plain`", self.tn(t)), span, format!("required by the bound `{}: plain`", info.name))
                    .with_note("`plain` is satisfied by integers, floats, `char`, SIMD vectors, and arrays and structs whose fields are all `plain`"),
            );
        }
        if info.ops != OpBound::None && self.ops_of(t) < info.ops {
            ok = false;
            let what = match info.ops {
                OpBound::Num => "integer and float types",
                OpBound::Ord => "integer, float and `char` types",
                _ => "numbers, `bool`, `char`, `string`, simple enums, handles and pointers",
            };
            self.err(
                Diagnostic::error("E0830", format!("type `{}` does not satisfy the bound `{}`", self.tn(t), info.ops.name()), span, format!("required by the bound `{}: {}`", info.name, info.ops.name()))
                    .with_note(format!("`{}` is satisfied by {what}", info.ops.name())),
            );
        }
        for b in info.bounds {
            if !self.satisfies(t, b) {
                ok = false;
                let iname = self.sema.ifaces[&b].name.clone();
                let mut d = Diagnostic::error(
                    "E0830",
                    format!("type `{}` does not implement interface `{iname}`", self.tn(t)),
                    span,
                    format!("required by the bound `{}: {iname}`", info.name),
                );
                if let Type::Struct(_) = self.sema.types.get(t) {
                    d = d.with_help(format!("declare the conformance: `struct {} : {iname} {{ ... }}`", self.tn(t)));
                }
                self.err(d);
            }
        }
        ok
    }

    /// Call of a generic function: infers (or takes explicit) type arguments, checks bounds, and calls the
    /// monomorphized instance when all arguments are concrete. Inference sources, in priority order: explicit
    /// type arguments, the receiver, non-literal arguments, the `expected` type of the call (return type vs.
    /// e.g. the enclosing function's return type or a variable's declared type), then literal arguments.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn generic_call(
        &mut self,
        e: ExprId,
        callee: ExprId,
        f: FuncId,
        type_args: &[TypeExprId],
        args: &[ExprId],
        method_recv: Option<TypeId>,
        expected: Option<TypeId>,
    ) -> TypeId {
        let finfo = self.sema.func(f).clone();
        let od = finfo.decl.unwrap();
        let own = self.sema.generic_params[&od].clone();
        let span = self.ast.expr(e).span;
        let mut map: HashMap<u32, TypeId> = HashMap::new();
        let params: Vec<ParamInfo> = if method_recv.is_some() { finfo.params[1..].to_vec() } else { finfo.params.clone() };
        if !type_args.is_empty() {
            if type_args.len() != own.len() {
                let tspan = self.ast.ty(type_args[0]).span.to(self.ast.ty(*type_args.last().unwrap()).span);
                self.err(Diagnostic::error(
                    "E0107",
                    format!("function `{}` takes {} type argument{} but {} were supplied", finfo.name, own.len(), if own.len() == 1 { "" } else { "s" }, type_args.len()),
                    tspan,
                    "wrong number of type arguments",
                ));
            }
            for (ta, p) in type_args.iter().zip(&own) {
                let t = self.resolve_type(*ta);
                map.insert(*p, t);
            }
        }
        if let Some(rt) = method_recv {
            let self_ty = finfo.params[0].ty;
            let pat = match (self.sema.types.pointee(self_ty), self.sema.types.pointee(rt)) {
                (Some((p, _, _)), None) => (p, rt),
                (None, Some((r, _, _))) => (self_ty, r),
                _ => (self_ty, rt),
            };
            self.unify(pat.0, pat.1, &own, &mut map);
        }
        if args.len() != params.len() {
            let mut d = Diagnostic::error(
                "E0061",
                format!("function `{}` takes {} argument{} but {} {} supplied", finfo.name, params.len(), if params.len() == 1 { "" } else { "s" }, args.len(), if args.len() == 1 { "was" } else { "were" }),
                span,
                format!("expected {} argument{}", params.len(), if params.len() == 1 { "" } else { "s" }),
            );
            d = d.with_label(self.decl_span(od), "function defined here");
            self.err(d);
        }
        // Infer from non-literal arguments first, then let literals fill in what is still unknown.
        let mut arg_tys: Vec<Option<TypeId>> = vec![None; args.len()];
        for literal_pass in [false, true] {
            // Before literals pick their default types: what the context expects the call to return
            // (`return err(e);` in a `Result<T[], E>` function, `Option<i64> x = some(5);`).
            if literal_pass && let Some(exp) = expected {
                self.unify(finfo.ret, exp, &own, &mut map);
            }
            for (i, a) in args.iter().enumerate() {
                let Some(p) = params.get(i) else { continue };
                if arg_tys[i].is_some() || !self.sema.has_param(p.ty) {
                    continue;
                }
                let is_lit = is_literal(self.ast, *a) || matches!(self.ast.expr(*a).kind, ExprKind::Null | ExprKind::ArrayLit(_));
                if is_lit != literal_pass {
                    continue;
                }
                let partial = self.subst(p.ty, &map);
                let hint = if self.sema.has_param(partial) { None } else { Some(partial) };
                let t = self.expr(*a, hint);
                arg_tys[i] = Some(t);
                self.unify(p.ty, t, &own, &mut map);
            }
        }
        let mut targs = Vec::new();
        for p in &own {
            match map.get(p) {
                Some(t) => targs.push(*t),
                None => {
                    let pname = self.sema.type_params[*p as usize].name.clone();
                    self.err(
                        Diagnostic::error("E0282", format!("cannot infer type parameter `{pname}` of `{}`", finfo.name), span, "type annotations needed")
                            .with_help(format!("specify it explicitly, e.g. `{}<int>(...)`", finfo.name)),
                    );
                    map.insert(*p, TypePool::ERROR);
                    targs.push(TypePool::ERROR);
                }
            }
        }
        let mut bounds_ok = true;
        for (t, p) in targs.iter().zip(&own) {
            bounds_ok &= self.check_bound(*t, *p, span);
        }
        let concrete = bounds_ok && targs.iter().all(|t| *t != TypePool::ERROR && !self.sema.has_param(*t));
        let target = if concrete { self.instantiate_func(f, targs) } else { f };
        match method_recv {
            Some(rt) => {
                let adjust = recv_adjust(finfo.self_kind, self.sema.types.is_ptr(rt));
                self.sema.method_calls.insert(e, MethodCall { func: target, adjust });
            }
            None => self.sema.expr_res[callee.idx()] = Res::Func(target),
        }
        for (i, a) in args.iter().enumerate() {
            match params.get(i) {
                Some(p) => {
                    let pt = self.subst(p.ty, &map);
                    match arg_tys[i] {
                        Some(t) => {
                            self.check_coerce(*a, t, pt);
                        }
                        None => {
                            self.coerce(*a, pt);
                        }
                    }
                }
                None if arg_tys[i].is_none() => {
                    self.expr(*a, None);
                }
                None => {}
            }
        }
        self.subst(finfo.ret, &map)
    }

    /// Creates (once per argument list) the monomorphized copy of generic function `f`; its body is cloned
    /// and checked with concrete types in the next binding round.
    pub(super) fn instantiate_func(&mut self, f: FuncId, args: Vec<TypeId>) -> FuncId {
        if let Some(&i) = self.sema.func_insts.get(&(f, args.clone())) {
            if self.marks_use() {
                self.sema.funcs[i.0 as usize].used = true;
            }
            return i;
        }
        let o = self.sema.func(f).clone();
        let od = o.decl.unwrap();
        let own = self.sema.generic_params[&od].clone();
        let map: HashMap<u32, TypeId> = own.iter().copied().zip(args.iter().copied()).collect();
        let params: Vec<ParamInfo> = o.params.iter().map(|p| ParamInfo { name: p.name.clone(), ty: self.subst(p.ty, &map), mutable: p.mutable }).collect();
        let ret = self.subst(o.ret, &map);
        let names = args.iter().map(|a| self.tn(*a)).collect::<Vec<_>>().join(", ");
        let mangled = args.iter().map(|a| self.mangle(*a)).collect::<Vec<_>>().join("_");
        let d = self.reserve_decl(PendingDecl::CloneFunc(od));
        self.sema.inst_of.insert(d, Inst { origin: od, args: args.clone() });
        let id = FuncId(self.sema.funcs.len() as u32);
        self.sema.funcs.push(FuncInfo {
            name: format!("{}<{names}>", o.name),
            c_name: format!("{}__{mangled}", o.c_name),
            module: o.module,
            is_pub: o.is_pub,
            decl: Some(d),
            owner: o.owner,
            params,
            ret,
            variadic: false,
            self_kind: o.self_kind,
            used: !self.in_test,
            is_main: false,
            is_borrow: o.is_borrow,
            is_view: o.is_view,
            consumes: o.consumes,
            generic: false,
            inst: Some((f, args.clone())),
        });
        self.sema.decl_func.insert(d, id);
        self.sema.func_insts.insert((f, args), id);
        self.sema.pending_funcs.push(id);
        id
    }

    /// Type-checks the cloned body of a function instance with its type parameters bound to concrete types.
    pub(super) fn check_instance(&mut self, f: FuncId) {
        let info = self.sema.func(f).clone();
        let Some((origin, args)) = info.inst.clone() else { return };
        let od = self.sema.func(origin).decl.unwrap();
        let d = info.decl.unwrap();
        let DeclKind::Func { name, params, body, .. } = self.ast.decl(d).kind.clone() else { return };
        self.module = info.module.unwrap();
        self.type_env = self.param_names(od).into_iter().zip(args).collect();
        self.in_test = false;
        self.in_instance = true;
        self.check_function(d, f, name, params, body);
        self.in_instance = false;
        self.type_env.clear();
    }

    pub(super) fn resolve_interface(&mut self, d: DeclId, methods: &[IfaceMethodDecl]) {
        let mut infos: Vec<IfaceMethodInfo> = Vec::new();
        for m in methods {
            let mut params = Vec::new();
            for p in &m.params {
                let ty = self.resolve_type(p.binding.ty);
                if ty == TypePool::VOID {
                    self.err(Diagnostic::error("E0277", "parameters cannot have type `void`", p.span, "invalid parameter type"));
                }
                params.push(ParamInfo { name: p.binding.name.name.clone(), ty, mutable: p.binding.mutable });
            }
            let ret = self.resolve_type(m.ret);
            if let Some(prev) = infos.iter().find(|i| i.name == m.name.name) {
                self.err(Diagnostic::error("E0592", format!("duplicate interface method `{}`", m.name.name), m.name.span, "duplicate definition").with_label(prev.span, "other definition here"));
                continue;
            }
            infos.push(IfaceMethodInfo { name: m.name.name.clone(), mut_self: m.mut_self, params, ret, span: m.name.span });
        }
        self.sema.ifaces.get_mut(&d).unwrap().methods = infos;
    }

    fn method_sig(&self, mut_self: bool, sname: &str, m: &IfaceMethodInfo) -> String {
        let mut ps = vec![if mut_self { format!("mut {sname}* self") } else { format!("{sname}* self") }];
        ps.extend(m.params.iter().map(|p| format!("{} {}", self.tn(p.ty), p.name)));
        format!("{} {}({})", self.tn(m.ret), m.name, ps.join(", "))
    }

    /// Checks `struct S : I1, I2` against the interfaces' method lists and records the conformances.
    pub(super) fn check_impls(&mut self, sd: DeclId, impls: &[Vec<Ident>]) {
        let sinfo = self.sema.structs[&sd].clone();
        for path in impls {
            let Some(i) = self.resolve_iface_path(path) else { continue };
            let pspan = path[0].span.to(path.last().unwrap().span);
            if sinfo.generic {
                self.err(
                    Diagnostic::error("E0833", format!("generic struct `{}` cannot implement interfaces", sinfo.name), pspan, "not supported for generic structs")
                        .with_note("use an interface bound on a generic function instead"),
                );
                continue;
            }
            if self.sema.impls.get(&sd).is_some_and(|v| v.iter().any(|x| x.iface == i)) {
                continue;
            }
            let iinfo = self.sema.ifaces[&i].clone();
            let mut found = Vec::new();
            let mut ok = true;
            for m in &iinfo.methods {
                let expected = self.method_sig(m.mut_self, &sinfo.name, m);
                let Some(f) = self.sema.methods.get(&(sd, m.name.clone())).copied() else {
                    self.err(
                        Diagnostic::error("E0831", format!("struct `{}` does not implement method `{}` of interface `{}`", sinfo.name, m.name, iinfo.name), pspan, format!("missing `{}`", m.name))
                            .with_label(m.span, "required by this interface method")
                            .with_help(format!("add `{expected} {{ ... }}`")),
                    );
                    ok = false;
                    continue;
                };
                let finfo = self.sema.func(f).clone();
                let self_ok = match finfo.self_kind {
                    Some(SelfKind::MutPtr) => m.mut_self,
                    Some(_) => true,
                    None => false,
                };
                let sig_ok = !finfo.generic
                    && finfo.params.len() == m.params.len() + 1
                    && finfo.params[1..].iter().zip(&m.params).all(|(a, b)| a.ty == b.ty)
                    && finfo.ret == m.ret;
                if !self_ok || !sig_ok {
                    let mut d = Diagnostic::error(
                        "E0831",
                        format!("method `{}` of struct `{}` does not match interface `{}`", m.name, sinfo.name, iinfo.name),
                        self.decl_span(finfo.decl.unwrap()),
                        "signature differs from the interface",
                    )
                    .with_label(m.span, "interface method declared here")
                    .with_help(format!("expected `{expected}`"));
                    if !self_ok {
                        d = d.with_note(format!("interface method `{}` takes read-only `self`, so the struct method cannot take `mut {}* self`", m.name, sinfo.name));
                    }
                    self.err(d);
                    ok = false;
                    continue;
                }
                found.push(f);
            }
            if ok {
                for f in &found {
                    self.sema.funcs[f.0 as usize].used = true;
                }
                self.sema.impls.entry(sd).or_default().push(ImplInfo { iface: i, methods: found });
            }
        }
    }

    fn check_call_args(&mut self, e: ExprId, what: &str, params: &[TypeId], args: &[ExprId]) {
        if args.len() != params.len() {
            let span = self.ast.expr(e).span;
            self.err(Diagnostic::error(
                "E0061",
                format!("{what} takes {} argument{} but {} {} supplied", params.len(), if params.len() == 1 { "" } else { "s" }, args.len(), if args.len() == 1 { "was" } else { "were" }),
                span,
                format!("expected {} argument{}", params.len(), if params.len() == 1 { "" } else { "s" }),
            ));
        }
        for (i, a) in args.iter().enumerate() {
            match params.get(i) {
                Some(p) => {
                    self.coerce(*a, *p);
                }
                None => {
                    self.expr(*a, None);
                }
            }
        }
    }

    /// `value.method(args)` where `value` is an interface value (or pointer to one): dynamic dispatch.
    pub(super) fn iface_call(&mut self, e: ExprId, base: ExprId, bt: TypeId, decl: DeclId, name: &Ident, args: &[ExprId]) -> TypeId {
        let iface_ty = self.sema.types.pointee(bt).map(|p| p.0).unwrap_or(bt);
        let Type::Iface { mutable, nullable, .. } = self.sema.types.get(iface_ty).clone() else { return TypePool::ERROR };
        let info = self.sema.ifaces[&decl].clone();
        if name.name.is_empty() {
            return TypePool::ERROR;
        }
        let Some((idx, m)) = info.methods.iter().enumerate().find(|(_, m)| m.name == name.name) else {
            let names: Vec<String> = info.methods.iter().map(|m| format!("`{}`", m.name)).collect();
            let mut d = Diagnostic::error("E0599", format!("no method named `{}` on interface `{}`", name.name, info.name), name.span, "method not found");
            if !names.is_empty() {
                d = d.with_note(format!("interface `{}` declares {}", info.name, names.join(", ")));
            }
            self.err(d);
            for a in args {
                self.expr(*a, None);
            }
            return TypePool::ERROR;
        };
        if nullable {
            self.err(
                Diagnostic::error("E0801", format!("cannot call method `{}` on nullable interface value `{}`", name.name, self.tn(iface_ty)), self.ast.expr(base).span, "may be null")
                    .with_help("unwrap it first with `if (Iface x = value) { ... }`"),
            );
        }
        if m.mut_self && !mutable {
            self.err(
                Diagnostic::error("E0596", format!("cannot call mutating method `{}` through read-only interface value", name.name), self.ast.expr(base).span, format!("this is `{}`", self.tn(iface_ty)))
                    .with_help(format!("use a `mut {}` created from `&mut value`", info.name)),
            );
        }
        self.sema.iface_calls.insert(e, (decl, idx));
        let ptys: Vec<TypeId> = m.params.iter().map(|p| p.ty).collect();
        self.check_call_args(e, &format!("method `{}.{}`", info.name, m.name), &ptys, args);
        m.ret
    }

    /// `x.method(args)` where `x: T` (or `T*`) and `T` is a bounded type parameter of the generic being checked.
    pub(super) fn bound_call(&mut self, e: ExprId, bt: TypeId, p: u32, name: &Ident, args: &[ExprId]) -> TypeId {
        let pinfo = self.sema.type_params[p as usize].clone();
        if name.name.is_empty() {
            return TypePool::ERROR;
        }
        let found = pinfo.bounds.iter().find_map(|b| self.sema.ifaces[b].methods.iter().find(|m| m.name == name.name).map(|m| (self.sema.ifaces[b].name.clone(), m.clone())));
        let Some((iname, m)) = found else {
            let mut d = Diagnostic::error("E0599", format!("no method named `{}` on type parameter `{}`", name.name, pinfo.name), name.span, "method not found");
            d = d.with_help(format!("add an interface bound that declares `{}`, e.g. `<{}: Iface>`", name.name, pinfo.name));
            self.err(d);
            for a in args {
                self.expr(*a, None);
            }
            return TypePool::ERROR;
        };
        if m.mut_self && matches!(self.sema.types.get(bt), Type::Ptr { mutable: false, .. }) {
            self.err(Diagnostic::error("E0596", format!("cannot call mutating method `{}` through a read-only pointer", name.name), name.span, format!("`{iname}.{}` takes `mut self`", m.name)));
        }
        self.sema.bound_calls.insert(e, m.mut_self);
        let ptys: Vec<TypeId> = m.params.iter().map(|p| p.ty).collect();
        self.check_call_args(e, &format!("method `{iname}.{}`", m.name), &ptys, args);
        m.ret
    }

    /// Call through a function pointer value.
    pub(super) fn fn_ptr_call(&mut self, e: ExprId, callee: ExprId, t: TypeId, args: &[ExprId]) -> TypeId {
        let Type::Fn { params, ret, nullable } = self.sema.types.get(t).clone() else {
            for a in args {
                self.expr(*a, None);
            }
            return TypePool::ERROR;
        };
        if nullable {
            self.err(
                Diagnostic::error("E0801", "cannot call a nullable function pointer", self.ast.expr(callee).span, format!("this is `{}`", self.tn(t)))
                    .with_help("unwrap it first with `if (fn(..) -> R f = value) { f(...); }`"),
            );
        }
        self.check_call_args(e, "function pointer", &params, args);
        ret
    }

    /// A named function used as a value: a non-null function pointer.
    pub(super) fn func_value(&mut self, f: FuncId, span: Span) -> TypeId {
        let info = self.sema.func(f).clone();
        if info.generic {
            self.err(
                Diagnostic::error("E0843", format!("generic function `{}` cannot be used as a value", info.name), span, "needs concrete type arguments")
                    .with_help("wrap a call with concrete types in a non-generic function and use that instead"),
            );
            return TypePool::ERROR;
        }
        if info.variadic {
            self.err(Diagnostic::error("E0423", format!("variadic C function `{}` cannot be used as a function pointer", info.name), span, "variadic"));
            return TypePool::ERROR;
        }
        if self.marks_use() {
            self.sema.funcs[f.0 as usize].used = true;
        }
        let params = info.params.iter().map(|p| p.ty).collect();
        self.sema.types.intern(Type::Fn { params, ret: info.ret, nullable: false })
    }

    /// `Enum.Variant` (no payload) of a generic enum: the instance comes from the expected type.
    pub(super) fn generic_unit_variant(&mut self, e: ExprId, ed: DeclId, vidx: usize, expected: Option<TypeId>, span: Span) -> TypeId {
        if let Some(exp) = expected
            && let Type::Enum(i) = self.sema.types.get(exp)
            && self.sema.origin(*i) == ed
        {
            self.sema.expr_res[e.idx()] = Res::EnumVariant(*i, vidx);
            return exp;
        }
        let name = self.sema.enums[&ed].name.clone();
        self.err(
            Diagnostic::error("E0282", format!("cannot infer the type arguments of generic enum `{name}`"), span, "type annotations needed")
                .with_help(format!("annotate the expected type, e.g. `{name}<int> x = ...;`")),
        );
        TypePool::ERROR
    }

    /// If a struct literal names a generic struct without type arguments, returns that generic struct.
    pub(super) fn generic_lit_origin(&self, ty: TypeExprId) -> Option<DeclId> {
        let TypeExprKind::Named(path) = &self.ast.ty(ty).kind else { return None };
        let item = match path.len() {
            1 => self.lookup_item(self.module, &path[0].name),
            2 => match self.lookup_item(self.module, &path[0].name) {
                Some(Item::Module(m)) => self.lookup_item(m, &path[1].name),
                _ => None,
            },
            _ => None,
        };
        match item {
            Some(Item::Struct(d)) if self.sema.generic_params.contains_key(&d) => Some(d),
            _ => None,
        }
    }

    /// Picks the instance for a literal of generic struct `origin` (or variant `vidx` of generic enum `origin`):
    /// from the expected type, else by inferring type arguments from the field values.
    pub(super) fn infer_generic_lit(&mut self, origin: DeclId, vidx: Option<usize>, fields: &[(Ident, ExprId)], span: Span, expected: Option<TypeId>) -> Option<DeclId> {
        if let Some(exp) = expected
            && let Type::Struct(i) | Type::Enum(i) = self.sema.types.get(exp)
            && self.sema.origin(*i) == origin
        {
            return Some(*i);
        }
        let own = self.sema.generic_params[&origin].clone();
        let ofields: Vec<FieldInfo> = match vidx {
            Some(v) => self.sema.enums[&origin].variants.get(v).map(|v| v.fields.clone()).unwrap_or_default(),
            None => self.sema.structs[&origin].fields.clone(),
        };
        let mut map = HashMap::new();
        let diag_len = self.diags.list.len();
        for (fname, v) in fields {
            if let Some(f) = ofields.iter().find(|f| f.name == fname.name)
                && self.sema.has_param(f.ty)
            {
                let t = self.expr(*v, None);
                self.unify(f.ty, t, &own, &mut map);
            }
        }
        self.diags.list.truncate(diag_len);
        let name = self.sema.structs.get(&origin).map(|s| s.name.clone()).or_else(|| self.sema.enums.get(&origin).map(|e| e.name.clone())).unwrap_or_default();
        let mut args = Vec::new();
        for p in &own {
            match map.get(p) {
                Some(t) => args.push(*t),
                None => {
                    self.err(
                        Diagnostic::error("E0282", format!("cannot infer the type arguments of generic `{name}`"), span, "type annotations needed")
                            .with_help(format!("write them out, e.g. `{name}<int> {{ ... }}`, or annotate the variable type")),
                    );
                    for (_, v) in fields {
                        self.expr(*v, None);
                    }
                    return None;
                }
            }
        }
        let mut ok = true;
        for (t, p) in args.iter().zip(&own) {
            ok &= self.check_bound(*t, *p, span);
        }
        ok.then(|| self.instantiate_type(origin, args))
    }
}
