//! `@schema(T, A, ..)`: the recursive compile-time description of a type (nested structs, arrays,
//! slices, enums and tagged unions) as flat constant tables. Part of the binder: builds
//! `Sema::schemas`; the C emitter turns each table into static arrays (sizes, alignments and offsets
//! come from the C compiler via `sizeof` / `alignof` / `offsetof`).

use super::schema_kind as k;
use super::*;

impl Binder<'_> {
    /// The built-in `Schema`, `SchemaType`, `SchemaField` and `SchemaVariant` structs (created on first use).
    pub(super) fn schema_structs(&mut self, span: Span) -> [DeclId; 4] {
        if let Some(d) = self.sema.schema_decls {
            return d;
        }
        let void_opt = self.sema.types.ptr(TypePool::VOID, false, true);
        let attrs = self.sema.types.slice(void_opt, false);
        let u8t = self.sema.types.intern(Type::Int(IntKind::U8));
        let u32t = self.sema.types.intern(Type::Int(IntKind::U32));
        let i64t = self.sema.types.intern(Type::Int(IntKind::I64));
        let ty_fields = [
            ("kind", u8t),
            ("pod", TypePool::BOOL),
            ("mutable", TypePool::BOOL),
            ("size", TypePool::USIZE),
            ("align", TypePool::USIZE),
            ("elem", u32t),
            ("len", TypePool::USIZE),
            ("first", u32t),
            ("count", u32t),
            ("name", TypePool::STRING),
            ("attrs", attrs),
        ];
        let st = self.synth_struct("SchemaType", "SchemaType", "vx_SchemaType", self.module, &ty_fields, span);
        let f_fields = [("name", TypePool::STRING), ("type", u32t), ("offset", TypePool::USIZE), ("attrs", attrs)];
        let sf = self.synth_struct("SchemaField", "SchemaField", "vx_SchemaField", self.module, &f_fields, span);
        let v_fields = [("name", TypePool::STRING), ("discr", i64t), ("first", u32t), ("count", u32t)];
        let sv = self.synth_struct("SchemaVariant", "SchemaVariant", "vx_SchemaVariant", self.module, &v_fields, span);
        let types = self.sema.types.intern(Type::Struct(st));
        let fields = self.sema.types.intern(Type::Struct(sf));
        let variants = self.sema.types.intern(Type::Struct(sv));
        let s_fields = [
            ("types", self.sema.types.slice(types, false)),
            ("fields", self.sema.types.slice(fields, false)),
            ("variants", self.sema.types.slice(variants, false)),
        ];
        let s = self.synth_struct("Schema", "Schema", "vx_Schema", self.module, &s_fields, span);
        let decls = [s, st, sf, sv];
        self.sema.schema_decls = Some(decls);
        decls
    }

    /// `@schema(T, A, ..)` → `Schema`. Inside a generic definition (`T` mentions a type parameter) only
    /// the type is checked; each instance records its own table.
    pub(super) fn schema_expr(&mut self, e: ExprId, ty: TypeExprId, attr_paths: &[Vec<Ident>]) -> TypeId {
        let span = self.ast.expr(e).span;
        let decls = self.schema_structs(span);
        let result = self.sema.types.intern(Type::Struct(decls[0]));
        let t = self.resolve_type(ty);
        let mut attrs = Vec::new();
        for path in attr_paths {
            let Some(a) = self.resolve_attr_path(path) else { return result };
            if matches!(self.sema.attributes[&a].target, AttrTargetKind::Fn(_)) {
                let name = self.sema.attributes[&a].name.clone();
                self.err(Diagnostic::error("E0842", format!("`@schema` cannot select by attribute `{name}`, which tags functions"), span, "not a struct or field attribute"));
                return result;
            }
            attrs.push(a);
        }
        if self.sema.types.is_lenient(t) || self.sema.has_param(t) {
            return result;
        }
        if matches!(self.sema.types.get(t), Type::Void | Type::Null) {
            self.err(Diagnostic::error("E0844", format!("`@schema` of type `{}`, which has no size", self.tn(t)), self.ast.ty(ty).span, "type has no size"));
            return result;
        }
        let idx = match self.sema.schemas.iter().position(|s| s.root == t && s.attrs == attrs) {
            Some(i) => i,
            None => {
                let mut table = SchemaTable { root: t, attrs, types: Vec::new(), fields: Vec::new(), variants: Vec::new() };
                let mut memo = HashMap::new();
                self.schema_type(&mut table, &mut memo, t);
                let mut pod_memo = HashMap::new();
                for i in 0..table.types.len() {
                    let ty = table.types[i].ty;
                    table.types[i].pod = self.schema_pod(ty, &mut pod_memo);
                }
                self.sema.schemas.push(table);
                self.sema.schemas.len() - 1
            }
        };
        self.sema.reflects.insert(e, Reflect::Schema(idx));
        result
    }

    /// The index of `t` in `table` (added with its fields, variants and element types on first use).
    fn schema_type(&mut self, table: &mut SchemaTable, memo: &mut HashMap<TypeId, u32>, t: TypeId) -> u32 {
        if let Some(&i) = memo.get(&t) {
            return i;
        }
        let idx = table.types.len() as u32;
        memo.insert(t, idx);
        let n_attrs = table.attrs.len();
        table.types.push(SchemaTypeRow {
            ty: t,
            kind: k::OPAQUE,
            pod: false,
            mutable: false,
            elem: idx,
            len: 0,
            first: 0,
            count: 0,
            name: self.sema.type_name(t),
            attrs: vec![None; n_attrs],
        });
        let base = self.sema.underlying(t);
        let kind = match self.sema.types.get(base).clone() {
            Type::Bool => k::BOOL,
            Type::Int(ik) => match ik {
                IntKind::I8 => k::I8,
                IntKind::I16 => k::I16,
                IntKind::I32 => k::I32,
                IntKind::I64 => k::I64,
                IntKind::U8 => k::U8,
                IntKind::U16 => k::U16,
                IntKind::U32 => k::U32,
                IntKind::U64 => k::U64,
                IntKind::Isize => k::ISIZE,
                IntKind::Usize => k::USIZE,
            },
            Type::CChar => k::I8,
            Type::F32 => k::F32,
            Type::F64 => k::F64,
            Type::String => k::STRING,
            Type::Array { elem, len } => {
                let el = self.schema_type(table, memo, elem);
                table.types[idx as usize].elem = el;
                table.types[idx as usize].len = len;
                k::ARRAY
            }
            Type::Simd { elem, lanes } => {
                let el = self.schema_type(table, memo, elem);
                table.types[idx as usize].elem = el;
                table.types[idx as usize].len = lanes as usize;
                k::ARRAY
            }
            Type::Slice { elem, mutable } => {
                let el = self.schema_type(table, memo, elem);
                table.types[idx as usize].elem = el;
                table.types[idx as usize].mutable = mutable;
                k::SLICE
            }
            Type::Ptr { mutable, .. } => {
                table.types[idx as usize].mutable = mutable;
                k::POINTER
            }
            Type::Struct(d) => {
                let info = self.sema.structs[&d].clone();
                let origin = self.sema.origin(d);
                let struct_attrs = self.schema_attr_uses(&table.attrs, self.sema.decl_attrs.get(&origin));
                table.types[idx as usize].attrs = struct_attrs;
                let first = table.fields.len();
                table.types[idx as usize].first = first as u32;
                table.types[idx as usize].count = info.fields.len() as u32;
                for f in &info.fields {
                    table.fields.push(SchemaFieldRow { name: f.name.clone(), ty: 0, container: t, path: SchemaFieldPath::Struct(f.name.clone()), attrs: vec![None; n_attrs] });
                }
                for (i, f) in info.fields.iter().enumerate() {
                    let ft = self.schema_type(table, memo, f.ty);
                    let uses = self.schema_attr_uses(&table.attrs, self.sema.field_attrs.get(&(origin, i)));
                    let row = &mut table.fields[first + i];
                    row.ty = ft;
                    row.attrs = uses;
                }
                k::STRUCT
            }
            Type::Enum(d) => {
                let info = self.sema.enums[&d].clone();
                let vfirst = table.variants.len();
                table.types[idx as usize].first = vfirst as u32;
                table.types[idx as usize].count = info.variants.len() as u32;
                for v in &info.variants {
                    table.variants.push(SchemaVariantRow { name: v.name.clone(), discr: v.discr, first: 0, count: 0 });
                }
                if info.is_tagged {
                    for (vi, v) in info.variants.iter().enumerate() {
                        let ffirst = table.fields.len();
                        table.variants[vfirst + vi].first = ffirst as u32;
                        table.variants[vfirst + vi].count = v.fields.len() as u32;
                        for f in &v.fields {
                            let path = SchemaFieldPath::Variant(v.name.clone(), f.name.clone());
                            table.fields.push(SchemaFieldRow { name: f.name.clone(), ty: 0, container: t, path, attrs: vec![None; n_attrs] });
                        }
                        for (fi, f) in v.fields.iter().enumerate() {
                            let ft = self.schema_type(table, memo, f.ty);
                            table.fields[ffirst + fi].ty = ft;
                        }
                    }
                    k::UNION
                } else {
                    k::ENUM
                }
            }
            _ => k::OPAQUE,
        };
        table.types[idx as usize].kind = kind;
        idx
    }

    /// For each attribute in `wanted`, the first use of it among `uses`.
    fn schema_attr_uses(&self, wanted: &[DeclId], uses: Option<&Vec<BoundAttr>>) -> Vec<Option<BoundAttr>> {
        wanted.iter().map(|a| uses.and_then(|us| us.iter().find(|b| b.attr == *a).cloned())).collect()
    }

    /// True if values of `t` are plain bytes (no pointers, slices, strings or opaque values anywhere inside).
    fn schema_pod(&self, t: TypeId, memo: &mut HashMap<TypeId, bool>) -> bool {
        if let Some(&p) = memo.get(&t) {
            return p;
        }
        memo.insert(t, false);
        let base = self.sema.underlying(t);
        let pod = match self.sema.types.get(base).clone() {
            Type::Bool | Type::Int(_) | Type::CChar | Type::F32 | Type::F64 | Type::Simd { .. } => true,
            Type::Array { elem, .. } => self.schema_pod(elem, memo),
            Type::Struct(d) => {
                let fields = self.sema.structs[&d].fields.clone();
                fields.iter().all(|f| self.schema_pod(f.ty, memo))
            }
            Type::Enum(d) => {
                let variants = self.sema.enums[&d].variants.clone();
                variants.iter().all(|v| v.fields.iter().all(|f| self.schema_pod(f.ty, memo)))
            }
            _ => false,
        };
        memo.insert(t, pod);
        pod
    }
}
