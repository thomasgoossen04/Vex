//! Resolves modules, imports, visibility, types and names, and type-checks every expression into `Sema` side tables.

use crate::ast::*;
use crate::c_import::CHeader;
use crate::cpp_import::CppHeader;
use crate::cpp_shim::CppShimItem;
use crate::diagnostics::{Diagnostic, Diagnostics};
use crate::span::Span;
use crate::types::{IntKind, Type, TypeId, TypePool};
use std::collections::{HashMap, HashSet};

mod concurrency;
mod cpp;
mod embed;
mod errors;
mod generics;
mod layout;
mod reflect;
mod schema;
mod simd;

pub use errors::{TryKind, TryShape};
pub use simd::SimdOp;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FuncId(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LocalId(pub u32);
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GlobalId(pub u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelfKind {
    Value,
    Ptr,
    MutPtr,
}

#[derive(Clone, Debug)]
pub struct ParamInfo {
    pub name: String,
    pub ty: TypeId,
    pub mutable: bool,
}

/// Resolved function signature (Vex or C), C name, visibility, self kind, usage flag; `generic` marks definitions with
/// type parameters (never emitted), `inst` links a monomorphized instance to its generic function and type arguments.
#[derive(Clone, Debug)]
pub struct FuncInfo {
    pub name: String,
    pub c_name: String,
    pub module: Option<ModuleId>,
    pub is_pub: bool,
    pub decl: Option<DeclId>,
    /// Owner type decl for an associated function (`Type.fn`), `None` for plain functions and `self` methods.
    pub owner: Option<DeclId>,
    pub params: Vec<ParamInfo>,
    pub ret: TypeId,
    pub variadic: bool,
    pub self_kind: Option<SelfKind>,
    pub used: bool,
    pub is_main: bool,
    /// Annotated with `@borrow` or `@view`: returned pointer/slice borrows from the receiver (E0595).
    pub is_borrow: bool,
    /// Annotated with `@view`: a relaxed `@borrow` whose result may also be kept in a local.
    pub is_view: bool,
    /// Annotated with `@consumes` / `@consumes("param")`: the index of the parameter the call frees, so the
    /// caller's local must not be used afterwards (E0589).
    pub consumes: Option<usize>,
    /// Declares type parameters; checked once, never emitted (only its instances are).
    pub generic: bool,
    /// For a monomorphized instance: the generic function and its concrete type arguments.
    pub inst: Option<(FuncId, Vec<TypeId>)>,
}

#[derive(Clone, Debug)]
pub struct FieldInfo {
    pub name: String,
    pub ty: TypeId,
    pub is_pub: bool,
    pub span: Span,
}

/// Struct (or attribute / synthesized entry struct) name, C name, module, fields; `generic` = generic definition or
/// abstract instance, not emitted.
#[derive(Clone, Debug)]
pub struct StructInfo {
    pub name: String,
    pub c_name: String,
    pub module: ModuleId,
    pub is_pub: bool,
    pub fields: Vec<FieldInfo>,
    /// Generic definition or instance with unresolved type parameters: not emitted.
    pub generic: bool,
    /// `@auto_pad`: aligns fields and struct size to GPU std140/std430 boundaries (`alignas(8)`/`alignas(16)`).
    pub auto_pad: bool,
}

#[derive(Clone, Debug)]
pub struct VariantInfo {
    pub name: String,
    pub c_tag: String,
    pub fields: Vec<FieldInfo>,
    pub discr: i64,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct EnumInfo {
    pub name: String,
    pub c_name: String,
    pub module: ModuleId,
    pub is_pub: bool,
    pub is_tagged: bool,
    pub variants: Vec<VariantInfo>,
    pub generic: bool,
}

#[derive(Clone, Debug)]
pub struct DistinctInfo {
    pub name: String,
    pub c_name: String,
    pub module: ModuleId,
    pub is_pub: bool,
    pub base: TypeId,
    pub span: Span,
}

/// A generic type parameter (`Type::Param(index)`) with its interface bounds and strongest built-in operator bound.
#[derive(Clone, Debug)]
pub struct TypeParamInfo {
    pub name: String,
    pub owner: DeclId,
    pub bounds: Vec<DeclId>,
    /// Strongest built-in operator bound (`eq` < `ord` < `num`).
    pub ops: OpBound,
    /// Declares the built-in `plain` bound: values are plain bytes (numbers, arrays and structs of them).
    pub plain: bool,
}

/// Built-in operator bounds on type parameters: `eq` (== !=), `ord` (+ < <= > >=), `num` (+ arithmetic).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum OpBound {
    #[default]
    None,
    Eq,
    Ord,
    Num,
}

impl OpBound {
    pub fn from_name(name: &str) -> Option<OpBound> {
        match name {
            "eq" => Some(OpBound::Eq),
            "ord" => Some(OpBound::Ord),
            "num" => Some(OpBound::Num),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            OpBound::None => "",
            OpBound::Eq => "eq",
            OpBound::Ord => "ord",
            OpBound::Num => "num",
        }
    }
}

#[derive(Clone, Debug)]
pub struct IfaceMethodInfo {
    pub name: String,
    pub mut_self: bool,
    pub params: Vec<ParamInfo>,
    pub ret: TypeId,
    pub span: Span,
}

/// An interface and its method signatures (receiver `self` or `mut self` plus parameters).
#[derive(Clone, Debug)]
pub struct IfaceInfo {
    pub name: String,
    pub c_name: String,
    pub module: ModuleId,
    pub is_pub: bool,
    pub methods: Vec<IfaceMethodInfo>,
}

/// A checked `struct S : Iface` conformance: the struct method implementing each interface method.
#[derive(Clone, Debug)]
pub struct ImplInfo {
    pub iface: DeclId,
    pub methods: Vec<FuncId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttrTargetKind {
    Any,
    Fn(TypeId),
    Struct,
}

/// An attribute declaration: its target (Any / Fn(sig) / Struct) and synthesized `Attr.Entry` / `Attr.Field` struct.
#[derive(Clone, Debug)]
pub struct AttrInfo {
    pub name: String,
    pub module: ModuleId,
    pub is_pub: bool,
    pub target: AttrTargetKind,
    /// Synthesized `Attr.Entry` struct (for `for fn` / `for struct`) or `Attr.Field` struct (plain attributes).
    pub entry: Option<DeclId>,
}

/// One `@Attr(args)` use after checking: argument expressions by field index.
#[derive(Clone, Debug)]
pub struct BoundAttr {
    pub attr: DeclId,
    pub args: Vec<(usize, ExprId)>,
}

/// A typed reflection expression (@collect, @fields, @schema -> index into Sema::schemas); the emitter turns these into
/// static arrays.
#[derive(Clone, Debug)]
pub enum Reflect {
    Collect { attr: DeclId },
    Fields { strukt: DeclId, attr: Option<DeclId> },
    /// `@schema(T, ..)`: index into `Sema::schemas`.
    Schema(usize),
}

/// Kind codes of `SchemaType.kind` (spec/14-attributes.md, "Schemas").
pub mod schema_kind {
    pub const OPAQUE: u8 = 0;
    pub const BOOL: u8 = 1;
    pub const I8: u8 = 2;
    pub const I16: u8 = 3;
    pub const I32: u8 = 4;
    pub const I64: u8 = 5;
    pub const U8: u8 = 6;
    pub const U16: u8 = 7;
    pub const U32: u8 = 8;
    pub const U64: u8 = 9;
    pub const ISIZE: u8 = 10;
    pub const USIZE: u8 = 11;
    pub const F32: u8 = 12;
    pub const F64: u8 = 13;
    pub const STRING: u8 = 14;
    pub const ARRAY: u8 = 15;
    pub const SLICE: u8 = 16;
    pub const STRUCT: u8 = 17;
    pub const ENUM: u8 = 18;
    pub const UNION: u8 = 19;
    pub const POINTER: u8 = 20;
}

/// One row of a `@schema` type table (`SchemaType`); sizes, alignments and offsets come from the C compiler.
#[derive(Clone, Debug)]
pub struct SchemaTypeRow {
    pub ty: TypeId,
    pub kind: u8,
    pub pod: bool,
    pub mutable: bool,
    pub elem: u32,
    pub len: usize,
    pub first: u32,
    pub count: u32,
    pub name: String,
    /// One entry per attribute listed in `@schema(T, A, ..)`: the struct's use of it, if any.
    pub attrs: Vec<Option<BoundAttr>>,
}

/// Where a schema field lives inside its container (for `offsetof`).
#[derive(Clone, Debug)]
pub enum SchemaFieldPath {
    Struct(String),
    /// Field of a tagged-union variant: `data.<variant>.<field>`.
    Variant(String, String),
}

/// One row of a `@schema` field table (`SchemaField`).
#[derive(Clone, Debug)]
pub struct SchemaFieldRow {
    pub name: String,
    pub ty: u32,
    pub container: TypeId,
    pub path: SchemaFieldPath,
    pub attrs: Vec<Option<BoundAttr>>,
}

/// One row of a `@schema` variant table (`SchemaVariant`).
#[derive(Clone, Debug)]
pub struct SchemaVariantRow {
    pub name: String,
    pub discr: i64,
    pub first: u32,
    pub count: u32,
}

/// The tables behind one `@schema(T, A, ..)` (deduplicated per root type and attribute list); row 0 is `T`.
#[derive(Clone, Debug)]
pub struct SchemaTable {
    pub root: TypeId,
    pub attrs: Vec<DeclId>,
    pub types: Vec<SchemaTypeRow>,
    pub fields: Vec<SchemaFieldRow>,
    pub variants: Vec<SchemaVariantRow>,
}

/// A typed `@embed` / `@embed_dir` expression (indices into `Sema::embeds`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EmbedUse {
    /// `@embed`: a `string` (`as_string`) or a read-only `u8[]`.
    File { file: usize, as_string: bool },
    /// `@embed_dir`: an `EmbedFile[]`.
    Dir(usize),
}

#[derive(Clone, Debug)]
pub struct Inst {
    pub origin: DeclId,
    pub args: Vec<TypeId>,
}

enum PendingDecl {
    Copy(Decl),
    CloneFunc(DeclId),
}

#[derive(Clone, Debug)]
pub struct TestInfo {
    pub name: String,
    pub c_name: String,
    pub module_dotted: String,
    pub should_panic: Option<Option<String>>,
    pub decl: DeclId,
}

#[derive(Clone, Debug)]
pub enum BoundPat {
    Wildcard,
    Expr(ExprId),
    Variant { enum_decl: DeclId, variant_idx: usize, bindings: Vec<(String, LocalId, bool)> },
}

#[derive(Clone, Debug)]
pub struct ForLocals {
    pub var: LocalId,
}

#[derive(Clone, Debug)]
pub struct GlobalInfo {
    pub name: String,
    pub c_name: String,
    pub module: ModuleId,
    pub ty: TypeId,
    pub mutable: bool,
    pub is_pub: bool,
    pub decl: DeclId,
    pub span: Span,
}

#[derive(Clone, Debug)]
pub struct LocalInfo {
    pub name: String,
    pub ty: TypeId,
    pub mutable: bool,
    pub depth: u32,
    pub span: Span,
    pub is_param: bool,
}

/// Module-scope name: Func, Struct, Enum, Global, Module, CNs, Iface (interface), Attr (attribute).
#[derive(Clone, Copy, Debug)]
pub enum Item {
    Func(FuncId),
    Struct(DeclId),
    Enum(DeclId),
    Distinct(DeclId),
    Global(GlobalId),
    Module(ModuleId),
    CNs(usize),
    CppNs { header: usize, ns: usize },
    CppRecord { header: usize, record: usize },
    CppEnum { header: usize, enum_idx: usize },
    Iface(DeclId),
    Attr(DeclId),
}

/// What an identifier/path expression resolved to.
#[derive(Clone, Debug, Default)]
pub enum Res {
    #[default]
    None,
    Local(LocalId),
    Global(GlobalId),
    Func(FuncId),
    EnumVariant(DeclId, usize),
    EnumType,
    CValue(String),
    /// 0-arg C++ shim call (enum constant or global variable read): index into `Sema::cpp_shims`.
    CppValue(usize),
    Namespace,
    /// `ctx.name` / `ctx.module.name`: index into `Sema::ctx_fields`.
    Ctx(u32),
}

/// How a method receiver is passed: as is, &recv, &mut recv, or *recv.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecvAdjust {
    None,
    AddrOf,
    AddrOfMut,
    Deref,
}

#[derive(Clone, Copy, Debug)]
pub struct MethodCall {
    pub func: FuncId,
    pub adjust: RecvAdjust,
}

/// What an `atomic<T>` method does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AtomicOp {
    Load,
    Store,
    Exchange,
    CompareExchange { weak: bool },
    /// `add`/`sub`/`and`/`or`/`xor`: returns the previous value.
    Fetch(&'static str),
}

impl AtomicOp {
    /// Methods that modify the atomic (need a `mut` place or `mut` pointer).
    pub fn mutates(self) -> bool {
        !matches!(self, AtomicOp::Load)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuiltinCall {
    ArenaCreate,
    ArenaAlloc(TypeId),
    ArenaAllocSlice(TypeId),
    ArenaReset,
    ArenaDestroy,
    StringFormat,
    /// Method on an `atomic<T>` (T is the element type).
    Atomic(AtomicOp, TypeId),
    MutexLock(TypeId),
    MutexTryLock(TypeId),
    MutexUnlock(TypeId),
    JobWait(TypeId),
    JobDone(TypeId),
    ParWorkerCount,
    ParSetWorkerCount,
    /// Element-wise SIMD constructor `f32x4(a, b, c, d)`.
    SimdNew(TypeId),
    /// Built-in SIMD static or instance operation.
    Simd(SimdOp, TypeId),
}

impl BuiltinCall {
    /// Builtin methods that modify their receiver (rejected inside assertions).
    pub fn mutates_receiver(self) -> bool {
        match self {
            BuiltinCall::ArenaAlloc(_)
            | BuiltinCall::ArenaAllocSlice(_)
            | BuiltinCall::ArenaReset
            | BuiltinCall::ArenaDestroy
            | BuiltinCall::MutexLock(_)
            | BuiltinCall::MutexTryLock(_)
            | BuiltinCall::MutexUnlock(_)
            | BuiltinCall::JobWait(_)
            | BuiltinCall::ParSetWorkerCount => true,
            BuiltinCall::Atomic(op, _) => op.mutates(),
            _ => false,
        }
    }
}

/// One field of the implicit per-thread `ctx` (from a module's `context { }` block, or built in).
#[derive(Clone, Debug)]
pub struct CtxFieldInfo {
    pub name: String,
    /// Member name inside the C `vx_context` struct.
    pub c_name: String,
    /// Declaring module; `None` for the built-in `temp`.
    pub module: Option<ModuleId>,
    pub ty: TypeId,
    pub is_pub: bool,
    /// The `context` decl and the field's index in it (`None` for built-ins).
    pub decl: Option<(DeclId, usize)>,
    pub span: Span,
}

/// A checked `parallel for`: locals declared inside it have ids `>= first_local`.
#[derive(Clone, Debug)]
pub struct ParInfo {
    pub first_local: u32,
    /// The index binding (`i` in `(i, x in xs)`) or the range variable.
    pub index_local: Option<LocalId>,
    /// `reduce(op: var)` clauses with the outer local they reduce into.
    pub reduce: Vec<(ReduceOp, LocalId)>,
}

/// A checked `spawn f(..)`: the called function and whether it joins at an enclosing `scope`.
#[derive(Clone, Copy, Debug)]
pub struct SpawnInfo {
    pub func: FuncId,
    pub scoped: bool,
}

/// Implicit conversions the emitter must lower; ToIface builds an interface fat pointer from a struct pointer;
/// MutSliceToSlice converts `mut T[]` to `T[]` via the `vx_slice_T_from_mut` helper.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coercion {
    StrLitToCStr,
    ArrayToSlice { mutable: bool },
    /// `T*` / `mut T*` (T implements `iface`) → interface fat pointer.
    ToIface { iface: DeclId, strukt: DeclId },
    /// `mut T[]` → `T[]`: different C structs (`T*` vs `const T*` ptr), converted by a helper.
    MutSliceToSlice,
}

/// Binder output side tables. M6 adds type_params, generic_params, ifaces, impls, attributes, decl_attrs, field_attrs,
/// collected, inst_of/insts/func_insts, iface_calls, bound_calls, reflects and synthetic_decls. M7 adds embeds
/// (files/dirs/alignments), embed_uses and embed_file_decl. `replaced_modules` (set by module_kinds::apply) lists
/// ReplaceC-kind modules whose functions get no C; module kind link_name renames rewrite c_name fields after analysis.
/// `c_fn_casts` maps Vex function arguments of C function-pointer parameters to the C type spelling the emitter casts
/// them to (a Vex `T*` parameter is `const T*` in C).
#[derive(Default)]
pub struct Sema {
    pub types: TypePool,
    pub funcs: Vec<FuncInfo>,
    pub structs: HashMap<DeclId, StructInfo>,
    pub enums: HashMap<DeclId, EnumInfo>,
    pub distincts: HashMap<DeclId, DistinctInfo>,
    pub tests: Vec<TestInfo>,
    pub struct_order: Vec<DeclId>,
    pub globals: Vec<GlobalInfo>,
    pub locals: Vec<LocalInfo>,
    pub headers: Vec<CHeader>,
    pub c_includes: Vec<String>,
    pub cpp_headers: Vec<CppHeader>,
    pub cpp_includes: Vec<String>,
    pub cpp_shims: Vec<CppShimItem>,
    pub cpp_used_records: HashSet<(usize, usize)>,
    pub cpp_calls: HashMap<ExprId, (usize, RecvAdjust)>,
    pub module_items: Vec<HashMap<String, Item>>,
    /// Imported name -> the `DeclKind::Import` that introduced it in each module (for W0006 unused-import tracking).
    import_bindings: Vec<HashMap<String, DeclId>>,
    /// Imported target module -> `DeclKind::Import` decls in each module (so unqualified `ctx.field` marks the module import used).
    import_modules: Vec<HashMap<ModuleId, Vec<DeclId>>>,
    /// Resolved non-pub imports to check for W0006 at the end of binding: `(module, decl_id)`.
    resolved_imports: Vec<(ModuleId, DeclId)>,
    /// Import decls referenced at least once during binding.
    used_imports: std::cell::RefCell<HashSet<DeclId>>,
    pub methods: HashMap<(DeclId, String), FuncId>,
    /// Associated functions (`Type.name(...)`) keyed by `(owner_decl, name)`.
    pub assoc_funcs: HashMap<(DeclId, String), FuncId>,
    pub expr_ty: Vec<TypeId>,
    pub expr_res: Vec<Res>,
    pub method_calls: HashMap<ExprId, MethodCall>,
    pub builtin_calls: HashMap<ExprId, BuiltinCall>,
    pub coercions: HashMap<ExprId, Coercion>,
    /// Vex function values passed to a C function-pointer parameter, with that parameter's C type
    /// spelling: the emitter casts to it, since a Vex `T*` parameter is `const T*` in C.
    pub c_fn_casts: HashMap<ExprId, String>,
    pub stmt_local: HashMap<StmtId, LocalId>,
    /// `catch (name)` bindings: catch expr -> the local holding the error.
    pub catch_locals: HashMap<ExprId, LocalId>,
    pub for_locals: HashMap<StmtId, ForLocals>,
    pub match_arms: HashMap<StmtId, Vec<BoundPat>>,
    pub param_locals: HashMap<DeclId, Vec<LocalId>>,
    pub decl_func: HashMap<DeclId, FuncId>,
    pub decl_global: HashMap<DeclId, GlobalId>,
    pub type_expr_ty: HashMap<TypeExprId, TypeId>,
    c_funcs: HashMap<(usize, String), FuncId>,
    // generics, interfaces, attributes and reflection
    pub type_params: Vec<TypeParamInfo>,
    pub generic_params: HashMap<DeclId, Vec<u32>>,
    pub ifaces: HashMap<DeclId, IfaceInfo>,
    pub impls: HashMap<DeclId, Vec<ImplInfo>>,
    pub attributes: HashMap<DeclId, AttrInfo>,
    pub decl_attrs: HashMap<DeclId, Vec<BoundAttr>>,
    pub field_attrs: HashMap<(DeclId, usize), Vec<BoundAttr>>,
    /// Items carrying a `for fn`/`for struct` attribute, in module/source order: attr -> [(item decl, index into decl_attrs)].
    pub collected: HashMap<DeclId, Vec<(DeclId, usize)>>,
    pub inst_of: HashMap<DeclId, Inst>,
    pub insts: HashMap<(DeclId, Vec<TypeId>), DeclId>,
    pub func_insts: HashMap<(FuncId, Vec<TypeId>), FuncId>,
    /// Interface method calls: call expr -> (interface decl, method index).
    pub iface_calls: HashMap<ExprId, (DeclId, usize)>,
    /// Method calls on a bounded type parameter inside a generic body: call expr -> method takes `mut self`.
    pub bound_calls: HashMap<ExprId, bool>,
    pub reflects: HashMap<ExprId, Reflect>,
    /// Decls created by the compiler (generic instances, reflection entry structs); not user source.
    pub synthetic_decls: HashSet<DeclId>,
    pub field_info_decl: Option<DeclId>,
    /// The built-in `Schema`, `SchemaType`, `SchemaField`, `SchemaVariant` structs, once used.
    pub schema_decls: Option<[DeclId; 4]>,
    /// Tables of every `@schema` use (`Reflect::Schema` indexes them).
    pub schemas: Vec<SchemaTable>,
    /// Embedded files (resolved by `embed::resolve_all`; alignments and UTF-8 uses filled in by the binder).
    pub embeds: crate::embed::Embeds,
    pub embed_uses: HashMap<ExprId, EmbedUse>,
    /// The built-in `EmbedFile { string name; u8[] data; }` struct, once used.
    pub embed_file_decl: Option<DeclId>,
    /// Fields of the implicit `ctx` (index 0 is the built-in `temp`).
    pub ctx_fields: Vec<CtxFieldInfo>,
    pub par_fors: HashMap<StmtId, ParInfo>,
    pub spawns: HashMap<ExprId, SpawnInfo>,
    /// The program uses `parallel for`, `scope`/`spawn`, `Mutex` or `Parallel.*`: link the job runtime.
    pub uses_threads: bool,
    /// Modules of a `ReplaceC` custom kind (spec/20-module-kinds.md): their functions get no C (set by the driver).
    pub replaced_modules: HashSet<ModuleId>,
    /// Extra C snippets emitted by module kinds (`EmitCtx.add_c`), spliced into the program's C output.
    pub kind_c_snippets: Vec<String>,
    /// Validated compile-time lane indices for SIMD `swizzle` / `shuffle` calls.
    pub simd_shuffles: HashMap<ExprId, Vec<i32>>,
    next_decl: u32,
    pending_decls: Vec<(DeclId, PendingDecl)>,
    pending_funcs: Vec<FuncId>,
}

impl Sema {
    pub fn ty(&self, e: ExprId) -> TypeId {
        self.expr_ty[e.idx()]
    }

    pub fn type_name(&self, t: TypeId) -> String {
        match self.types.get(t) {
            Type::CppRecord { header, record } => return self.cpp_headers[*header].records[*record].qualified_name.clone(),
            Type::CppEnum { header, enum_idx } => return self.cpp_headers[*header].enums[*enum_idx].qualified_name.clone(),
            Type::Ptr { pointee, mutable, nullable } if matches!(self.types.get(*pointee), Type::CppRecord { .. } | Type::CppEnum { .. }) => {
                let inner = self.type_name(*pointee);
                let m = if *mutable { "mut " } else { "" };
                return if *nullable { format!("{m}{inner}?") } else { format!("{m}{inner}*") };
            }
            _ => {}
        }
        self.types.display(
            t,
            &|d| {
                self.structs
                    .get(&d)
                    .map(|s| s.name.clone())
                    .or_else(|| self.enums.get(&d).map(|e| e.name.clone()))
                    .or_else(|| self.distincts.get(&d).map(|x| x.name.clone()))
                    .or_else(|| self.ifaces.get(&d).map(|e| e.name.clone()))
                    .unwrap_or_else(|| "?".into())
            },
            &|i| self.type_params[i as usize].name.clone(),
        )
    }

    /// Unwraps `Type::Distinct` transitively to its underlying primitive type, or returns `t` unchanged.
    /// Use for representation, operators, bounds, and C lowering — never for type equality.
    pub fn underlying(&self, mut t: TypeId) -> TypeId {
        let mut steps = 0;
        while let Type::Distinct(d) = self.types.get(t) {
            steps += 1;
            if steps > self.distincts.len() {
                return TypePool::ERROR;
            }
            let Some(info) = self.distincts.get(d) else { break };
            if info.base == TypePool::ERROR || info.base == t {
                return TypePool::ERROR;
            }
            t = info.base;
        }
        t
    }

    /// Where the zero value of `t` would hold a null non-null pointer, interface or function pointer:
    /// `Some("")` for `t` itself, `Some(".h.p")` or `Some("[..].p")` for a part of it, `None` when zeroed
    /// memory is a valid `t`. A zeroed tagged union is its variant with discriminant 0, so only that
    /// variant's payload counts. Type parameters count as valid (generic bodies are checked once).
    pub fn zero_null_path(&self, t: TypeId) -> Option<String> {
        self.zero_null_path_in(t, 0)
    }

    fn zero_null_path_in(&self, t: TypeId, depth: u32) -> Option<String> {
        if depth > 32 {
            return None;
        }
        let fields_path = |fields: &[FieldInfo]| fields.iter().find_map(|f| self.zero_null_path_in(f.ty, depth + 1).map(|p| format!(".{}{p}", f.name)));
        match self.types.get(t) {
            Type::Ptr { nullable: false, .. } | Type::Iface { nullable: false, .. } | Type::Fn { nullable: false, .. } => Some(String::new()),
            Type::Array { elem, len } if *len > 0 => self.zero_null_path_in(*elem, depth + 1).map(|p| format!("[..]{p}")),
            Type::Struct(d) => self.structs.get(d).filter(|s| !s.generic).and_then(|s| fields_path(&s.fields)),
            Type::Enum(d) => {
                let info = self.enums.get(d).filter(|e| e.is_tagged && !e.generic)?;
                let v = info.variants.iter().find(|v| v.discr == 0)?;
                fields_path(&v.fields)
            }
            Type::Mutex(inner) | Type::Atomic(inner) => self.zero_null_path_in(*inner, depth + 1),
            _ => None,
        }
    }

    /// True if `t` mentions an unresolved generic type parameter (such types are never emitted).
    pub fn has_param(&self, t: TypeId) -> bool {
        self.types.has_param(t, &|d| self.inst_of.get(&d).map(|i| i.args.clone()))
    }

    /// True if values of type `t` support `==` / `!=` (numbers, `bool`, `char`, `string`, pointers,
    /// `null`, simple enums, plain structs whose fields are all `eq`, and `eq`-bounded type params).
    pub fn is_eq(&self, t: TypeId) -> bool {
        self.is_eq_rec(t, &mut Vec::new())
    }

    fn is_eq_rec(&self, t: TypeId, seen: &mut Vec<DeclId>) -> bool {
        match self.types.get(t) {
            Type::Int(_) | Type::F32 | Type::F64 | Type::CChar | Type::Bool | Type::String | Type::Ptr { .. } | Type::Null | Type::Error => true,
            Type::Enum(d) => self.enums.get(d).is_some_and(|e| !e.is_tagged),
            Type::Distinct(d) => self.distincts.get(d).is_some_and(|i| self.is_eq_rec(i.base, seen)),
            Type::Param(p) => self.type_params[*p as usize].ops >= OpBound::Eq,
            Type::Struct(d) => {
                let d = *d;
                if seen.contains(&d) {
                    return false;
                }
                let Some(info) = self.structs.get(&d) else { return false };
                seen.push(d);
                let ok = info.fields.iter().all(|f| self.is_eq_rec(f.ty, seen));
                seen.pop();
                ok
            }
            _ => false,
        }
    }

    /// The generic definition a struct/enum instance was created from (the decl itself otherwise).
    pub fn origin(&self, d: DeclId) -> DeclId {
        self.inst_of.get(&d).map(|i| i.origin).unwrap_or(d)
    }

    pub fn local(&self, l: LocalId) -> &LocalInfo {
        &self.locals[l.0 as usize]
    }

    pub fn func(&self, f: FuncId) -> &FuncInfo {
        &self.funcs[f.0 as usize]
    }

    pub fn global(&self, g: GlobalId) -> &GlobalInfo {
        &self.globals[g.0 as usize]
    }

    pub fn struct_of(&self, t: TypeId) -> Option<DeclId> {
        match self.types.get(t) {
            Type::Struct(d) | Type::Enum(d) | Type::Distinct(d) => Some(*d),
            Type::Ptr { pointee, .. } => match self.types.get(*pointee) {
                Type::Struct(d) | Type::Enum(d) | Type::Distinct(d) => Some(*d),
                _ => None,
            },
            _ => None,
        }
    }

    pub fn c_field_type(&mut self, c_type: &str, field: &str) -> Option<TypeId> {
        for i in 0..self.headers.len() {
            if let Some(fields) = self.headers[i].records.get(c_type) {
                let q = fields.iter().find(|(n, _)| n == field)?.1.clone();
                let mut types = std::mem::take(&mut self.types);
                let t = self.headers[i].resolve(&q, &mut types);
                self.types = types;
                return Some(t);
            }
        }
        None
    }

    /// Whether values of `t` are plain data that cannot carry a pointer: numbers, `bool`, simple enums,
    /// distinct types, and arrays and structs (Vex or C) of plain data. Used to trust C functions whose
    /// whole signature is plain data (the `safe` module kind).
    pub fn is_plain_data(&self, t: TypeId) -> bool {
        self.plain_depth(t, 0)
    }

    fn plain_depth(&self, t: TypeId, depth: u32) -> bool {
        if depth > 32 {
            return false;
        }
        match self.types.get(t) {
            Type::Void | Type::Bool | Type::Int(_) | Type::F32 | Type::F64 | Type::CChar | Type::Distinct(_) | Type::CppEnum { .. } | Type::Simd { .. } => true,
            Type::Array { elem, .. } => self.plain_depth(*elem, depth + 1),
            Type::Struct(d) => self.structs.get(d).is_some_and(|s| s.fields.iter().all(|f| self.plain_depth(f.ty, depth + 1))),
            Type::Enum(d) => self.enums.get(d).is_some_and(|e| !e.is_tagged),
            Type::CNamed(name) => self.headers.iter().any(|h| (h.records.contains_key(name) || h.typedefs.contains_key(name)) && h.is_plain_data(name)),
            _ => false,
        }
    }

    pub fn c_record_known(&self, c_type: &str) -> bool {
        self.headers.iter().any(|h| h.records.contains_key(c_type))
    }
}

/// Binder input. The AST is mutable because generic instances are cloned into it during binding (M6). `embeds` comes
/// from embed::resolve_all and is moved into Sema::embeds.
pub struct BindInput<'a> {
    pub ast: &'a mut AstPool,
    pub entry: ModuleId,
    pub module_by_path: &'a HashMap<String, ModuleId>,
    pub headers: Vec<(DeclId, Result<CHeader, String>)>,
    pub cpp_headers: Vec<(DeclId, Result<CppHeader, String>)>,
    pub embeds: crate::embed::Embeds,
}

/// Collects items, resolves signatures and checks bodies, then runs monomorphization rounds (materialize reserved
/// decls, check new generic instances) until none remain; finally orders structs and records reflection.
pub fn bind(input: BindInput, diags: &mut Diagnostics) -> Sema {
    let BindInput { ast, entry, module_by_path, headers, cpp_headers, embeds } = input;
    let mut sema = Sema {
        embeds,
        expr_ty: vec![TypePool::ERROR; ast.exprs.len()],
        expr_res: vec![Res::None; ast.exprs.len()],
        module_items: vec![HashMap::new(); ast.modules.len()],
        import_bindings: vec![HashMap::new(); ast.modules.len()],
        import_modules: vec![HashMap::new(); ast.modules.len()],
        next_decl: ast.decls.len() as u32,
        ..Default::default()
    };
    {
        let mut b = Binder::new(ast, &mut sema, diags, entry);
        b.collect(module_by_path, headers, cpp_headers);
        b.resolve_signatures();
        b.check_bodies();
    }
    // Monomorphization: clone each requested generic instance into the AST and check it with concrete types,
    // until no new instances appear.
    let mut rounds = 0;
    loop {
        materialize(ast, &mut sema);
        let pending = std::mem::take(&mut sema.pending_funcs);
        if pending.is_empty() {
            break;
        }
        rounds += 1;
        if rounds > 64 {
            let f = &sema.funcs[pending[0].0 as usize];
            let span = f.inst.as_ref().and_then(|(o, _)| sema.funcs[o.0 as usize].decl).and_then(|d| ast.decl(d).name()).map(|n| n.span);
            if let Some(span) = span {
                diags.push(
                    Diagnostic::error("E0834", format!("generic instantiation of `{}` does not terminate", f.name), span, "instantiated recursively with ever-growing types")
                        .with_note("a generic function calls itself with a larger type argument, e.g. `f<T*>` inside `f<T>`"),
                );
            }
            break;
        }
        let mut b = Binder::new(ast, &mut sema, diags, entry);
        for f in pending {
            b.check_instance(f);
        }
    }
    {
        let mut b = Binder::new(ast, &mut sema, diags, entry);
        b.order_structs();
        b.finish_reflection();
        b.check_unused_imports();
    }
    materialize(ast, &mut sema);
    sema
}

/// Appends the decls reserved during binding (generic instances, synthesized structs) to the AST at their reserved ids.
fn materialize(ast: &mut AstPool, sema: &mut Sema) {
    for (id, p) in std::mem::take(&mut sema.pending_decls) {
        debug_assert_eq!(id.idx(), ast.decls.len());
        let decl = match p {
            PendingDecl::Copy(d) => d,
            PendingDecl::CloneFunc(origin) => ast.clone_func_decl(origin),
        };
        ast.add_decl(decl);
    }
    sema.expr_ty.resize(ast.exprs.len(), TypePool::ERROR);
    sema.expr_res.resize(ast.exprs.len(), Res::None);
}

struct Binder<'a> {
    ast: &'a AstPool,
    sema: &'a mut Sema,
    diags: &'a mut Diagnostics,
    module: ModuleId,
    entry: ModuleId,
    scopes: Vec<HashMap<String, LocalId>>,
    loop_depth: u32,
    /// Span of the innermost enclosing `match` inside the current loop (cleared by nested loops).
    in_match: Option<Span>,
    in_defer: bool,
    in_test: bool,
    current_ret: TypeId,
    /// Generic parameter names in scope: definition checks map them to `Type::Param`, instances to concrete types.
    type_env: Vec<(String, TypeId)>,
    /// Checking a monomorphized instance: method calls on type arguments go through interface conformances,
    /// so the concrete methods may be private to another module.
    in_instance: bool,
    /// Defer interface/operator bound checks during `resolve_signatures` until `check_impls` has run.
    defer_bounds: bool,
    pending_bounds: Vec<(TypeId, u32, Span)>,
    /// Inside a `parallel for` body: the `loop_depth` of its own loop (for E0906 on `break`).
    par_loop: Option<u32>,
    /// Number of enclosing `scope` blocks (reset inside a `parallel for` body).
    spawn_scopes: u32,
    /// Why `try` / `catch` cannot appear here (E0882), if they cannot.
    no_try: Option<&'static str>,
}

fn is_literal(ast: &AstPool, e: ExprId) -> bool {
    match &ast.expr(e).kind {
        ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Char(_) => true,
        ExprKind::Unary { op: UnOp::Neg | UnOp::BitNot, operand } => is_literal(ast, *operand),
        ExprKind::Binary { op, lhs, rhs } if !op.is_comparison() && !op.is_logical() => is_literal(ast, *lhs) && is_literal(ast, *rhs),
        _ => false,
    }
}

impl<'a> Binder<'a> {
    fn new(ast: &'a AstPool, sema: &'a mut Sema, diags: &'a mut Diagnostics, entry: ModuleId) -> Self {
        Binder {
            ast,
            sema,
            diags,
            module: entry,
            entry,
            scopes: Vec::new(),
            loop_depth: 0,
            in_match: None,
            in_defer: false,
            in_test: false,
            current_ret: TypePool::VOID,
            type_env: Vec::new(),
            in_instance: false,
            defer_bounds: false,
            pending_bounds: Vec::new(),
            par_loop: None,
            spawn_scopes: 0,
            no_try: Some("not inside a function body"),
        }
    }

    fn err(&mut self, d: Diagnostic) {
        self.diags.push(d);
    }

    /// Name span of a decl; compiler-created decls (possibly not yet materialized) map to their generic origin.
    fn decl_span(&self, d: DeclId) -> Span {
        let d = self.sema.origin(d);
        if d.idx() < self.ast.decls.len() {
            self.ast.decl(d).name().map(|n| n.span).unwrap_or_default()
        } else {
            Span::default()
        }
    }

    /// Reserves a DeclId for a compiler-created decl; it is appended to the AST after the current round.
    fn reserve_decl(&mut self, p: PendingDecl) -> DeclId {
        let id = DeclId(self.sema.next_decl);
        self.sema.next_decl += 1;
        self.sema.pending_decls.push((id, p));
        self.sema.synthetic_decls.insert(id);
        id
    }

    fn tn(&self, t: TypeId) -> String {
        self.sema.type_name(t)
    }

    fn c_prefix(&self, m: ModuleId) -> String {
        self.ast.module(m).c_prefix()
    }

    fn collect(
        &mut self,
        module_by_path: &HashMap<String, ModuleId>,
        headers: Vec<(DeclId, Result<CHeader, String>)>,
        cpp_headers: Vec<(DeclId, Result<CppHeader, String>)>,
    ) {
        let mut header_results: HashMap<DeclId, Result<CHeader, String>> = headers.into_iter().collect();
        let mut header_index: HashMap<String, usize> = HashMap::new();
        let mut cpp_results: HashMap<DeclId, Result<CppHeader, String>> = cpp_headers.into_iter().collect();
        let mut cpp_index: HashMap<String, usize> = HashMap::new();
        let mut seen_per_mod: Vec<HashMap<String, Span>> = vec![HashMap::new(); self.ast.modules.len()];
        let mut method_names: Vec<HashSet<String>> = vec![HashSet::new(); self.ast.modules.len()];
        if self.sema.ctx_fields.is_empty() {
            let ty = self.sema.types.ptr(TypePool::ARENA, true, false);
            self.sema.ctx_fields.push(CtxFieldInfo { name: "temp".into(), c_name: "temp".into(), module: None, ty, is_pub: true, decl: None, span: Span::default() });
        }

        // Pass 1: Collect each module's own declarations (structs, enums, functions, globals, @c_import)
        for mi in 0..self.ast.modules.len() {
            let m = ModuleId(mi as u32);
            for &d in &self.ast.module(m).decls {
                let decl = self.ast.decl(d);
                if matches!(decl.kind, DeclKind::Import { .. } | DeclKind::StaticAssert { .. }) {
                    continue;
                }
                if let DeclKind::Context { fields, .. } = &decl.kind {
                    self.collect_context(d, m, decl.is_pub, fields);
                    continue;
                }
                if let DeclKind::Test { name, should_panic, .. } = &decl.kind {
                    let idx = self.sema.tests.len();
                    self.sema.tests.push(TestInfo {
                        name: name.clone(),
                        c_name: format!("_vx_test_{idx}_{}", self.c_prefix(m)),
                        module_dotted: self.ast.module(m).dotted(),
                        should_panic: should_panic.clone(),
                        decl: d,
                    });
                    continue;
                }
                if let DeclKind::Func { owner: Some(_), generics, .. } = &decl.kind {
                    self.register_type_params(d, generics);
                    self.register_func(d, m);
                    continue;
                }
                let Some(name) = decl.name() else { continue };
                let is_method = matches!(&decl.kind, DeclKind::Func { params, .. } if params.first().is_some_and(|p| p.is_self));
                if let Some(prev) = seen_per_mod[mi].get(&name.name) {
                    // Methods of different types may share a name (`area` for `Circle` and `Rect`); the plain
                    // function name refers to the first one. Duplicate methods on one type are E0592.
                    if !(is_method && method_names[mi].contains(&name.name)) {
                        let d = Diagnostic::error("E0428", format!("the name `{}` is defined multiple times", name.name), name.span, "redefined here")
                            .with_label(*prev, "previous definition here");
                        self.err(d);
                    }
                    if let DeclKind::Func { generics, .. } = &decl.kind {
                        self.register_type_params(d, generics);
                        self.register_func(d, m);
                    }
                    continue;
                }
                if is_method {
                    method_names[mi].insert(name.name.clone());
                }
                seen_per_mod[mi].insert(name.name.clone(), name.span);
                let item = match &decl.kind {
                    DeclKind::Struct { name, generics, .. } => {
                        self.register_type_params(d, generics);
                        self.sema.structs.insert(
                            d,
                            StructInfo {
                                name: name.name.clone(),
                                c_name: format!("{}_{}", self.c_prefix(m), name.name),
                                module: m,
                                is_pub: decl.is_pub,
                                fields: Vec::new(),
                                generic: !generics.is_empty(),
                                auto_pad: decl.attrs.iter().any(|u| u.path.len() == 1 && u.path[0].name == "auto_pad"),
                            },
                        );
                        Item::Struct(d)
                    }
                    DeclKind::Interface { name, .. } => {
                        if OpBound::from_name(&name.name).is_some() || name.name == "plain" {
                            self.err(Diagnostic::error("E0428", format!("`{}` is reserved for the built-in operator bound", name.name), name.span, "reserved name"));
                        }
                        self.sema.ifaces.insert(
                            d,
                            IfaceInfo { name: name.name.clone(), c_name: format!("{}_{}", self.c_prefix(m), name.name), module: m, is_pub: decl.is_pub, methods: Vec::new() },
                        );
                        Item::Iface(d)
                    }
                    DeclKind::Attribute { name, .. } => {
                        self.sema.structs.insert(
                            d,
                            StructInfo {
                                name: name.name.clone(),
                                c_name: format!("{}_{}", self.c_prefix(m), name.name),
                                module: m,
                                is_pub: decl.is_pub,
                                fields: Vec::new(),
                                generic: false,
                                auto_pad: false,
                            },
                        );
                        self.sema.attributes.insert(d, AttrInfo { name: name.name.clone(), module: m, is_pub: decl.is_pub, target: AttrTargetKind::Any, entry: None });
                        Item::Attr(d)
                    }
                    DeclKind::Enum { name, generics, variants } => {
                        self.register_type_params(d, generics);
                        let is_tagged = variants.iter().any(|v| !v.fields.is_empty());
                        self.sema.enums.insert(
                            d,
                            EnumInfo {
                                name: name.name.clone(),
                                c_name: format!("{}_{}", self.c_prefix(m), name.name),
                                module: m,
                                is_pub: decl.is_pub,
                                is_tagged,
                                variants: Vec::new(),
                                generic: !generics.is_empty(),
                            },
                        );
                        Item::Enum(d)
                    }
                    DeclKind::Distinct { name, .. } => {
                        self.sema.distincts.insert(
                            d,
                            DistinctInfo {
                                name: name.name.clone(),
                                c_name: format!("{}_{}", self.c_prefix(m), name.name),
                                module: m,
                                is_pub: decl.is_pub,
                                base: TypePool::ERROR,
                                span: name.span,
                            },
                        );
                        Item::Distinct(d)
                    }
                    DeclKind::Test { .. } | DeclKind::Import { .. } | DeclKind::StaticAssert { .. } | DeclKind::Context { .. } => unreachable!(),
                    DeclKind::Func { generics, .. } => {
                        self.register_type_params(d, generics);
                        Item::Func(self.register_func(d, m))
                    }
                    DeclKind::Global { binding, .. } => {
                        let id = GlobalId(self.sema.globals.len() as u32);
                        self.sema.globals.push(GlobalInfo {
                            name: binding.name.name.clone(),
                            c_name: format!("{}_{}", self.c_prefix(m), binding.name.name),
                            module: m,
                            ty: TypePool::ERROR,
                            mutable: binding.mutable,
                            is_pub: decl.is_pub,
                            decl: d,
                            span: binding.name.span,
                        });
                        self.sema.decl_global.insert(d, id);
                        Item::Global(id)
                    }
                    DeclKind::CImport { header, header_span, .. } => {
                        if let Some(&idx) = header_index.get(header) {
                            Item::CNs(idx)
                        } else {
                            match header_results.remove(&d) {
                                Some(Ok(h)) => {
                                    let idx = self.sema.headers.len();
                                    self.sema.headers.push(h);
                                    self.sema.c_includes.push(header.clone());
                                    header_index.insert(header.clone(), idx);
                                    Item::CNs(idx)
                                }
                                Some(Err(msg)) => {
                                    let mut diag = Diagnostic::error("E0460", format!("failed to import C header `{header}`"), *header_span, "clang could not parse this header")
                                        .with_help("check the header name and pass include directories with `-I <dir>`");
                                    for line in msg.lines() {
                                        diag = diag.with_note(line.to_string());
                                    }
                                    self.err(diag);
                                    continue;
                                }
                                None => continue,
                            }
                        }
                    }
                    DeclKind::CppImport { header, header_span, .. } => {
                        if let Some(&idx) = cpp_index.get(header) {
                            Item::CppNs { header: idx, ns: 0 }
                        } else {
                            match cpp_results.remove(&d) {
                                Some(Ok(h)) => {
                                    let idx = self.sema.cpp_headers.len();
                                    self.sema.cpp_headers.push(h);
                                    self.sema.cpp_includes.push(header.clone());
                                    cpp_index.insert(header.clone(), idx);
                                    Item::CppNs { header: idx, ns: 0 }
                                }
                                Some(Err(msg)) => {
                                    let mut diag = Diagnostic::error("E0461", format!("failed to import C++ header `{header}`"), *header_span, "clang++ could not parse this header")
                                        .with_help("check the header name, include directories (`-I` / `[cpp] include_dirs`), and C++ standard (`[cpp] std`)");
                                    for line in msg.lines() {
                                        diag = diag.with_note(line.to_string());
                                    }
                                    self.err(diag);
                                    continue;
                                }
                                None => continue,
                            }
                        }
                    }
                };
                self.sema.module_items[mi].insert(name.name.clone(), item);
            }
        }

        // Pass 2: Resolve `import a.b;`, `import a.b.*;`, and `import a.b.Item [as Alias];`
        for (mi, seen) in seen_per_mod.iter_mut().enumerate() {
            let m = ModuleId(mi as u32);
            for &d in &self.ast.module(m).decls {
                let decl = self.ast.decl(d);
                let DeclKind::Import { path, glob, alias } = &decl.kind else { continue };
                let dotted = path.iter().map(|i| i.name.as_str()).collect::<Vec<_>>().join(".");
                if let Some(gspan) = glob {
                    let span = path.first().unwrap().span.to(*gspan);
                    let Some(&target) = module_by_path.get(&dotted) else {
                        self.err(Diagnostic::error("E0432", format!("unresolved import `{dotted}.*`"), span, "no such module"));
                        continue;
                    };
                    let mut exported: Vec<(String, Item)> = self.sema.module_items[target.idx()]
                        .iter()
                        .filter_map(|(k, &it)| {
                            if self.item_is_pub(it) && self.item_owner_module(it) == Some(target) {
                                Some((k.clone(), it))
                            } else {
                                None
                            }
                        })
                        .collect();
                    exported.sort_by(|a, b| a.0.cmp(&b.0));
                    let mut any_inserted = false;
                    for (iname, it) in exported {
                        if let Some(prev) = seen.get(&iname) {
                            let d = Diagnostic::error("E0428", format!("the name `{iname}` is defined multiple times"), span, "imported via `.*` here")
                                .with_label(*prev, "previous definition here");
                            self.err(d);
                            continue;
                        }
                        seen.insert(iname.clone(), span);
                        self.sema.import_bindings[mi].insert(iname.clone(), d);
                        self.sema.module_items[mi].insert(iname, it);
                        any_inserted = true;
                    }
                    self.sema.import_modules[mi].entry(target).or_default().push(d);
                    if !decl.is_pub && (any_inserted || self.sema.ctx_fields.iter().any(|f| f.is_pub && f.module == Some(target))) {
                        self.sema.resolved_imports.push((m, d));
                    }
                    continue;
                }

                let bind_ident = alias.as_ref().unwrap_or_else(|| path.last().unwrap());
                if let Some(prev) = seen.get(&bind_ident.name) {
                    let d = Diagnostic::error("E0428", format!("the name `{}` is defined multiple times", bind_ident.name), bind_ident.span, "redefined here")
                        .with_label(*prev, "previous definition here");
                    self.err(d);
                    continue;
                }

                if let Some(&target) = module_by_path.get(&dotted) {
                    seen.insert(bind_ident.name.clone(), bind_ident.span);
                    self.sema.import_bindings[mi].insert(bind_ident.name.clone(), d);
                    self.sema.import_modules[mi].entry(target).or_default().push(d);
                    self.sema.module_items[mi].insert(bind_ident.name.clone(), Item::Module(target));
                    if !decl.is_pub {
                        self.sema.resolved_imports.push((m, d));
                    }
                } else if path.len() >= 2 {
                    let parent_dotted = path[..path.len() - 1].iter().map(|i| i.name.as_str()).collect::<Vec<_>>().join(".");
                    let item_ident = path.last().unwrap();
                    if let Some(&target) = module_by_path.get(&parent_dotted) {
                        match self.lookup_item(target, &item_ident.name) {
                            Some(it)
                                if matches!(it, Item::Struct(_) | Item::Enum(_) | Item::Distinct(_) | Item::Func(_) | Item::Global(_) | Item::Iface(_) | Item::Attr(_))
                                    && self.item_owner_module(it) == Some(target) =>
                            {
                                let (is_pub, what, decl_opt) = self.item_vis_info(it);
                                self.check_pub(is_pub, what, item_ident, decl_opt);
                                seen.insert(bind_ident.name.clone(), bind_ident.span);
                                self.sema.import_bindings[mi].insert(bind_ident.name.clone(), d);
                                self.sema.module_items[mi].insert(bind_ident.name.clone(), it);
                                if !decl.is_pub {
                                    self.sema.resolved_imports.push((m, d));
                                }
                            }
                            _ => {
                                self.err(Diagnostic::error(
                                    "E0432",
                                    format!("unresolved import `{dotted}`: no item `{}` in module `{parent_dotted}`", item_ident.name),
                                    item_ident.span,
                                    "not found in module",
                                ));
                            }
                        }
                    } else {
                        let span = path.first().unwrap().span.to(path.last().unwrap().span);
                        self.err(Diagnostic::error("E0432", format!("unresolved import `{dotted}`"), span, "no such module"));
                    }
                } else {
                    let span = path.first().unwrap().span.to(path.last().unwrap().span);
                    self.err(Diagnostic::error("E0432", format!("unresolved import `{dotted}`"), span, "no such module"));
                }
            }
        }
    }

    /// Creates the FuncInfo for a function decl; same-named methods of other types get a unique C name (renamed to
    /// `mod_Type_method` once the receiver is known).
    fn register_func(&mut self, d: DeclId, m: ModuleId) -> FuncId {
        let decl = self.ast.decl(d);
        let DeclKind::Func { owner, name, generics, params, .. } = &decl.kind else { unreachable!() };
        let is_main = owner.is_none() && m == self.entry && name.name == "main";
        // `@consumes` frees the first parameter, `@consumes("p")` the one named `p` (checked in `check_decl_attrs`).
        let consumes = decl.attrs.iter().find(|u| u.path.len() == 1 && u.path[0].name == "consumes").and_then(|u| match u.args.first() {
            None => (!params.is_empty()).then_some(0),
            Some((_, e)) => match &self.ast.expr(*e).kind {
                ExprKind::Str(s) => params.iter().position(|p| p.binding.name.name.as_bytes() == s.as_slice()),
                _ => None,
            },
        });
        let mut c_name = if is_main {
            "main".to_string()
        } else if let Some(o) = owner {
            format!("{}_{}_{}", self.c_prefix(m), o.name, name.name)
        } else {
            format!("{}_{}", self.c_prefix(m), name.name)
        };
        // A second method with the same name (on another type) gets a unique C name.
        if self.sema.funcs.iter().any(|f| f.c_name == c_name) {
            c_name = format!("{c_name}_{}", d.0);
        }
        let id = FuncId(self.sema.funcs.len() as u32);
        self.sema.funcs.push(FuncInfo {
            name: name.name.clone(),
            c_name,
            module: Some(m),
            is_pub: decl.is_pub,
            decl: Some(d),
            owner: None,
            params: Vec::new(),
            ret: TypePool::VOID,
            variadic: false,
            self_kind: None,
            used: is_main,
            is_main,
            is_borrow: decl.attrs.iter().any(|u| u.path.len() == 1 && matches!(u.path[0].name.as_str(), "borrow" | "view")),
            is_view: decl.attrs.iter().any(|u| u.path.len() == 1 && u.path[0].name == "view"),
            consumes,
            generic: !generics.is_empty(),
            inst: None,
        });
        self.sema.decl_func.insert(d, id);
        id
    }

    fn item_is_pub(&self, it: Item) -> bool {
        self.item_vis_info(it).0
    }

    fn item_owner_module(&self, it: Item) -> Option<ModuleId> {
        match it {
            Item::Struct(d) => Some(self.sema.structs[&d].module),
            Item::Enum(d) => Some(self.sema.enums[&d].module),
            Item::Distinct(d) => Some(self.sema.distincts[&d].module),
            Item::Func(f) => self.sema.func(f).module,
            Item::Global(g) => Some(self.sema.global(g).module),
            Item::Iface(d) => Some(self.sema.ifaces[&d].module),
            Item::Attr(d) => Some(self.sema.attributes[&d].module),
            Item::Module(_) | Item::CNs(_) | Item::CppNs { .. } | Item::CppRecord { .. } | Item::CppEnum { .. } => None,
        }
    }

    fn item_vis_info(&self, it: Item) -> (bool, &'static str, Option<DeclId>) {
        match it {
            Item::Struct(d) => (self.sema.structs[&d].is_pub, "struct", Some(d)),
            Item::Enum(d) => (self.sema.enums[&d].is_pub, "enum", Some(d)),
            Item::Distinct(d) => (self.sema.distincts[&d].is_pub, "distinct type", Some(d)),
            Item::Func(f) => (self.sema.func(f).is_pub, "function", self.sema.func(f).decl),
            Item::Global(g) => (self.sema.global(g).is_pub, "global", Some(self.sema.global(g).decl)),
            Item::Iface(d) => (self.sema.ifaces[&d].is_pub, "interface", Some(d)),
            Item::Attr(d) => (self.sema.attributes[&d].is_pub, "attribute", Some(d)),
            Item::Module(_) | Item::CNs(_) | Item::CppNs { .. } | Item::CppRecord { .. } | Item::CppEnum { .. } => (false, "namespace", None),
        }
    }

    fn lookup_item(&self, m: ModuleId, name: &str) -> Option<Item> {
        let it = self.sema.module_items[m.idx()].get(name).copied()?;
        if let Some(&decl_id) = self.sema.import_bindings[m.idx()].get(name) {
            self.sema.used_imports.borrow_mut().insert(decl_id);
        }
        Some(it)
    }

    /// Emits W0006 warnings for resolved non-pub imports (excluding module-kind preludes and generated doc test
    /// modules) that were never referenced during binding.
    fn check_unused_imports(&mut self) {
        let imports = std::mem::take(&mut self.sema.resolved_imports);
        let used = self.sema.used_imports.borrow();
        let mut warns = Vec::new();
        for (m, d) in imports {
            if used.contains(&d) {
                continue;
            }
            let DeclKind::Import { path, glob, alias } = &self.ast.decl(d).kind else { continue };
            let Some(first) = path.first() else { continue };
            if self.ast.module(m).kind.as_ref().is_some_and(|k| k.span == first.span) {
                continue;
            }
            // Doc test modules import the documented module for every snippet, used or not.
            if self.ast.module(m).path.first().is_some_and(|i| i.name == crate::doctest::DOCTEST_MODULE) {
                continue;
            }
            let dotted = path.iter().map(|i| i.name.as_str()).collect::<Vec<_>>().join(".");
            let (label, end_span) = if let Some(gspan) = glob {
                (format!("{dotted}.*"), *gspan)
            } else if let Some(al) = alias {
                (format!("{dotted} as {}", al.name), al.span)
            } else {
                (dotted, path.last().unwrap().span)
            };
            let span = first.span.to(end_span);
            warns.push(Diagnostic::warning("W0006", format!("unused import `{label}`"), span, "this import is never used"));
        }
        drop(used);
        for w in warns {
            self.err(w);
        }
    }

    fn prim_type(&mut self, name: &str) -> Option<TypeId> {
        let t = match name {
            "void" => Type::Void,
            "bool" => Type::Bool,
            "int" | "i32" => Type::Int(IntKind::I32),
            "uint" | "u32" => Type::Int(IntKind::U32),
            "i8" => Type::Int(IntKind::I8),
            "i16" => Type::Int(IntKind::I16),
            "i64" => Type::Int(IntKind::I64),
            "u8" | "byte" => Type::Int(IntKind::U8),
            "u16" => Type::Int(IntKind::U16),
            "u64" => Type::Int(IntKind::U64),
            "usize" => Type::Int(IntKind::Usize),
            "isize" => Type::Int(IntKind::Isize),
            "f32" | "float" => Type::F32,
            "f64" | "double" => Type::F64,
            "char" => Type::CChar,
            "string" => Type::String,
            "Arena" => Type::Arena,
            _ => return self.sema.types.simd_from_name(name),
        };
        Some(self.sema.types.intern(t))
    }

    fn resolve_type(&mut self, te: TypeExprId) -> TypeId {
        let t = self.resolve_type_inner(te);
        self.sema.type_expr_ty.insert(te, t);
        t
    }

    fn resolve_type_inner(&mut self, te: TypeExprId) -> TypeId {
        let texpr = self.ast.ty(te).clone();
        match &texpr.kind {
            TypeExprKind::Infer => {
                self.err(Diagnostic::error("E0282", "`var` is only allowed for local variables", texpr.span, "type must be written out here"));
                TypePool::ERROR
            }
            TypeExprKind::Generic { path, args } => {
                if path.len() == 1 && matches!(path[0].name.as_str(), "atomic" | "Mutex" | "Job") && self.lookup_item(self.module, &path[0].name).is_none() {
                    return self.concurrency_type(&path[0], args, texpr.span);
                }
                self.resolve_generic_type(path, args, texpr.span)
            }
            TypeExprKind::Mut(inner) => {
                let t = self.resolve_type(*inner);
                match self.sema.types.get(t).clone() {
                    Type::Iface { decl, nullable, .. } => self.sema.types.intern(Type::Iface { decl, mutable: true, nullable }),
                    _ => t,
                }
            }
            TypeExprKind::Fn { params, ret } => {
                let mut ps = Vec::new();
                for p in params {
                    let t = self.resolve_type(*p);
                    if t == TypePool::VOID {
                        self.err(Diagnostic::error("E0277", "function pointer parameters cannot have type `void`", self.ast.ty(*p).span, "invalid parameter type"));
                    }
                    ps.push(t);
                }
                let r = self.resolve_type(*ret);
                self.sema.types.intern(Type::Fn { params: ps, ret: r, nullable: false })
            }
            TypeExprKind::Ptr { inner, mutable, nullable } => {
                let p = self.resolve_type(*inner);
                if p == TypePool::ERROR {
                    return p;
                }
                if *nullable {
                    // `Iface?` / `mut Iface?` and `(fn(..) -> R)?` are nullable interface values / function pointers.
                    match self.sema.types.get(p).clone() {
                        Type::Iface { decl, mutable: m, .. } => return self.sema.types.intern(Type::Iface { decl, mutable: m || *mutable, nullable: true }),
                        Type::Fn { params, ret, .. } => return self.sema.types.intern(Type::Fn { params, ret, nullable: true }),
                        _ => {}
                    }
                }
                self.sema.types.ptr(p, *mutable, *nullable)
            }
            TypeExprKind::Array { inner, len } => {
                let elem = self.resolve_type(*inner);
                if elem == TypePool::ERROR {
                    return elem;
                }
                if elem == TypePool::VOID {
                    self.err(Diagnostic::error("E0277", "array elements cannot have type `void`", texpr.span, "invalid element type"));
                    return TypePool::ERROR;
                }
                if *len == 0 {
                    self.err(Diagnostic::error("E0080", "array length must be greater than zero", texpr.span, "zero-length arrays are not allowed"));
                    return TypePool::ERROR;
                }
                self.sema.types.array(elem, *len as usize)
            }
            TypeExprKind::Slice { inner, mutable } => {
                let elem = self.resolve_type(*inner);
                if elem == TypePool::ERROR {
                    return elem;
                }
                if elem == TypePool::VOID {
                    self.err(Diagnostic::error("E0277", "slice elements cannot have type `void`", texpr.span, "invalid element type"));
                    return TypePool::ERROR;
                }
                self.sema.types.slice(elem, *mutable)
            }
            TypeExprKind::Named(path) if path.len() == 1 => {
                let name = &path[0];
                if let Some((_, t)) = self.type_env.iter().rev().find(|(n, _)| *n == name.name) {
                    return *t;
                }
                if let Some(t) = self.prim_type(&name.name) {
                    return t;
                }
                if name.name == "FieldInfo" && self.lookup_item(self.module, &name.name).is_none() {
                    let d = self.field_info_struct(name.span);
                    return self.sema.types.intern(Type::Struct(d));
                }
                if let Some(i) = ["Schema", "SchemaType", "SchemaField", "SchemaVariant"].iter().position(|n| *n == name.name)
                    && self.lookup_item(self.module, &name.name).is_none()
                {
                    let d = self.schema_structs(name.span)[i];
                    return self.sema.types.intern(Type::Struct(d));
                }
                if name.name == "Job" && self.lookup_item(self.module, &name.name).is_none() {
                    return self.sema.types.intern(Type::Job(TypePool::VOID));
                }
                if name.name == "EmbedFile" && self.lookup_item(self.module, &name.name).is_none() {
                    let d = self.embed_file_struct(name.span);
                    return self.sema.types.intern(Type::Struct(d));
                }
                match self.lookup_item(self.module, &name.name) {
                    Some(Item::Struct(d) | Item::Enum(d)) if self.sema.generic_params.contains_key(&d) => self.missing_type_args(d, name),
                    Some(Item::Struct(d) | Item::Attr(d)) => self.sema.types.intern(Type::Struct(d)),
                    Some(Item::Enum(d)) => self.sema.types.intern(Type::Enum(d)),
                    Some(Item::Distinct(d)) => self.sema.types.intern(Type::Distinct(d)),
                    Some(Item::Iface(d)) => self.sema.types.intern(Type::Iface { decl: d, mutable: false, nullable: false }),
                    Some(_) => {
                        self.err(Diagnostic::error("E0573", format!("expected type, found `{}`", name.name), name.span, "not a type"));
                        TypePool::ERROR
                    }
                    None => {
                        self.err(Diagnostic::error("E0412", format!("cannot find type `{}` in this scope", name.name), name.span, "not found in this scope"));
                        TypePool::ERROR
                    }
                }
            }
            TypeExprKind::Named(path) if path.len() == 2 && matches!(self.lookup_item(self.module, &path[0].name), Some(Item::Attr(_))) => {
                let Some(Item::Attr(a)) = self.lookup_item(self.module, &path[0].name) else { unreachable!() };
                self.attr_entry_type(a, &path[1])
            }
            TypeExprKind::Named(path) if path.len() == 3 => {
                if let Some(Item::CppNs { header, ns }) = self.lookup_item(self.module, &path[0].name) {
                    return self.resolve_cpp_type_path(header, ns, &path[1..]);
                }
                if let Some(Item::Module(m)) = self.lookup_item(self.module, &path[0].name)
                    && let Some(Item::Attr(a)) = self.lookup_item(m, &path[1].name)
                {
                    let is_pub = self.sema.attributes[&a].is_pub;
                    self.check_pub(is_pub, "attribute", &path[1], Some(a));
                    return self.attr_entry_type(a, &path[2]);
                }
                self.err(Diagnostic::error("E0412", "type paths may have at most two segments", path[0].span.to(path[2].span), "invalid type path"));
                TypePool::ERROR
            }
            TypeExprKind::Named(path) if path.len() == 2 => {
                let (ns, name) = (&path[0], &path[1]);
                match self.lookup_item(self.module, &ns.name) {
                    Some(Item::Module(m)) => match self.lookup_item(m, &name.name) {
                        Some(Item::Struct(d) | Item::Enum(d)) if self.sema.generic_params.contains_key(&d) => self.missing_type_args(d, name),
                        Some(Item::Iface(d)) => {
                            let is_pub = self.sema.ifaces[&d].is_pub;
                            self.check_pub(is_pub, "interface", name, Some(d));
                            self.sema.types.intern(Type::Iface { decl: d, mutable: false, nullable: false })
                        }
                        Some(Item::Attr(d)) => {
                            let is_pub = self.sema.attributes[&d].is_pub;
                            self.check_pub(is_pub, "attribute", name, Some(d));
                            self.sema.types.intern(Type::Struct(d))
                        }
                        Some(Item::Struct(d)) => {
                            let info = &self.sema.structs[&d];
                            if !info.is_pub {
                                let decl_span = self.decl_span(d);
                                self.err(
                                    Diagnostic::error("E0603", format!("struct `{}` is private", name.name), name.span, "private struct")
                                        .with_label(decl_span, "defined here without `pub`"),
                                );
                            }
                            self.sema.types.intern(Type::Struct(d))
                        }
                        Some(Item::Enum(d)) => {
                            let info = &self.sema.enums[&d];
                            if !info.is_pub {
                                let decl_span = self.decl_span(d);
                                self.err(
                                    Diagnostic::error("E0603", format!("enum `{}` is private", name.name), name.span, "private enum")
                                        .with_label(decl_span, "defined here without `pub`"),
                                );
                            }
                            self.sema.types.intern(Type::Enum(d))
                        }
                        Some(Item::Distinct(d)) => {
                            let is_pub = self.sema.distincts[&d].is_pub;
                            self.check_pub(is_pub, "distinct type", name, Some(d));
                            self.sema.types.intern(Type::Distinct(d))
                        }
                        _ => {
                            self.err(Diagnostic::error("E0412", format!("cannot find type `{}` in module `{}`", name.name, ns.name), name.span, "not found"));
                            TypePool::ERROR
                        }
                    },
                    Some(Item::CNs(h)) => {
                        let header = &self.sema.headers[h];
                        let struct_spelling = format!("struct {}", name.name);
                        if header.typedefs.contains_key(&name.name) || header.records.contains_key(&name.name) {
                            let mut types = std::mem::take(&mut self.sema.types);
                            let t = self.sema.headers[h].resolve(&name.name, &mut types);
                            self.sema.types = types;
                            t
                        } else if header.records.contains_key(&struct_spelling) {
                            self.sema.types.intern(Type::CNamed(struct_spelling))
                        } else {
                            self.err(Diagnostic::error(
                                "E0412",
                                format!("cannot find type `{}` in C header `{}`", name.name, header.header),
                                name.span,
                                "not declared by the header",
                            ));
                            TypePool::ERROR
                        }
                    }
                    Some(Item::CppNs { header, ns }) => {
                        self.resolve_cpp_type_path(header, ns, std::slice::from_ref(name))
                    }
                    _ => {
                        self.err(Diagnostic::error("E0433", format!("unresolved namespace `{}`", ns.name), ns.span, "not an imported module or C/C++ header"));
                        TypePool::ERROR
                    }
                }
            }
            TypeExprKind::Named(path) => {
                if path.len() >= 2
                    && let Some(Item::CppNs { header, ns }) = self.lookup_item(self.module, &path[0].name)
                {
                    return self.resolve_cpp_type_path(header, ns, &path[1..]);
                }
                self.err(Diagnostic::error("E0412", "type paths may have at most two segments", path[0].span.to(path.last().unwrap().span), "invalid type path"));
                TypePool::ERROR
            }
        }
    }

    fn resolve_signatures(&mut self) {
        // 1. Interface bounds of generic parameters: signatures below may mention bounded parameters.
        for mi in 0..self.ast.modules.len() {
            self.module = ModuleId(mi as u32);
            for &d in &self.ast.module(self.module).decls.clone() {
                self.resolve_bounds(d);
            }
        }
        // 2. Pre-register attribute entry structs (`Attr.Entry` / `Attr.Field`) so signatures declared
        //    before the `attribute` can name them.
        for mi in 0..self.ast.modules.len() {
            self.module = ModuleId(mi as u32);
            for &d in &self.ast.module(self.module).decls.clone() {
                if !self.sema.attributes.contains_key(&d) {
                    continue;
                }
                if let DeclKind::Attribute { target, .. } = &self.ast.decl(d).kind.clone() {
                    self.init_attribute_entry(d, target);
                }
            }
        }
        // 3. Resolve struct/enum/attribute/interface/global/function signatures.
        //    Generic type-argument bounds are deferred until `check_impls` has populated `sema.impls`.
        self.defer_bounds = true;
        for mi in 0..self.ast.modules.len() {
            self.module = ModuleId(mi as u32);
            for &d in &self.ast.module(self.module).decls.clone() {
                let decl = self.ast.decl(d);
                self.type_env = self.env_for(d);
                match &decl.kind {
                    DeclKind::Struct { fields, .. } => {
                        if !self.sema.structs.contains_key(&d) {
                            self.type_env.clear();
                            continue;
                        }
                        let infos = self.struct_fields(fields, "struct");
                        self.sema.structs.get_mut(&d).unwrap().fields = infos;
                    }
                    DeclKind::Attribute { fields, target, .. } => {
                        if !self.sema.attributes.contains_key(&d) {
                            self.type_env.clear();
                            continue;
                        }
                        let infos = self.struct_fields(fields, "attribute");
                        self.sema.structs.get_mut(&d).unwrap().fields = infos;
                        self.resolve_attribute_target(d, target);
                    }
                    DeclKind::Enum { name: ename, variants, .. } => {
                        if !self.sema.enums.contains_key(&d) {
                            self.type_env.clear();
                            continue;
                        }
                        let c_enum = self.sema.enums[&d].c_name.clone();
                        let is_tagged = self.sema.enums[&d].is_tagged;
                        let vinfos = self.enum_variants(&c_enum, is_tagged, ename, variants);
                        self.sema.enums.get_mut(&d).unwrap().variants = vinfos;
                    }
                    DeclKind::Distinct { base, .. } => {
                        if !self.sema.distincts.contains_key(&d) {
                            self.type_env.clear();
                            continue;
                        }
                        let base_ty = self.resolve_type(*base);
                        self.sema.distincts.get_mut(&d).unwrap().base = base_ty;
                    }
                    DeclKind::Interface { methods, .. } => {
                        if !self.sema.ifaces.contains_key(&d) {
                            self.type_env.clear();
                            continue;
                        }
                        self.resolve_interface(d, methods);
                    }
                    DeclKind::Global { binding, init } => {
                        let Some(&g) = self.sema.decl_global.get(&d) else {
                            self.type_env.clear();
                            continue;
                        };
                        let ty = self.resolve_type(binding.ty);
                        self.sema.globals[g.0 as usize].ty = ty;
                        if init.is_none() && !binding.mutable {
                            self.err(
                                Diagnostic::error("E0381", format!("immutable global `{}` must be initialized", binding.name.name), binding.name.span, "missing initializer")
                                    .with_help("add an initializer, or declare it `mut` to zero-initialize it"),
                            );
                        }
                    }
                    DeclKind::Func { owner, name, params, ret, .. } => {
                        let Some(&f) = self.sema.decl_func.get(&d) else {
                            self.type_env.clear();
                            continue;
                        };
                        if let Some(owner_ident) = owner {
                            self.register_assoc_func(f, owner_ident, name);
                        }
                        let ret_ty = self.resolve_type(*ret);
                        self.check_copyable(ret_ty, self.ast.ty(*ret).span, "a return type");
                        if let TypeExprKind::Mut(_) = self.ast.ty(*ret).kind
                            && !matches!(self.sema.types.get(ret_ty), Type::Iface { .. })
                        {
                            self.err(Diagnostic::error("E0206", "functions cannot be declared `mut`", self.ast.ty(*ret).span, "remove `mut`"));
                        }
                        let mut infos = Vec::new();
                        let mut self_kind = None;
                        for (i, p) in params.iter().enumerate() {
                            let ty = self.resolve_type(p.binding.ty);
                            if ty == TypePool::VOID {
                                self.err(Diagnostic::error("E0277", "parameters cannot have type `void`", p.span, "invalid parameter type"));
                            }
                            self.check_copyable(ty, p.span, "a parameter");
                            if p.is_self {
                                if owner.is_some() {
                                    self.err(
                                        Diagnostic::error("E0424", format!("associated function `{}` cannot take `self`", name.name), p.span, "`self` is only valid on methods")
                                            .with_help(format!("drop the type prefix to declare a method: `{}(... self, ...)`", name.name)),
                                    );
                                } else if i != 0 {
                                    self.err(Diagnostic::error("E0424", "`self` must be the first parameter", p.span, "move this parameter to the front"));
                                } else {
                                    self_kind = self.register_method(f, ty, name, p.span);
                                }
                            }
                            infos.push(ParamInfo { name: p.binding.name.name.clone(), ty, mutable: p.binding.mutable });
                        }
                        let info = &mut self.sema.funcs[f.0 as usize];
                        info.params = infos;
                        info.ret = ret_ty;
                        info.self_kind = self_kind;
                        if info.is_main {
                            let ok_ret = matches!(self.sema.types.get(ret_ty), Type::Void | Type::Int(IntKind::I32));
                            if !ok_ret || !params.is_empty() || !self.ast.generics(d).is_empty() {
                                self.err(
                                    Diagnostic::error("E0580", "`main` has an invalid signature", name.span, "invalid `main`")
                                        .with_help("declare it as `int main()` or `void main()`"),
                                );
                            }
                        }
                    }
                    _ => {}
                }
                self.type_env.clear();
            }
        }
        self.validate_distincts();
        self.resolve_context_types();
        // 4. Check `struct S : I` conformances now that all interfaces and methods are resolved.
        for mi in 0..self.ast.modules.len() {
            self.module = ModuleId(mi as u32);
            for &d in &self.ast.module(self.module).decls.clone() {
                if !self.sema.structs.contains_key(&d) {
                    continue;
                }
                if let DeclKind::Struct { impls, .. } = &self.ast.decl(d).kind
                    && !impls.is_empty()
                {
                    self.check_impls(d, impls);
                }
            }
        }
        // 5. Verify generic type-argument bounds collected during signature resolution.
        self.defer_bounds = false;
        for (t, p, span) in std::mem::take(&mut self.pending_bounds) {
            self.check_bound(t, p, span);
        }
        // 6. Zero-initialized `mut` globals must not hold null non-null pointers (all field types are known now).
        for mi in 0..self.ast.modules.len() {
            self.module = ModuleId(mi as u32);
            for &d in &self.ast.module(self.module).decls.clone() {
                if let DeclKind::Global { binding, init: None } = &self.ast.decl(d).kind
                    && binding.mutable
                    && let Some(&g) = self.sema.decl_global.get(&d)
                {
                    let ty = self.sema.global(g).ty;
                    if let Some(path) = self.sema.zero_null_path(ty) {
                        self.err(self.zero_null_error(&binding.name.name, ty, &path, binding.name.span));
                    }
                }
            }
        }
    }

    /// Resolves struct or attribute fields in the current module / type environment.
    fn struct_fields(&mut self, fields: &[FieldDecl], what: &str) -> Vec<FieldInfo> {
        let mut infos: Vec<FieldInfo> = Vec::new();
        for f in fields {
            let ty = self.resolve_type(f.ty);
            if ty == TypePool::VOID {
                self.err(Diagnostic::error("E0277", format!("{what} fields cannot have type `void`"), self.ast.ty(f.ty).span, "invalid field type"));
            }
            self.check_field_mut(f.ty, ty, what);
            if let Some(prev) = infos.iter().find(|i| i.name == f.name.name) {
                let d = Diagnostic::error("E0124", format!("field `{}` is already declared", f.name.name), f.name.span, "field already declared")
                    .with_label(prev.span, "first declared here");
                self.err(d);
                continue;
            }
            infos.push(FieldInfo { name: f.name.name.clone(), ty, is_pub: f.is_pub, span: f.name.span });
        }
        infos
    }

    /// E0205: a leading `mut` on a field type is only meaningful for pointers, slices and interface values.
    fn check_field_mut(&mut self, te: TypeExprId, ty: TypeId, what: &str) {
        if let TypeExprKind::Mut(_) = self.ast.ty(te).kind
            && !matches!(self.sema.types.get(ty), Type::Iface { .. } | Type::Error)
        {
            self.err(
                Diagnostic::error("E0205", format!("{what} fields cannot be declared `mut`"), self.ast.ty(te).span, "remove `mut`")
                    .with_note("a field is mutable whenever the value holding it is mutable"),
            );
        }
    }

    fn enum_variants(&mut self, c_enum: &str, is_tagged: bool, ename: &Ident, variants: &[EnumVariant]) -> Vec<VariantInfo> {
        let mut vinfos: Vec<VariantInfo> = Vec::new();
        let mut next_discr = 0i64;
        if variants.is_empty() {
            self.err(Diagnostic::error("E0201", format!("enum `{}` must declare at least one variant", ename.name), ename.span, "empty enum"));
        }
        for v in variants {
            if let Some(prev) = vinfos.iter().find(|i| i.name == v.name.name) {
                let diag = Diagnostic::error("E0124", format!("variant `{}` is already declared", v.name.name), v.name.span, "duplicate variant")
                    .with_label(prev.span, "first declared here");
                self.err(diag);
                continue;
            }
            if is_tagged && v.discr.is_some() {
                self.err(Diagnostic::error("E0201", "tagged enum variants cannot have explicit integer discriminants", v.span, "not allowed on tagged enum"));
            }
            let discr = match v.discr {
                Some(e) => match self.eval_const_int(e) {
                    Some(val) => {
                        next_discr = val + 1;
                        val
                    }
                    None => {
                        self.err(Diagnostic::error("E0015", "enum discriminant must be an integer constant", self.ast.expr(e).span, "not a constant integer"));
                        let val = next_discr;
                        next_discr += 1;
                        val
                    }
                },
                None => {
                    let val = next_discr;
                    next_discr += 1;
                    val
                }
            };
            let mut finfos: Vec<FieldInfo> = Vec::new();
            for f in &v.fields {
                let ty = self.resolve_type(f.ty);
                if ty == TypePool::VOID {
                    self.err(Diagnostic::error("E0277", "enum variant fields cannot have type `void`", self.ast.ty(f.ty).span, "invalid field type"));
                }
                if let TypeExprKind::Mut(_) = self.ast.ty(f.ty).kind
                    && !matches!(self.sema.types.get(ty), Type::Iface { .. } | Type::Error)
                {
                    self.err(Diagnostic::error("E0205", "enum variant fields cannot be declared `mut`", self.ast.ty(f.ty).span, "remove `mut`"));
                }
                if let Some(prev) = finfos.iter().find(|i| i.name == f.name.name) {
                    let diag = Diagnostic::error("E0124", format!("field `{}` is already declared in variant `{}`", f.name.name, v.name.name), f.name.span, "duplicate field")
                        .with_label(prev.span, "first declared here");
                    self.err(diag);
                    continue;
                }
                finfos.push(FieldInfo { name: f.name.name.clone(), ty, is_pub: true, span: f.name.span });
            }
            let c_tag = if is_tagged { format!("{c_enum}_Tag_{}", v.name.name) } else { format!("{c_enum}_{}", v.name.name) };
            vinfos.push(VariantInfo { name: v.name.name.clone(), c_tag, fields: finfos, discr, span: v.name.span });
        }
        vinfos
    }

    fn validate_distincts(&mut self) {
        let ids: Vec<DeclId> = self.sema.distincts.keys().copied().collect();
        for d in ids {
            let base = self.sema.distincts[&d].base;
            if base == TypePool::ERROR {
                continue;
            }
            let span = match &self.ast.decl(d).kind {
                DeclKind::Distinct { base: b, .. } => self.ast.ty(*b).span,
                _ => self.sema.distincts[&d].span,
            };
            let mut cur = base;
            let mut visited = vec![d];
            let mut cycle = false;
            while let Type::Distinct(next) = self.sema.types.get(cur) {
                let next = *next;
                if visited.contains(&next) {
                    cycle = true;
                    break;
                }
                visited.push(next);
                cur = self.sema.distincts.get(&next).map(|i| i.base).unwrap_or(TypePool::ERROR);
            }
            if cycle {
                self.err(Diagnostic::error("E0416", "cyclic `distinct` type definition", span, "cycles back to itself"));
                self.sema.distincts.get_mut(&d).unwrap().base = TypePool::ERROR;
                continue;
            }
            if cur != TypePool::ERROR && !self.sema.types.is_numeric(cur) && cur != TypePool::BOOL {
                self.err(
                    Diagnostic::error(
                        "E0416",
                        format!("invalid base type `{}` for `distinct`", self.tn(base)),
                        span,
                        "only numeric types and `bool` are supported",
                    )
                    .with_help("use a numeric type (`i32`, `u32`, `f32`, `usize`, ...) or `bool`"),
                );
                self.sema.distincts.get_mut(&d).unwrap().base = TypePool::ERROR;
            }
        }
    }

    fn register_method(&mut self, f: FuncId, self_ty: TypeId, name: &Ident, span: Span) -> Option<SelfKind> {
        let (sd, kind) = match self.sema.types.get(self_ty).clone() {
            Type::Struct(d) | Type::Enum(d) | Type::Distinct(d) => (d, SelfKind::Value),
            Type::Ptr { pointee, mutable, nullable: false } => match self.sema.types.get(pointee) {
                Type::Struct(d) | Type::Enum(d) | Type::Distinct(d) => (*d, if mutable { SelfKind::MutPtr } else { SelfKind::Ptr }),
                _ => (DeclId(u32::MAX), SelfKind::Value),
            },
            Type::Error => return None,
            _ => (DeclId(u32::MAX), SelfKind::Value),
        };
        if sd.0 == u32::MAX {
            self.err(
                Diagnostic::error("E0307", format!("invalid `self` parameter type `{}`", self.tn(self_ty)), span, "invalid receiver type")
                    .with_help("use `T self`, `T* self` or `mut T* self` where `T` is a struct, enum or distinct type"),
            );
            return None;
        }
        let sd = self.sema.origin(sd);
        // Methods live in their type's module: a method added from elsewhere would be callable everywhere
        // without an import and could clash with another module's method of the same name (E0593).
        let type_module = self
            .sema
            .structs
            .get(&sd)
            .map(|i| i.module)
            .or_else(|| self.sema.enums.get(&sd).map(|i| i.module))
            .or_else(|| self.sema.distincts.get(&sd).map(|i| i.module));
        if let (Some(tm), Some(fm)) = (type_module, self.sema.func(f).module)
            && tm != fm
        {
            let tname = self
                .sema
                .structs
                .get(&sd)
                .map(|i| i.name.clone())
                .or_else(|| self.sema.enums.get(&sd).map(|i| i.name.clone()))
                .or_else(|| self.sema.distincts.get(&sd).map(|i| i.name.clone()))
                .unwrap_or_default();
            let path = |m: ModuleId| self.ast.module(m).path.iter().map(|i| i.name.as_str()).collect::<Vec<_>>().join(".");
            let (tpath, fpath) = (path(tm), path(fm));
            self.err(
                Diagnostic::error("E0593", format!("method `{}` must be declared in the module of `{tname}`", name.name), name.span, format!("`{tname}` belongs to `{tpath}`, this is `{fpath}`"))
                    .with_label(self.decl_span(sd), format!("`{tname}` declared here"))
                    .with_help(format!("move it into `{tpath}`, or make it a plain function (rename the `self` parameter): `{0}(x, ...)` here, `{fpath}.{0}(x, ...)` from other modules", name.name)),
            );
            return None;
        }
        // Same-named methods of different types: name the later ones `<module>_<Type>_<method>` in C.
        if let Some(m) = self.sema.func(f).module
            && self.sema.func(f).c_name != format!("{}_{}", self.c_prefix(m), name.name)
        {
            let tname = self.sema.structs.get(&sd).map(|i| i.name.clone()).or_else(|| self.sema.enums.get(&sd).map(|i| i.name.clone())).unwrap_or_default();
            let c = format!("{}_{tname}_{}", self.c_prefix(m), name.name);
            if !self.sema.funcs.iter().any(|x| x.c_name == c) {
                self.sema.funcs[f.0 as usize].c_name = c;
            }
        }
        let key = (sd, name.name.clone());
        if let Some(prev) = self.sema.methods.get(&key) {
            let prev_span = self.sema.func(*prev).decl.map(|d| self.decl_span(d)).unwrap_or(span);
            let sname = self.sema.structs.get(&sd).map(|s| s.name.clone()).or_else(|| self.sema.enums.get(&sd).map(|e| e.name.clone())).unwrap_or_default();
            self.err(
                Diagnostic::error("E0592", format!("duplicate method `{}` for `{sname}`", name.name), name.span, "duplicate definition")
                    .with_label(prev_span, "other definition here"),
            );
            return Some(kind);
        }
        self.sema.methods.insert(key, f);
        Some(kind)
    }

    /// Validates locality (E0593) and duplicates (E0592) and registers an associated function in `sema.assoc_funcs`.
    fn register_assoc_func(&mut self, f: FuncId, owner: &Ident, name: &Ident) {
        let Some(item) = self.lookup_item(self.module, &owner.name) else {
            self.err(Diagnostic::error("E0412", format!("cannot find type `{}`", owner.name), owner.span, "unknown type"));
            return;
        };
        let (sd, tname, tmod) = match item {
            Item::Struct(d) => (d, self.sema.structs[&d].name.clone(), self.sema.structs[&d].module),
            Item::Enum(d) => (d, self.sema.enums[&d].name.clone(), self.sema.enums[&d].module),
            Item::Distinct(d) => (d, self.sema.distincts[&d].name.clone(), self.sema.distincts[&d].module),
            _ => {
                self.err(Diagnostic::error("E0412", format!("`{}` is not a struct, enum or distinct type", owner.name), owner.span, "expected a type"));
                return;
            }
        };
        if let Some(fm) = self.sema.func(f).module
            && tmod != fm
        {
            let path = |m: ModuleId| self.ast.module(m).path.iter().map(|i| i.name.as_str()).collect::<Vec<_>>().join(".");
            let (tpath, fpath) = (path(tmod), path(fm));
            self.err(
                Diagnostic::error(
                    "E0593",
                    format!("associated function `{tname}.{}` must be declared in the module of `{tname}`", name.name),
                    name.span,
                    format!("`{tname}` belongs to `{tpath}`, this is `{fpath}`"),
                )
                .with_label(self.decl_span(sd), format!("`{tname}` declared here"))
                .with_help(format!("move it into `{tpath}`, or declare a plain function `{}` in `{fpath}`", name.name)),
            );
            return;
        }
        if let Some(einfo) = self.sema.enums.get(&sd)
            && einfo.variants.iter().any(|v| v.name == name.name)
        {
            self.err(Diagnostic::error("E0592", format!("associated function `{}` conflicts with variant `{tname}.{}`", name.name, name.name), name.span, "conflicts with enum variant"));
            return;
        }
        let key = (sd, name.name.clone());
        if let Some(prev) = self.sema.assoc_funcs.get(&key) {
            let prev_span = self.sema.func(*prev).decl.map(|d| self.decl_span(d)).unwrap_or(name.span);
            self.err(
                Diagnostic::error("E0592", format!("duplicate associated function `{tname}.{}`", name.name), name.span, "duplicate definition")
                    .with_label(prev_span, "other definition here"),
            );
            return;
        }
        self.sema.assoc_funcs.insert(key, f);
        self.sema.funcs[f.0 as usize].owner = Some(sd);
    }

    fn resolve_const_global(&self, module: ModuleId, e: ExprId) -> Option<GlobalId> {
        if let Res::Global(g) = self.sema.expr_res[e.idx()] {
            return Some(g);
        }
        match &self.ast.expr(e).kind {
            ExprKind::Ident(name) => match self.lookup_item(module, name) {
                Some(Item::Global(g)) => Some(g),
                _ => None,
            },
            ExprKind::Field { base, name } => {
                if let ExprKind::Ident(ns) = &self.ast.expr(*base).kind
                    && let Some(Item::Module(m)) = self.lookup_item(module, ns)
                    && let Some(Item::Global(g)) = self.lookup_item(m, &name.name)
                    && (m == module || self.sema.global(g).is_pub)
                {
                    return Some(g);
                }
                None
            }
            _ => None,
        }
    }

    fn eval_const_int(&self, e: ExprId) -> Option<i64> {
        self.eval_const_int_in(self.module, e, 0)
    }

    fn eval_const_int_in(&self, module: ModuleId, e: ExprId, depth: u32) -> Option<i64> {
        if depth > 32 {
            return None;
        }
        match &self.ast.expr(e).kind {
            ExprKind::Int(v) => Some(*v as i64),
            ExprKind::Char(c) => Some(*c as i64),
            ExprKind::Unary { op: UnOp::Neg, operand } => self.eval_const_int_in(module, *operand, depth + 1).and_then(|v| v.checked_neg()),
            ExprKind::Unary { op: UnOp::BitNot, operand } => self.eval_const_int_in(module, *operand, depth + 1).map(|v| !v),
            ExprKind::Cast { expr, .. } => self.eval_const_int_in(module, *expr, depth + 1),
            ExprKind::Binary { op, lhs, rhs } => {
                let l = self.eval_const_int_in(module, *lhs, depth + 1)?;
                let r = self.eval_const_int_in(module, *rhs, depth + 1)?;
                match op {
                    BinOp::Add => l.checked_add(r),
                    BinOp::Sub => l.checked_sub(r),
                    BinOp::Mul => l.checked_mul(r),
                    BinOp::Div => if r == 0 { None } else { l.checked_div(r) },
                    BinOp::Rem => if r == 0 { None } else { l.checked_rem(r) },
                    BinOp::BitAnd => Some(l & r),
                    BinOp::BitOr => Some(l | r),
                    BinOp::BitXor => Some(l ^ r),
                    BinOp::Shl => u32::try_from(r).ok().and_then(|s| l.checked_shl(s)),
                    BinOp::Shr => u32::try_from(r).ok().and_then(|s| l.checked_shr(s)),
                    _ => None,
                }
            }
            ExprKind::Ident(_) | ExprKind::Field { .. } => {
                let g = self.resolve_const_global(module, e)?;
                let info = self.sema.global(g);
                if !info.mutable
                    && let DeclKind::Global { init: Some(init), .. } = &self.ast.decl(info.decl).kind
                {
                    return self.eval_const_int_in(info.module, *init, depth + 1);
                }
                None
            }
            _ => None,
        }
    }

    fn eval_const_bool(&self, e: ExprId) -> Option<bool> {
        self.eval_const_bool_in(self.module, e, 0)
    }

    fn eval_const_bool_in(&self, module: ModuleId, e: ExprId, depth: u32) -> Option<bool> {
        if depth > 32 {
            return None;
        }
        match &self.ast.expr(e).kind {
            ExprKind::Bool(b) => Some(*b),
            ExprKind::Unary { op: UnOp::Not, operand } => self.eval_const_bool_in(module, *operand, depth + 1).map(|b| !b),
            ExprKind::Binary { op: BinOp::And, lhs, rhs } => Some(self.eval_const_bool_in(module, *lhs, depth + 1)? && self.eval_const_bool_in(module, *rhs, depth + 1)?),
            ExprKind::Binary { op: BinOp::Or, lhs, rhs } => Some(self.eval_const_bool_in(module, *lhs, depth + 1)? || self.eval_const_bool_in(module, *rhs, depth + 1)?),
            ExprKind::Binary { op, lhs, rhs } if op.is_comparison() => {
                if let (Some(l), Some(r)) = (self.eval_const_int_in(module, *lhs, depth + 1), self.eval_const_int_in(module, *rhs, depth + 1)) {
                    return Some(match op {
                        BinOp::Eq => l == r,
                        BinOp::Ne => l != r,
                        BinOp::Lt => l < r,
                        BinOp::Le => l <= r,
                        BinOp::Gt => l > r,
                        BinOp::Ge => l >= r,
                        _ => unreachable!(),
                    });
                }
                if let (Some(l), Some(r)) = (self.eval_const_bool_in(module, *lhs, depth + 1), self.eval_const_bool_in(module, *rhs, depth + 1)) {
                    return match op {
                        BinOp::Eq => Some(l == r),
                        BinOp::Ne => Some(l != r),
                        _ => None,
                    };
                }
                None
            }
            ExprKind::Ident(_) | ExprKind::Field { .. } => {
                let g = self.resolve_const_global(module, e)?;
                let info = self.sema.global(g);
                if !info.mutable
                    && let DeclKind::Global { init: Some(init), .. } = &self.ast.decl(info.decl).kind
                {
                    return self.eval_const_bool_in(info.module, *init, depth + 1);
                }
                None
            }
            _ => None,
        }
    }

    fn check_static_assert(&mut self, cond: ExprId, msg: Option<ExprId>, span: Span) {
        let ct = self.coerce(cond, TypePool::BOOL);
        let custom_msg = msg.and_then(|m| {
            self.coerce(m, TypePool::STRING);
            match &self.ast.expr(m).kind {
                ExprKind::Str(bytes) => Some(String::from_utf8_lossy(bytes).into_owned()),
                _ => {
                    self.err(Diagnostic::error("E0871", "`static_assert` message must be a string literal", self.ast.expr(m).span, "expected a string literal"));
                    None
                }
            }
        });
        if self.sema.types.is_lenient(ct) || ct != TypePool::BOOL {
            return;
        }
        match self.eval_const_bool(cond) {
            Some(true) => {}
            Some(false) => {
                let text = match custom_msg {
                    Some(m) => format!("static assertion failed: {m}"),
                    None => "static assertion failed".into(),
                };
                self.err(Diagnostic::error("E0871", text, span, "condition evaluated to `false` at compile time"));
            }
            None => {
                self.err(
                    Diagnostic::error("E0871", "`static_assert` condition must be a compile-time constant", self.ast.expr(cond).span, "cannot be evaluated at compile time")
                        .with_help("use constant literals, immutable constant globals, and constant operators"),
                );
            }
        }
    }

    fn collect_value_deps(&self, t: TypeId, out: &mut Vec<DeclId>) {
        match self.sema.types.get(t) {
            Type::Struct(dd) | Type::Enum(dd) => out.push(*dd),
            Type::Array { elem, .. } | Type::Mutex(elem) => self.collect_value_deps(*elem, out),
            _ => {}
        }
    }

    fn order_structs(&mut self) {
        let mut decls: Vec<DeclId> = self.sema.structs.keys().chain(self.sema.enums.keys()).copied().collect();
        decls.sort();
        let mut state: HashMap<DeclId, u8> = HashMap::new();
        let mut order = Vec::new();
        for d in decls {
            self.visit_struct(d, &mut state, &mut order, &mut Vec::new());
        }
        self.sema.struct_order = order;
    }

    fn visit_struct(&mut self, d: DeclId, state: &mut HashMap<DeclId, u8>, order: &mut Vec<DeclId>, stack: &mut Vec<DeclId>) {
        match state.get(&d) {
            Some(2) => return,
            Some(1) => {
                let name = self.sema.structs.get(&d).map(|i| i.name.clone()).or_else(|| self.sema.enums.get(&d).map(|i| i.name.clone())).unwrap_or_default();
                if stack.first() == Some(&d) || stack.contains(&d) {
                    self.err(
                        Diagnostic::error("E0072", format!("recursive type `{name}` has infinite size"), self.decl_span(d), "recursive without indirection")
                            .with_help("store the recursive field behind a pointer, e.g. `Node* next;`"),
                    );
                }
                return;
            }
            _ => {}
        }
        state.insert(d, 1);
        stack.push(d);
        let mut deps = Vec::new();
        if let Some(s) = self.sema.structs.get(&d) {
            for f in &s.fields {
                self.collect_value_deps(f.ty, &mut deps);
            }
        } else if let Some(e) = self.sema.enums.get(&d) {
            for v in &e.variants {
                for f in &v.fields {
                    self.collect_value_deps(f.ty, &mut deps);
                }
            }
        }
        for dep in deps {
            self.visit_struct(dep, state, order, stack);
        }
        stack.pop();
        state.insert(d, 2);
        order.push(d);
    }

    fn check_bodies(&mut self) {
        // Check global initializers first so `static_assert` and bodies never depend on global order.
        for mi in 0..self.ast.modules.len() {
            self.module = ModuleId(mi as u32);
            for &d in &self.ast.module(self.module).decls.clone() {
                if let DeclKind::Global { init: Some(init), .. } = &self.ast.decl(d).kind {
                    let Some(&g) = self.sema.decl_global.get(&d) else { continue };
                    let ty = self.sema.global(g).ty;
                    self.scopes.clear();
                    let ty = self.init_ty(ty);
                    self.coerce(*init, ty);
                    if !self.is_const_expr(*init) {
                        self.err(
                            Diagnostic::error("E0015", "global initializer must be a constant expression", self.ast.expr(*init).span, "not a compile-time constant")
                                .with_help("use literals, struct literals of literals, or `null`; assign other values at runtime"),
                        );
                    }
                }
            }
        }
        self.check_context_inits();
        for mi in 0..self.ast.modules.len() {
            self.module = ModuleId(mi as u32);
            for &d in &self.ast.module(self.module).decls.clone() {
                self.check_decl_attrs(d);
                match &self.ast.decl(d).kind {
                    DeclKind::Func { name, params, body, .. } => {
                        let Some(&f) = self.sema.decl_func.get(&d) else { continue };
                        self.type_env = self.env_for(d);
                        self.check_function(d, f, name.clone(), params.clone(), *body);
                        self.type_env.clear();
                    }
                    DeclKind::Test { body, .. } => {
                        self.check_test(*body);
                    }
                    DeclKind::StaticAssert { cond, msg, span } => {
                        let (cond, msg, span) = (*cond, *msg, *span);
                        self.scopes.clear();
                        self.check_static_assert(cond, msg, span);
                    }
                    _ => {}
                }
            }
        }
    }

    /// Whether a reference seen now makes a function "used" (no `[[maybe_unused]]` in C). References in
    /// tests and in generic templates do not: a template's body is only emitted through its instances,
    /// which are bound again with concrete types and mark their callees then.
    pub(crate) fn marks_use(&self) -> bool {
        !self.in_test && (self.type_env.is_empty() || self.in_instance)
    }

    fn check_test(&mut self, body: StmtId) {
        self.scopes.clear();
        self.scopes.push(HashMap::new());
        self.loop_depth = 0;
        self.in_match = None;
        self.par_loop = None;
        self.spawn_scopes = 0;
        self.in_defer = false;
        self.in_test = true;
        self.current_ret = TypePool::VOID;
        let saved_no_try = self.no_try.take();
        self.stmt(body);
        self.no_try = saved_no_try;
        self.in_test = false;
        self.scopes.clear();
    }

    fn is_const_expr(&self, e: ExprId) -> bool {
        match &self.ast.expr(e).kind {
            ExprKind::Int(_)
            | ExprKind::Float(_)
            | ExprKind::Str(_)
            | ExprKind::Char(_)
            | ExprKind::Bool(_)
            | ExprKind::Null
            | ExprKind::Embed { .. }
            | ExprKind::TypeLayout { .. } => true,
            ExprKind::Unary { op: UnOp::Neg | UnOp::Not | UnOp::BitNot, operand } => self.is_const_expr(*operand),
            ExprKind::Binary { lhs, rhs, .. } => self.is_const_expr(*lhs) && self.is_const_expr(*rhs),
            ExprKind::Cast { expr, .. } => self.is_const_expr(*expr),
            ExprKind::StructLit { fields, .. } => fields.iter().all(|(_, v)| self.is_const_expr(*v)),
            ExprKind::ArrayLit(elems) => elems.iter().all(|v| self.is_const_expr(*v)),
            ExprKind::Field { .. } => matches!(self.sema.expr_res[e.idx()], Res::EnumVariant(_, _)),
            // `&some_global`: an address constant.
            ExprKind::AddrOf { operand, .. } => matches!(self.sema.expr_res[operand.idx()], Res::Global(_)),
            _ => false,
        }
    }

    fn declare_local(&mut self, name: &Ident, ty: TypeId, mutable: bool, is_param: bool) -> LocalId {
        let n = self.scopes.len();
        let clash = self.scopes[n - 1].get(&name.name).or_else(|| if n == 2 { self.scopes[0].get(&name.name) } else { None }).copied();
        if let Some(prev) = clash.filter(|_| !is_param) {
            let prev_span = self.sema.local(prev).span;
            self.err(
                Diagnostic::error("E0128", format!("`{}` is already declared in this scope", name.name), name.span, "redeclared here")
                    .with_label(prev_span, "first declared here")
                    .with_help("use a different name, or assign to the existing variable"),
            );
        }
        let id = LocalId(self.sema.locals.len() as u32);
        self.sema.locals.push(LocalInfo { name: name.name.clone(), ty, mutable, depth: self.scopes.len() as u32, span: name.span, is_param });
        self.scopes.last_mut().unwrap().insert(name.name.clone(), id);
        id
    }

    fn check_function(&mut self, d: DeclId, f: FuncId, name: Ident, params: Vec<Param>, body: StmtId) {
        self.scopes.clear();
        self.scopes.push(HashMap::new());
        self.loop_depth = 0;
        self.in_match = None;
        self.par_loop = None;
        self.spawn_scopes = 0;
        self.in_defer = false;
        let info = self.sema.func(f).clone();
        self.current_ret = info.ret;
        let mut locals = Vec::new();
        for (p, pi) in params.iter().zip(info.params.iter()) {
            if self.scopes[0].contains_key(&p.binding.name.name) {
                self.err(Diagnostic::error("E0415", format!("identifier `{}` is bound more than once in the parameter list", p.binding.name.name), p.binding.name.span, "used as parameter more than once"));
            }
            locals.push(self.declare_local(&p.binding.name, pi.ty, pi.mutable, true));
        }
        self.sema.param_locals.insert(d, locals);
        let saved_no_try = self.no_try.take();
        self.stmt(body);
        self.no_try = saved_no_try;
        self.scopes.clear();
        if info.ret != TypePool::VOID && info.ret != TypePool::ERROR && !info.is_main && !self.ast.always_returns(body) {
            let close = self.ast.stmt(body).span;
            let close = Span { start: close.end.saturating_sub(1), ..close };
            self.err(
                Diagnostic::error("E0318", format!("function `{}` may reach its end without returning a value", name.name), close, "control can reach the end here")
                    .with_label(name.span, format!("declared to return `{}`", self.tn(info.ret))),
            );
        }
    }

    fn is_with_place(&self, e: ExprId) -> bool {
        match &self.ast.expr(e).kind {
            ExprKind::Ident(_) => matches!(self.sema.expr_res[e.idx()], Res::Local(_) | Res::Global(_) | Res::CValue(_)),
            ExprKind::Field { base, .. } => {
                if matches!(self.sema.expr_res[e.idx()], Res::Ctx(_) | Res::CValue(_) | Res::Global(_)) {
                    return true;
                }
                if !matches!(self.sema.expr_res[e.idx()], Res::None) {
                    return false;
                }
                let bt = self.sema.ty(*base);
                let target = match self.sema.types.get(bt) {
                    Type::Ptr { pointee, .. } => *pointee,
                    _ => bt,
                };
                if !matches!(self.sema.types.get(target), Type::Struct(_) | Type::CNamed(_) | Type::CppRecord { .. } | Type::CUnknown) {
                    return false;
                }
                self.sema.types.is_ptr(bt) || self.is_with_place(*base)
            }
            ExprKind::Unary { op: UnOp::Deref, .. } => true,
            ExprKind::Index { base, .. } => {
                let bt = self.sema.ty(*base);
                let target = match self.sema.types.get(bt) {
                    Type::Ptr { pointee, .. } => *pointee,
                    _ => bt,
                };
                match self.sema.types.get(target) {
                    Type::Slice { .. } => true,
                    Type::Array { .. } | Type::Simd { .. } => self.sema.types.is_ptr(bt) || self.is_with_place(*base),
                    _ => false,
                }
            }
            _ => false,
        }
    }

    fn check_assign_rhs(&mut self, op: Option<BinOp>, target: ExprId, tt: TypeId, value: ExprId) {
        if let Some(op) = op {
            let vt = self.expr(value, Some(tt));
            let ut = self.sema.underlying(tt);
            let simd_ok = match self.sema.types.simd_parts(ut) {
                Some((elem, _)) => !(op.is_bitwise() || op == BinOp::Rem) || self.sema.types.is_integer(elem),
                None => false,
            };
            let ok = simd_ok
                || if op.is_bitwise() { self.sema.types.is_integer(ut) } else { self.sema.types.is_numeric(ut) || self.param_ops(tt) == OpBound::Num };
            // As for `<<` / `>>`, a shift count may be any integer type.
            let shift_count_ok = matches!(op, BinOp::Shl | BinOp::Shr) && self.sema.types.is_integer(ut) && self.sema.types.is_integer(self.sema.underlying(vt));
            if !ok && !self.sema.types.is_lenient(tt) {
                self.err(Diagnostic::error("E0368", format!("cannot use `{}=` on type `{}`", op.symbol(), self.tn(tt)), self.ast.expr(target).span, "unsupported operand"));
            } else if !shift_count_ok && self.compat(vt, tt).is_err() && !is_literal(self.ast, value) {
                self.err(Diagnostic::error("E0308", "mismatched types", self.ast.expr(value).span, format!("expected `{}`, found `{}`", self.tn(tt), self.tn(vt))));
            }
        } else {
            self.coerce(value, tt);
        }
    }

    fn stmt(&mut self, s: StmtId) {
        let stmt = self.ast.stmt(s).clone();
        match &stmt.kind {
            StmtKind::Block(stmts) => {
                self.scopes.push(HashMap::new());
                for (i, st) in stmts.iter().enumerate() {
                    if i > 0 && matches!(self.ast.stmt(stmts[i - 1]).kind, StmtKind::Return(_) | StmtKind::Break | StmtKind::Continue | StmtKind::Panic(_)) {
                        let prev = self.ast.stmt(stmts[i - 1]).span;
                        self.err(Diagnostic::warning("W0001", "unreachable statement", self.ast.stmt(*st).span, "this is never executed").with_label(prev, "any code after this is unreachable"));
                    }
                    self.stmt(*st);
                }
                self.scopes.pop();
            }
            StmtKind::Var { binding, init } => {
                let ty = self.var_type(binding, *init, stmt.span);
                let l = self.declare_local(&binding.name, ty, binding.mutable, false);
                self.sema.stmt_local.insert(s, l);
            }
            StmtKind::Expr(e) => {
                let ty = self.expr(*e, None);
                if let ExprKind::Call { callee, .. } = &self.ast.expr(*e).kind {
                    let is_c_func = matches!(self.sema.expr_res[callee.idx()], Res::Func(f) if self.sema.func(f).decl.is_none());
                    // `hits.add(1);`: the previous value of an atomic read-modify-write is usually not needed.
                    let atomic_rmw = matches!(self.sema.builtin_calls.get(e), Some(BuiltinCall::Atomic(AtomicOp::Fetch(_) | AtomicOp::Exchange, _)));
                    if !is_c_func && !atomic_rmw && ty != TypePool::VOID && !self.sema.types.is_lenient(ty) {
                        self.err(
                            Diagnostic::warning("W0002", "unused return value", self.ast.expr(*e).span, format!("return value of type `{}` is ignored", self.tn(ty)))
                                .with_help("use the return value, or explicitly discard it with `_ = ...;`"),
                        );
                    }
                }
            }
            StmtKind::Discard(e) => {
                self.expr(*e, None);
            }
            StmtKind::If { cond, then, els } => {
                match cond {
                    IfCond::Expr(c) => {
                        self.coerce(*c, TypePool::BOOL);
                        self.scoped_stmt(*then);
                    }
                    IfCond::Unwrap { binding, value } => {
                        let vt = self.expr(*value, None);
                        let nonnull = match self.sema.types.non_null(vt) {
                            Some(t) => t,
                            None if self.sema.types.is_lenient(vt) => vt,
                            None => {
                                self.err(
                                    Diagnostic::error("E0308", "`if` unwrapping requires a nullable pointer", self.ast.expr(*value).span, format!("this has type `{}`, which cannot be null", self.tn(vt)))
                                        .with_help("use a plain `if (condition)` instead"),
                                );
                                TypePool::ERROR
                            }
                        };
                        let bt = if matches!(self.ast.ty(binding.ty).kind, TypeExprKind::Infer) {
                            nonnull
                        } else {
                            let declared = self.resolve_type(binding.ty);
                            if let Err(help) = self.compat(nonnull, declared) {
                                let mut d = Diagnostic::error(
                                    "E0308",
                                    "mismatched types",
                                    self.ast.ty(binding.ty).span,
                                    format!("expected `{}`, but the unwrapped value is `{}`", self.tn(declared), self.tn(nonnull)),
                                );
                                if let Some(h) = help {
                                    d = d.with_help(h);
                                }
                                self.err(d);
                            }
                            declared
                        };
                        self.scopes.push(HashMap::new());
                        let l = self.declare_local(&binding.name, bt, binding.mutable, false);
                        self.sema.stmt_local.insert(s, l);
                        self.stmt(*then);
                        self.scopes.pop();
                    }
                }
                if let Some(e) = els {
                    self.scoped_stmt(*e);
                }
            }
            StmtKind::While { cond, body } => {
                self.without_try("a `while` condition runs before every iteration", |b| b.coerce(*cond, TypePool::BOOL));
                let saved_match = self.in_match;
                self.in_match = None;
                self.loop_depth += 1;
                self.scoped_stmt(*body);
                self.loop_depth -= 1;
                self.in_match = saved_match;
            }
            StmtKind::For { kind, body } => {
                self.scopes.push(HashMap::new());
                self.for_header(s, kind);
                let saved_match = self.in_match;
                self.in_match = None;
                self.loop_depth += 1;
                self.stmt(*body);
                self.loop_depth -= 1;
                self.in_match = saved_match;
                self.scopes.pop();
            }
            StmtKind::ParFor { kind, reduce, body } => {
                self.check_par_for(s, kind, reduce, *body, stmt.span);
            }
            StmtKind::Scope(body) => {
                self.check_scope(*body);
            }
            StmtKind::Match { scrutinee, arms } => {
                self.check_match(s, *scrutinee, arms, stmt.span);
            }
            StmtKind::Assert { cond, msg } | StmtKind::DebugAssert { cond, msg } => {
                self.without_try("assertions must not change control flow", |b| {
                    b.coerce(*cond, TypePool::BOOL);
                    if let Some(m) = msg {
                        b.coerce(*m, TypePool::STRING);
                    }
                });
            }
            StmtKind::StaticAssert { cond, msg } => {
                self.check_static_assert(*cond, *msg, stmt.span);
            }
            StmtKind::Panic(msg) => {
                self.coerce(*msg, TypePool::STRING);
            }
            StmtKind::AssertEq { lhs, rhs } => {
                let saved_no_try = self.no_try.replace("assertions must not change control flow");
                let (lt, rt) = if is_literal(self.ast, *lhs) && !is_literal(self.ast, *rhs) {
                    let rt = self.expr(*rhs, None);
                    let lt = self.expr(*lhs, Some(rt));
                    (lt, rt)
                } else {
                    let lt = self.expr(*lhs, None);
                    let rt = self.expr(*rhs, Some(lt));
                    (lt, rt)
                };
                if !self.sema.types.is_lenient(lt) && !self.sema.types.is_lenient(rt) {
                    if !self.sema.is_eq(lt) {
                        self.err(Diagnostic::error("E0369", format!("`assert_eq` cannot compare values of type `{}`", self.tn(lt)), stmt.span, "not directly comparable"));
                    } else if self.compat(rt, lt).is_err() && self.compat(lt, rt).is_err() {
                        self.err(Diagnostic::error("E0308", "mismatched types in `assert_eq`", self.ast.expr(*rhs).span, format!("expected `{}`, found `{}`", self.tn(lt), self.tn(rt))));
                    }
                }
                self.no_try = saved_no_try;
            }
            StmtKind::Return(value) => {
                if self.in_defer {
                    self.err(Diagnostic::error("E0805", "cannot `return` from inside a `defer`", stmt.span, "not allowed in deferred code"));
                } else if self.par_loop.is_some() {
                    self.err(
                        Diagnostic::error("E0906", "cannot `return` from inside a `parallel for` body", stmt.span, "iterations run as independent jobs")
                            .with_help("compute a result per element (or with `reduce`) and return after the loop"),
                    );
                }
                let ret = self.current_ret;
                match value {
                    Some(v) if ret == TypePool::VOID => {
                        self.expr(*v, None);
                        self.err(Diagnostic::error("E0069", "`return` with a value in a function returning `void`", self.ast.expr(*v).span, "unexpected value"));
                    }
                    Some(v) => {
                        self.coerce(*v, ret);
                    }
                    None if ret != TypePool::VOID && ret != TypePool::ERROR => {
                        self.err(Diagnostic::error("E0069", "`return` without a value in a function that returns a value", stmt.span, format!("expected a value of type `{}`", self.tn(ret))));
                    }
                    None => {}
                }
            }
            StmtKind::Defer(inner) => {
                let (saved_defer, saved_loop, saved_par, saved_match) = (self.in_defer, self.loop_depth, self.par_loop, self.in_match);
                self.in_defer = true;
                self.loop_depth = 0;
                self.par_loop = None;
                self.in_match = None;
                self.scoped_stmt(*inner);
                self.in_defer = saved_defer;
                self.loop_depth = saved_loop;
                self.par_loop = saved_par;
                self.in_match = saved_match;
            }
            StmtKind::ErrDefer(inner) => {
                if self.in_defer {
                    self.err(Diagnostic::error("E0805", "cannot use `errdefer` inside a `defer` or `errdefer`", stmt.span, "not allowed in deferred code"));
                } else if self.par_loop.is_some() {
                    self.err(
                        Diagnostic::error("E0906", "cannot use `errdefer` inside a `parallel for` body", stmt.span, "iterations run as independent jobs")
                            .with_help("use `defer` for per-iteration cleanup"),
                    );
                } else if !self.sema.types.is_lenient(self.current_ret) && self.sema.try_shape(self.ast, self.current_ret).is_none() {
                    self.err(
                        Diagnostic::error("E0884", "`errdefer` can only be used in a function returning `Option`, `Result` or `Status`", stmt.span, format!("enclosing function returns `{}`", self.tn(self.current_ret)))
                            .with_help("use `defer` for unconditional cleanup"),
                    );
                }
                let (saved_defer, saved_loop, saved_par, saved_match) = (self.in_defer, self.loop_depth, self.par_loop, self.in_match);
                self.in_defer = true;
                self.loop_depth = 0;
                self.par_loop = None;
                self.in_match = None;
                self.scoped_stmt(*inner);
                self.in_defer = saved_defer;
                self.loop_depth = saved_loop;
                self.par_loop = saved_par;
                self.in_match = saved_match;
            }
            StmtKind::With { target, op, value } => {
                if self.in_defer {
                    self.err(Diagnostic::error("E0805", "cannot use `with` inside a `defer`", stmt.span, "not allowed in deferred code"));
                }
                let tt = self.expr(*target, None);
                if matches!(self.sema.types.get(tt), Type::Atomic(_)) {
                    self.expr(*value, None);
                    self.err(
                        Diagnostic::error("E0806", format!("cannot use `with` on an `{}`", self.tn(tt)), self.ast.expr(*target).span, "atomic values cannot be temporarily replaced with `with`"),
                    );
                } else if !self.sema.types.is_lenient(tt) && !self.is_with_place(*target) {
                    self.expr(*value, None);
                    self.err(Diagnostic::error("E0806", "invalid target for `with`", self.ast.expr(*target).span, "not an assignable place"));
                } else {
                    self.check_assign_rhs(*op, *target, tt, *value);
                }
            }
            StmtKind::Break | StmtKind::Continue => {
                if self.loop_depth == 0 {
                    let what = if matches!(stmt.kind, StmtKind::Break) { "break" } else { "continue" };
                    let label = if self.in_defer { "cannot leave a `defer` block" } else { "not inside a loop" };
                    self.err(Diagnostic::error("E0268", format!("`{what}` outside of a loop"), stmt.span, label));
                } else if matches!(stmt.kind, StmtKind::Break) && self.par_loop == Some(self.loop_depth) {
                    self.err(
                        Diagnostic::error("E0906", "cannot `break` out of a `parallel for`", stmt.span, "iterations run as independent jobs")
                            .with_help("use `continue` to skip an element"),
                    );
                } else if matches!(stmt.kind, StmtKind::Break) && let Some(mspan) = self.in_match {
                    self.err(
                        Diagnostic::warning("W0005", "`break` inside `match` exits the `match`, not the enclosing loop", stmt.span, "exits the `match`, not the loop")
                            .with_label(mspan, "enclosing `match` starts here")
                            .with_help("set a `mut bool` flag and `break` after the `match`, or use `return`"),
                    );
                }
            }
            StmtKind::Error => {}
        }
    }

    /// Declares the loop variables of a `for` / `parallel for` header (in the current scope) and returns the
    /// index local (`i` in `(i, x in xs)`, or the range variable).
    fn for_header(&mut self, s: StmtId, kind: &ForKind) -> Option<LocalId> {
        let mut index_local = None;
        match kind {
                    ForKind::Range { var, start, end } => {
                        // A literal bound takes the other bound's type: `0..xs.len` iterates `usize`.
                        let is_lit = |e: ExprId| match &self.ast.expr(e).kind {
                            ExprKind::Int(_) => true,
                            ExprKind::Unary { op: UnOp::Neg, operand } => matches!(self.ast.expr(*operand).kind, ExprKind::Int(_)),
                            _ => false,
                        };
                        let (st, et) = if is_lit(*start) && !is_lit(*end) {
                            let et = self.expr(*end, None);
                            let st = self.expr(*start, if self.sema.types.is_integer(et) { Some(et) } else { None });
                            (st, et)
                        } else {
                            let st = self.expr(*start, None);
                            (st, self.expr(*end, if self.sema.types.is_integer(st) { Some(st) } else { None }))
                        };
                        if !self.sema.types.is_integer(st) && !self.sema.types.is_lenient(st) {
                            self.err(Diagnostic::error("E0308", "range start must be an integer", self.ast.expr(*start).span, format!("found `{}`", self.tn(st))));
                        }
                        if !self.sema.types.is_integer(et) && !self.sema.types.is_lenient(et) {
                            self.err(Diagnostic::error("E0308", "range end must be an integer", self.ast.expr(*end).span, format!("found `{}`", self.tn(et))));
                        } else if self.sema.types.is_integer(st) && self.compat(et, st).is_err() && self.compat(st, et).is_err() {
                            self.err(Diagnostic::error("E0308", "mismatched range bound types", self.ast.expr(*end).span, format!("expected `{}`, found `{}`", self.tn(st), self.tn(et))));
                        }
                        let vty = if self.sema.types.is_integer(st) && self.compat(st, et).is_ok() { et } else if self.sema.types.is_integer(st) { st } else { TypePool::INT };
                        let l = self.declare_local(var, vty, false, false);
                        index_local = Some(l);
                        self.sema.for_locals.insert(s, ForLocals { var: l });
                    }
                    ForKind::Iter { index, var, by_ptr, mutable, iter } => {
                        let it = self.expr(*iter, None);
                        let base_ty = match self.sema.types.get(it) {
                            Type::Ptr { pointee, .. } => *pointee,
                            _ => it,
                        };
                        let elem = match self.sema.types.get(base_ty).clone() {
                            Type::Array { elem, .. } | Type::Slice { elem, .. } => elem,
                            Type::String => TypePool::U8,
                            Type::Error | Type::CUnknown => TypePool::ERROR,
                            _ => {
                                self.err(Diagnostic::error("E0308", format!("cannot iterate over value of type `{}`", self.tn(it)), self.ast.expr(*iter).span, "not an array, slice, or string"));
                                TypePool::ERROR
                            }
                        };
                        let vty = if *by_ptr {
                            self.sema.types.ptr(elem, *mutable, false)
                        } else {
                            elem
                        };
                        if let Some(idx) = index {
                            index_local = Some(self.declare_local(idx, TypePool::USIZE, false, false));
                        }
                        let var_local = self.declare_local(var, vty, false, false);
                        self.sema.for_locals.insert(s, ForLocals { var: var_local });
                    }
                    ForKind::CStyle { init, cond, step } => {
                        self.without_try("a C-style `for` header is part of the loop", |b| {
                            if let Some(init) = init {
                                b.stmt(*init);
                            }
                            if let Some(cond) = cond {
                                b.coerce(*cond, TypePool::BOOL);
                            }
                            if let Some(step) = step {
                                b.expr(*step, None);
                            }
                        });
                    }
                }
        index_local
    }

    fn scoped_stmt(&mut self, s: StmtId) {
        self.scopes.push(HashMap::new());
        self.stmt(s);
        self.scopes.pop();
    }

    fn check_match(&mut self, s: StmtId, scrutinee: ExprId, arms: &[MatchArm], span: Span) {
        let st = self.expr(scrutinee, None);
        let (target_ty, by_ptr, ptr_mut) = match self.sema.types.get(st).clone() {
            Type::Ptr { pointee, mutable, nullable: false } if matches!(self.sema.types.get(pointee), Type::Enum(_)) => (pointee, true, mutable),
            _ => (st, false, false),
        };
        let enum_decl = match self.sema.types.get(target_ty) {
            Type::Enum(d) => Some(*d),
            _ => None,
        };
        let mut bound_arms = Vec::new();
        let mut seen_variants: HashMap<usize, Span> = HashMap::new();
        let mut seen_bools: HashMap<bool, Span> = HashMap::new();
        let mut seen_ints: HashMap<i64, Span> = HashMap::new();
        let mut has_wildcard = false;
        let mut wildcard_span: Option<Span> = None;

        let match_kw = Span { end: (span.start + 5).min(span.end), ..span };
        let saved_match = self.in_match;
        self.in_match = Some(match_kw);
        for arm in arms {
            if let Some(wspan) = wildcard_span {
                self.err(Diagnostic::error("E0811", "unreachable match arm", arm.pat_span, "unreachable pattern").with_label(wspan, "`else` arm matches all remaining values"));
            }
            self.scopes.push(HashMap::new());
            let bpat = match &arm.pat {
                PatKind::Wildcard => {
                    has_wildcard = true;
                    wildcard_span = Some(arm.pat_span);
                    BoundPat::Wildcard
                }
                PatKind::Variant { path, bindings } => {
                    if let Some(ed) = enum_decl {
                        let einfo = self.sema.enums[&ed].clone();
                        let vname = path.last().unwrap();
                        if path.len() >= 2 {
                            let enum_seg = &path[path.len() - 2];
                            if enum_seg.name != einfo.name.split('<').next().unwrap_or_default() {
                                self.err(Diagnostic::error("E0308", format!("expected enum `{}`, found `{}`", einfo.name, enum_seg.name), enum_seg.span, "mismatched enum"));
                            }
                        }
                        if let Some((vidx, vinfo)) = einfo.variants.iter().enumerate().find(|(_, v)| v.name == vname.name) {
                            if let Some(prev) = seen_variants.insert(vidx, arm.pat_span) {
                                self.err(Diagnostic::error("E0811", format!("unreachable match arm: variant `{}` already matched", vname.name), arm.pat_span, "duplicate variant pattern").with_label(prev, "previously matched here"));
                            }
                            let mut bound_fields = Vec::new();
                            for b in bindings {
                                match vinfo.fields.iter().find(|f| f.name == b.name) {
                                    Some(f) => {
                                        let bty = if by_ptr { self.sema.types.ptr(f.ty, ptr_mut, false) } else { f.ty };
                                        let l = self.declare_local(b, bty, false, false);
                                        bound_fields.push((b.name.clone(), l, by_ptr));
                                    }
                                    None => {
                                        self.err(Diagnostic::error("E0560", format!("variant `{}.{}` has no field named `{}`", einfo.name, vinfo.name, b.name), b.span, "unknown variant field"));
                                    }
                                }
                            }
                            BoundPat::Variant { enum_decl: ed, variant_idx: vidx, bindings: bound_fields }
                        } else {
                            self.err(Diagnostic::error("E0599", format!("enum `{}` has no variant named `{}`", einfo.name, vname.name), vname.span, "unknown variant"));
                            BoundPat::Wildcard
                        }
                    } else {
                        if !self.sema.types.is_lenient(target_ty) {
                            self.err(Diagnostic::error("E0308", format!("cannot match enum variant against type `{}`", self.tn(st)), arm.pat_span, "not an enum"));
                        }
                        BoundPat::Wildcard
                    }
                }
                PatKind::Expr(pe) => {
                    if let Some(ed) = enum_decl
                        && let ExprKind::Ident(vname) = &self.ast.expr(*pe).kind
                    {
                        let einfo = self.sema.enums[&ed].clone();
                        if let Some((vidx, _)) = einfo.variants.iter().enumerate().find(|(_, v)| &v.name == vname) {
                            if let Some(prev) = seen_variants.insert(vidx, arm.pat_span) {
                                self.err(Diagnostic::error("E0811", format!("unreachable match arm: variant `{vname}` already matched"), arm.pat_span, "duplicate variant pattern").with_label(prev, "previously matched here"));
                            }
                            BoundPat::Variant { enum_decl: ed, variant_idx: vidx, bindings: Vec::new() }
                        } else {
                            self.err(Diagnostic::error("E0599", format!("enum `{}` has no variant named `{vname}`", einfo.name), arm.pat_span, "unknown variant"));
                            BoundPat::Wildcard
                        }
                    } else {
                        self.coerce(*pe, target_ty);
                        if let ExprKind::Bool(b) = self.ast.expr(*pe).kind {
                            if let Some(prev) = seen_bools.insert(b, arm.pat_span) {
                                self.err(Diagnostic::error("E0811", format!("unreachable match arm: `{b}` already matched"), arm.pat_span, "duplicate pattern").with_label(prev, "previously matched here"));
                            }
                        } else if let Some(iv) = self.eval_const_int(*pe)
                            && let Some(prev) = seen_ints.insert(iv, arm.pat_span)
                        {
                            self.err(Diagnostic::error("E0811", format!("unreachable match arm: `{iv}` already matched"), arm.pat_span, "duplicate pattern").with_label(prev, "previously matched here"));
                        }
                        BoundPat::Expr(*pe)
                    }
                }
            };
            self.stmt(arm.body);
            self.scopes.pop();
            bound_arms.push(bpat);
        }
        self.in_match = saved_match;

        if !has_wildcard && !self.sema.types.is_lenient(target_ty) {
            if let Some(ed) = enum_decl {
                let einfo = &self.sema.enums[&ed];
                let missing: Vec<String> = einfo
                    .variants
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| !seen_variants.contains_key(i))
                    .map(|(_, v)| format!("`{}.{}`", einfo.name, v.name))
                    .collect();
                if !missing.is_empty() {
                    self.err(
                        Diagnostic::error("E0810", format!("non-exhaustive `match`: missing {}", missing.join(", ")), span, "not all variants are covered")
                            .with_help("cover all variants or add an `else => ...` arm"),
                    );
                }
            } else if target_ty == TypePool::BOOL {
                if seen_bools.len() < 2 {
                    self.err(
                        Diagnostic::error("E0810", "non-exhaustive `match` on `bool`", span, "missing boolean case")
                            .with_help("match both `true` and `false`, or add an `else => ...` arm"),
                    );
                }
            } else {
                self.err(
                    Diagnostic::error("E0810", format!("non-exhaustive `match` on `{}`", self.tn(target_ty)), span, "`else` arm is required")
                        .with_help("add an `else => ...` fallback arm"),
                );
            }
        }
        self.sema.match_arms.insert(s, bound_arms);
    }

    fn var_type(&mut self, binding: &Binding, init: Option<ExprId>, span: Span) -> TypeId {
        let infer = matches!(self.ast.ty(binding.ty).kind, TypeExprKind::Infer);
        if infer {
            let Some(init) = init else {
                self.err(Diagnostic::error("E0282", "type annotations needed", binding.name.span, "`var` needs an initializer to infer its type"));
                return TypePool::ERROR;
            };
            let t = self.expr(init, None);
            if matches!(self.sema.types.get(t), Type::Atomic(_) | Type::Mutex(_)) {
                return self.check_coerce(init, t, t);
            }
            if t == TypePool::NULL || t == TypePool::VOID {
                self.err(
                    Diagnostic::error("E0282", format!("cannot infer a variable type from `{}`", self.tn(t)), self.ast.expr(init).span, "no usable type")
                        .with_help("write the type explicitly, e.g. `Player? p = null;`"),
                );
                return TypePool::ERROR;
            }
            return t;
        }
        let ty = self.resolve_type(binding.ty);
        if ty == TypePool::VOID {
            self.err(Diagnostic::error("E0277", "variables cannot have type `void`", self.ast.ty(binding.ty).span, "invalid type"));
            return TypePool::ERROR;
        }
        match init {
            Some(init) => {
                let want = self.init_ty(ty);
                self.coerce(init, want);
            }
            None if !binding.mutable => {
                self.err(
                    Diagnostic::error("E0381", format!("immutable variable `{}` must be initialized", binding.name.name), span, "declared without a value")
                        .with_help(format!("add an initializer, or declare it `mut {} {}` to zero-initialize it", self.tn(ty), binding.name.name)),
                );
            }
            None => {
                if let Some(path) = self.sema.zero_null_path(ty) {
                    self.err(self.zero_null_error(&binding.name.name, ty, &path, span));
                }
            }
        }
        ty
    }

    /// E0381 for a variable or global `name` of type `ty` declared without an initializer whose zero value
    /// holds a null non-null pointer at `path` (from [`Sema::zero_null_path`]).
    fn zero_null_error(&self, name: &str, ty: TypeId, path: &str, span: Span) -> Diagnostic {
        if path.is_empty() {
            let what = match self.sema.types.get(ty) {
                Type::Iface { .. } => "interface",
                Type::Fn { .. } => "function pointer",
                _ => "pointer",
            };
            Diagnostic::error("E0381", format!("non-null {what} `{name}` must be initialized"), span, "would start out as null")
                .with_help("initialize it, or make it nullable with `?`")
        } else {
            Diagnostic::error("E0381", format!("`{name}` must be initialized: `{name}{path}` is non-null"), span, "zero-initializing it would make it null")
                .with_help(format!("initialize it with a value of type `{}`, or make that field nullable with `?`", self.tn(ty)))
        }
    }

    fn compat(&self, from: TypeId, to: TypeId) -> Result<(), Option<String>> {
        if from == to || self.sema.types.is_lenient(from) || self.sema.types.is_lenient(to) {
            return Ok(());
        }
        let types = &self.sema.types;
        match (types.get(from), types.get(to)) {
            (Type::Null, Type::Ptr { nullable: true, .. } | Type::Iface { nullable: true, .. } | Type::Fn { nullable: true, .. }) => Ok(()),
            (Type::Null, Type::Iface { .. } | Type::Fn { .. }) => Err(Some("declare the type nullable with `?` to allow `null`".into())),
            (Type::Fn { params: fp, ret: fr, nullable: fnl }, Type::Fn { params: tp, ret: tr, nullable: tnl }) if fp == tp && fr == tr => {
                if *fnl && !*tnl {
                    return Err(Some("unwrap the nullable function pointer first with `if (fn(..) -> R f = value)` or `value ?? fallback`".into()));
                }
                Ok(())
            }
            (Type::Iface { decl: fd, mutable: fm, nullable: fnl }, Type::Iface { decl: td, mutable: tm, nullable: tnl }) if fd == td => {
                if *tm && !*fm {
                    return Err(Some("a read-only interface value cannot be used where a `mut` one is expected".into()));
                }
                if *fnl && !*tnl {
                    return Err(Some("unwrap the nullable interface value first with `if (Iface x = value)` or `value ?? fallback`".into()));
                }
                Ok(())
            }
            (Type::Ptr { pointee, mutable: fm, nullable: fnl }, Type::Iface { decl, mutable: tm, nullable: tnl }) => {
                if !self.implements(*pointee, *decl) {
                    return Err(Some(format!(
                        "`{}` does not implement interface `{}`; declare it with `struct {} : {} {{ ... }}`",
                        self.tn(*pointee),
                        self.sema.ifaces[decl].name,
                        self.tn(*pointee),
                        self.sema.ifaces[decl].name
                    )));
                }
                if *tm && !*fm {
                    return Err(Some("a `mut` interface value needs a mutable pointer; take the address with `&mut`".into()));
                }
                if *fnl && !*tnl {
                    return Err(Some("unwrap the nullable pointer first, or make the interface type nullable with `?`".into()));
                }
                Ok(())
            }
            (Type::Null, Type::Ptr { .. }) => Err(Some("pointers are non-null by default; declare the type with `?` (e.g. `T?`) to allow `null`".into())),
            (Type::Ptr { pointee: fp, mutable: fm, nullable: fnl }, Type::Ptr { pointee: tp, mutable: tm, nullable: tnl }) => {
                let pointee_ok = fp == tp
                    || matches!(types.get(*tp), Type::Void | Type::CUnknown)
                    || matches!(types.get(*fp), Type::CUnknown)
                    || (matches!(types.get(*fp), Type::CChar | Type::Int(IntKind::U8 | IntKind::I8)) && matches!(types.get(*tp), Type::CChar | Type::Int(IntKind::U8 | IntKind::I8)));
                if !pointee_ok {
                    return Err(None);
                }
                if *tm && !*fm {
                    return Err(Some("a read-only pointer cannot be used where a `mut` pointer is expected; take the address with `&mut`, or declare a reassignable read-only pointer as `T* mut name`".into()));
                }
                if *fnl && !*tnl {
                    return Err(Some("unwrap the nullable pointer first with `if (T* x = value)` or `value ?? fallback`".into()));
                }
                Ok(())
            }
            (Type::Int(a), Type::Int(b)) => {
                if (a.signed() == b.signed() && a.bits() <= b.bits()) || (!a.signed() && b.signed() && a.bits() < b.bits()) {
                    Ok(())
                } else {
                    Err(Some(format!("convert explicitly with `as {}`", b.vex_name())))
                }
            }
            (Type::Array { elem: ae, .. }, Type::Slice { elem: se, mutable: false }) if ae == se => Ok(()),
            (Type::Slice { elem: ae, mutable: true }, Type::Slice { elem: se, mutable: false }) if ae == se => Ok(()),
            (Type::Slice { elem: ae, mutable: false }, Type::Slice { elem: se, mutable: true }) if ae == se => {
                Err(Some("a read-only slice cannot be used where a `mut` slice is expected".into()))
            }
            (Type::CChar, Type::Int(IntKind::I8 | IntKind::U8)) | (Type::Int(IntKind::I8 | IntKind::U8), Type::CChar) => Ok(()),
            (Type::F32, Type::F64) => Ok(()),
            (Type::Int(_) | Type::F32 | Type::F64, Type::Int(_) | Type::F32 | Type::F64) => {
                Err(Some(format!("convert explicitly with `as {}`", self.tn(to))))
            }
            _ => Err(None),
        }
    }

    fn coerce(&mut self, e: ExprId, expected: TypeId) -> TypeId {
        let actual = self.expr(e, Some(expected));
        self.check_coerce(e, actual, expected)
    }

    /// Checks that the already-typed expression `e` (of type `actual`) converts to `expected`, recording coercions.
    fn check_coerce(&mut self, e: ExprId, actual: TypeId, expected: TypeId) -> TypeId {
        if matches!(self.sema.types.get(actual), Type::Atomic(_) | Type::Mutex(_)) {
            let span = self.ast.expr(e).span;
            let d = if matches!(self.sema.types.get(actual), Type::Atomic(_)) && !matches!(self.sema.types.get(expected), Type::Atomic(_) | Type::Error) {
                Diagnostic::error("E0907", format!("an `{}` cannot be read directly", self.tn(actual)), span, "atomic value").with_help("read it with `.load()`")
            } else {
                Diagnostic::error("E0908", format!("{} `{}` cannot be copied", concurrency::article(&self.tn(actual)), self.tn(actual)), span, "would copy it").with_help("share it by pointer: `&x` / `&mut x`")
            };
            self.err(d);
            return actual;
        }
        if let (Type::Array { elem: ae, .. }, Type::Slice { elem: se, mutable: false }) = (self.sema.types.get(actual), self.sema.types.get(expected))
            && ae == se
        {
            self.sema.coercions.insert(e, Coercion::ArrayToSlice { mutable: false });
        }
        if let (Type::Ptr { pointee, mutable: pm, nullable: false }, Type::Slice { elem: se, mutable: sm }) =
            (self.sema.types.get(actual).clone(), self.sema.types.get(expected).clone())
            && matches!(self.ast.expr(e).kind, ExprKind::AddrOf { .. })
            && let Type::Array { elem: ae, .. } = self.sema.types.get(pointee).clone()
            && ae == se
            && (pm || !sm)
        {
            let slice_ty = self.sema.types.slice(ae, pm);
            self.sema.expr_ty[e.idx()] = slice_ty;
            self.sema.coercions.insert(e, Coercion::ArrayToSlice { mutable: pm });
            return slice_ty;
        }
        if let (Type::Slice { elem: ae, mutable: true }, Type::Slice { elem: se, mutable: false }) = (self.sema.types.get(actual), self.sema.types.get(expected))
            && ae == se
        {
            self.sema.coercions.insert(e, Coercion::MutSliceToSlice);
        }
        if let (Type::Ptr { pointee, .. }, Type::Iface { decl, .. }) = (self.sema.types.get(actual).clone(), self.sema.types.get(expected).clone())
            && let Type::Struct(sd) = self.sema.types.get(pointee)
        {
            self.sema.coercions.insert(e, Coercion::ToIface { iface: decl, strukt: *sd });
        }
        if let Err(help) = self.compat(actual, expected) {
            let span = self.ast.expr(e).span;
            let mut d = Diagnostic::error("E0308", "mismatched types", span, format!("expected `{}`, found `{}`", self.tn(expected), self.tn(actual)));
            if let Some(h) = help {
                d = d.with_help(h);
            }
            self.err(d);
        }
        actual
    }

    fn set(&mut self, e: ExprId, t: TypeId) -> TypeId {
        self.sema.expr_ty[e.idx()] = t;
        t
    }

    fn lookup_local(&self, name: &str) -> Option<LocalId> {
        self.scopes.iter().rev().find_map(|s| s.get(name).copied())
    }

    fn namespace_of(&self, e: ExprId) -> Option<Item> {
        if let ExprKind::Ident(name) = &self.ast.expr(e).kind
            && self.lookup_local(name).is_none()
        {
            return match self.lookup_item(self.module, name) {
                Some(it @ (Item::Module(_) | Item::CNs(_) | Item::CppNs { .. } | Item::CppRecord { .. } | Item::CppEnum { .. } | Item::Enum(_) | Item::Struct(_) | Item::Distinct(_))) => Some(it),
                _ => None,
            };
        }
        if let ExprKind::Field { base, name } = &self.ast.expr(e).kind {
            match self.namespace_of(*base) {
                Some(Item::Module(m)) => {
                    if let Some(it @ (Item::Enum(_) | Item::Struct(_) | Item::Distinct(_))) = self.lookup_item(m, &name.name) {
                        return Some(it);
                    }
                }
                Some(Item::CppNs { header, ns }) => {
                    return self.cpp_namespace_step(header, ns, &name.name);
                }
                _ => {}
            }
        }
        None
    }

    /// If parameter `i` of C function `f` is a function pointer, returns its C type spelling (the
    /// written type, or the typedef name), usable as a cast.
    fn c_fn_ptr_param(&self, f: FuncId, i: usize) -> Option<String> {
        let (&(h, ref name), _) = self.sema.c_funcs.iter().find(|(_, id)| **id == f)?;
        let header = &self.sema.headers[h];
        let q = header.funcs.get(name)?.params.get(i)?.trim();
        if q.contains("(*") {
            return Some(q.to_string());
        }
        let base: String = q.split_whitespace().filter(|w| *w != "const").collect::<Vec<_>>().join(" ");
        let mut under = header.typedefs.get(&base)?;
        for _ in 0..16 {
            if under.contains("(*") {
                return Some(base);
            }
            under = header.typedefs.get(under.trim())?;
        }
        None
    }

    fn c_func(&mut self, h: usize, name: &str) -> Option<FuncId> {
        if let Some(f) = self.sema.c_funcs.get(&(h, name.to_string())) {
            return Some(*f);
        }
        let cf = self.sema.headers[h].funcs.get(name)?.clone();
        let mut types = std::mem::take(&mut self.sema.types);
        let header = &self.sema.headers[h];
        let ret = header.resolve(&cf.ret, &mut types);
        let params = cf.params.iter().enumerate().map(|(i, q)| ParamInfo { name: format!("arg{i}"), ty: header.resolve(q, &mut types), mutable: true }).collect();
        self.sema.types = types;
        let id = FuncId(self.sema.funcs.len() as u32);
        self.sema.funcs.push(FuncInfo {
            name: cf.name.clone(),
            c_name: cf.name.clone(),
            module: None,
            is_pub: true,
            decl: None,
            owner: None,
            params,
            ret,
            variadic: cf.variadic,
            self_kind: None,
            used: true,
            is_main: false,
            is_borrow: false,
            is_view: false,
            consumes: None,
            generic: false,
            inst: None,
        });
        self.sema.c_funcs.insert((h, name.to_string()), id);
        Some(id)
    }

    fn ns_member(&mut self, e: ExprId, ns: Item, name: &Ident) -> TypeId {
        match ns {
            Item::Module(m) => {
                if name.name.is_empty() {
                    return TypePool::ERROR;
                }
                let mname = self.ast.module(m).dotted();
                match self.lookup_item(m, &name.name) {
                    Some(Item::Func(f)) => {
                        self.check_pub(self.sema.func(f).is_pub, "function", name, self.sema.func(f).decl);
                        self.sema.expr_res[e.idx()] = Res::Func(f);
                        TypePool::ERROR
                    }
                    Some(Item::Global(g)) => {
                        self.check_pub(self.sema.global(g).is_pub, "global", name, Some(self.sema.global(g).decl));
                        self.sema.expr_res[e.idx()] = Res::Global(g);
                        self.sema.global(g).ty
                    }
                    Some(Item::Struct(_)) => {
                        self.err(
                            Diagnostic::error("E0423", format!("expected value, found struct `{}`", name.name), name.span, "not a value")
                                .with_help(format!("construct it with `{}.{} {{ ... }}`", mname.rsplit('.').next().unwrap_or(""), name.name)),
                        );
                        TypePool::ERROR
                    }
                    Some(Item::Enum(d)) => {
                        self.check_pub(self.sema.enums[&d].is_pub, "enum", name, Some(d));
                        self.sema.expr_res[e.idx()] = Res::EnumType;
                        self.sema.types.intern(Type::Enum(d))
                    }
                    _ => {
                        self.err(Diagnostic::error("E0425", format!("cannot find `{}` in module `{mname}`", name.name), name.span, "not found"));
                        TypePool::ERROR
                    }
                }
            }
            Item::Enum(d) => {
                if name.name.is_empty() {
                    return TypePool::ERROR;
                }
                let einfo = self.sema.enums[&d].clone();
                if einfo.module != self.module {
                    self.check_pub(einfo.is_pub, "enum", name, Some(d));
                }
                match einfo.variants.iter().enumerate().find(|(_, v)| v.name == name.name) {
                    Some((idx, v)) => {
                        if !v.fields.is_empty() {
                            self.err(
                                Diagnostic::error("E0063", format!("enum variant `{}.{}` has fields and must be constructed with `{{ ... }}`", einfo.name, v.name), name.span, "missing variant fields")
                                    .with_help(format!("write `{}.{} {{ ... }}`", einfo.name, v.name)),
                            );
                        }
                        self.sema.expr_res[e.idx()] = Res::EnumVariant(d, idx);
                        self.sema.types.intern(Type::Enum(d))
                    }
                    None => {
                        if let Some(&f) = self.sema.assoc_funcs.get(&(d, name.name.clone())) {
                            if self.sema.func(f).module != Some(self.module) {
                                self.check_pub(self.sema.func(f).is_pub, "function", name, self.sema.func(f).decl);
                            }
                            self.sema.expr_res[e.idx()] = Res::Func(f);
                            return TypePool::ERROR;
                        }
                        self.err(Diagnostic::error("E0599", format!("no variant or associated function `{}` on enum `{}`", name.name, einfo.name), name.span, "unknown variant or associated function"));
                        TypePool::ERROR
                    }
                }
            }
            Item::Struct(d) | Item::Distinct(d) => {
                if name.name.is_empty() {
                    return TypePool::ERROR;
                }
                let (tname, tmod, is_pub, what) = match ns {
                    Item::Struct(_) => {
                        let s = &self.sema.structs[&d];
                        (s.name.clone(), s.module, s.is_pub, "struct")
                    }
                    Item::Distinct(_) => {
                        let di = &self.sema.distincts[&d];
                        (di.name.clone(), di.module, di.is_pub, "distinct type")
                    }
                    _ => unreachable!(),
                };
                if tmod != self.module {
                    self.check_pub(is_pub, what, name, Some(d));
                }
                if let Some(&f) = self.sema.assoc_funcs.get(&(d, name.name.clone())) {
                    if self.sema.func(f).module != Some(self.module) {
                        self.check_pub(self.sema.func(f).is_pub, "function", name, self.sema.func(f).decl);
                    }
                    self.sema.expr_res[e.idx()] = Res::Func(f);
                    return TypePool::ERROR;
                }
                self.err(Diagnostic::error("E0599", format!("no associated function `{}` on `{tname}`", name.name), name.span, "unknown associated function"));
                TypePool::ERROR
            }
            Item::CNs(h) => {
                if name.name.is_empty() {
                    return TypePool::ERROR;
                }
                if let Some(f) = self.c_func(h, &name.name) {
                    self.sema.expr_res[e.idx()] = Res::Func(f);
                    return TypePool::ERROR;
                }
                self.sema.expr_res[e.idx()] = Res::CValue(name.name.clone());
                match self.sema.headers[h].values.get(&name.name).cloned() {
                    Some(q) => {
                        let mut types = std::mem::take(&mut self.sema.types);
                        let t = self.sema.headers[h].resolve(&q, &mut types);
                        self.sema.types = types;
                        t
                    }
                    None => TypePool::C_UNKNOWN,
                }
            }
            Item::CppNs { .. } | Item::CppRecord { .. } | Item::CppEnum { .. } => {
                self.cpp_ns_member(e, ns, name)
            }
            _ => TypePool::ERROR,
        }
    }

    fn check_pub(&mut self, is_pub: bool, what: &str, name: &Ident, decl: Option<DeclId>) {
        if !is_pub {
            let mut d = Diagnostic::error("E0603", format!("{what} `{}` is private", name.name), name.span, format!("private {what}"))
                .with_help("mark the item `pub` in its module to export it");
            if let Some(decl) = decl {
                d = d.with_label(self.decl_span(decl), "defined here");
            }
            self.err(d);
        }
    }

    fn expr(&mut self, e: ExprId, expected: Option<TypeId>) -> TypeId {
        let t = self.expr_inner(e, expected);
        self.set(e, t)
    }

    fn expr_inner(&mut self, e: ExprId, expected: Option<TypeId>) -> TypeId {
        let ex = self.ast.expr(e).clone();
        let exp_kind = expected.map(|t| self.sema.types.get(t).clone());
        let exp_underlying = expected.map(|t| self.sema.types.get(self.sema.underlying(t)).clone());
        match &ex.kind {
            ExprKind::Int(v) if matches!(exp_kind, Some(Type::Param(p)) if self.sema.type_params[p as usize].ops == OpBound::Num) => {
                if *v > 1 {
                    self.err(
                        Diagnostic::error("E0308", format!("integer literal `{v}` cannot be used as a generic `{}`", self.tn(expected.unwrap())), ex.span, "only `0` and `1` fit every numeric type")
                            .with_help("pass the value in as a parameter of type `T`"),
                    );
                }
                expected.unwrap()
            }
            ExprKind::Int(v) => match (expected, &exp_underlying) {
                (Some(t), Some(Type::Int(k))) => {
                    if k.bits() < 64 && *v >= (1u64 << (k.bits() - if k.signed() { 1 } else { 0 })) && !(k.signed() && *v == 1u64 << (k.bits() - 1)) {
                        self.err(Diagnostic::error("E0080", format!("literal out of range for `{}`", k.vex_name()), ex.span, "does not fit"));
                    }
                    t
                }
                (Some(t), Some(Type::F32 | Type::F64 | Type::CChar)) => t,
                _ if *v > i32::MAX as u64 => self.sema.types.intern(Type::Int(IntKind::I64)),
                _ => TypePool::INT,
            },
            ExprKind::Float(_) => match exp_underlying {
                Some(Type::F32 | Type::F64) => expected.unwrap(),
                _ => TypePool::F64,
            },
            ExprKind::Char(_) => match exp_underlying {
                Some(Type::Int(_) | Type::CChar) => expected.unwrap(),
                _ => TypePool::U8,
            },
            ExprKind::Bool(_) => match exp_underlying {
                Some(Type::Bool) => expected.unwrap(),
                _ => TypePool::BOOL,
            },
            ExprKind::Str(_) => {
                if let Some(Type::Ptr { pointee, .. }) = &exp_kind
                    && matches!(self.sema.types.get(*pointee), Type::CChar | Type::Int(IntKind::U8 | IntKind::I8))
                {
                    self.sema.coercions.insert(e, Coercion::StrLitToCStr);
                    return self.sema.types.ptr(*pointee, false, false);
                }
                TypePool::STRING
            }
            ExprKind::Null => match exp_kind {
                Some(Type::Ptr { nullable: true, .. } | Type::Iface { nullable: true, .. } | Type::Fn { nullable: true, .. }) => expected.unwrap(),
                _ => TypePool::NULL,
            },
            ExprKind::Collect { attr } => self.collect_expr(e, attr),
            ExprKind::Fields { ty, attr } => self.fields_expr(e, *ty, attr.as_deref()),
            ExprKind::Schema { ty, attrs } => self.schema_expr(e, *ty, attrs),
            ExprKind::Embed { path, align, dir } => self.embed_expr(e, path, *align, *dir, expected),
            ExprKind::TypeLayout { ty, kind } => self.type_layout_expr(*ty, *kind, ex.span),
            ExprKind::PtrSlice { ptr, len } => self.ptr_slice_expr(*ptr, *len, expected),
            ExprKind::Spawn { call } => self.check_spawn(e, *call),
            ExprKind::Ident(name) => {
                if let Some(l) = self.lookup_local(name) {
                    self.sema.expr_res[e.idx()] = Res::Local(l);
                    return self.sema.local(l).ty;
                }
                match self.lookup_item(self.module, name) {
                    Some(Item::Global(g)) => {
                        self.sema.expr_res[e.idx()] = Res::Global(g);
                        self.sema.global(g).ty
                    }
                    Some(Item::Func(f)) => {
                        self.sema.expr_res[e.idx()] = Res::Func(f);
                        self.func_value(f, ex.span)
                    }
                    Some(Item::Struct(_)) => {
                        self.err(
                            Diagnostic::error("E0423", format!("expected value, found struct `{name}`"), ex.span, "not a value")
                                .with_help(format!("construct it with `{name} {{ ... }}`")),
                        );
                        TypePool::ERROR
                    }
                    Some(Item::Enum(_)) => {
                        self.sema.expr_res[e.idx()] = Res::EnumType;
                        self.err(
                            Diagnostic::error("E0423", format!("expected value, found enum `{name}`"), ex.span, "not a value")
                                .with_help(format!("refer to a variant with `{name}.Variant`")),
                        );
                        TypePool::ERROR
                    }
                    Some(Item::Module(_) | Item::CNs(_) | Item::CppNs { .. } | Item::CppRecord { .. } | Item::CppEnum { .. }) => {
                        self.sema.expr_res[e.idx()] = Res::Namespace;
                        self.err(Diagnostic::error("E0423", format!("expected value, found namespace `{name}`"), ex.span, "not a value"));
                        TypePool::ERROR
                    }
                    Some(Item::Iface(_) | Item::Attr(_) | Item::Distinct(_)) => {
                        self.err(Diagnostic::error("E0423", format!("expected value, found type `{name}`"), ex.span, "not a value"));
                        TypePool::ERROR
                    }
                    None => {
                        let mut d = Diagnostic::error("E0425", format!("cannot find value `{name}` in this scope"), ex.span, "not found in this scope");
                        if name == "self" {
                            d = d.with_help("`self` is only available in functions that declare a `self` parameter");
                        }
                        self.err(d);
                        TypePool::ERROR
                    }
                }
            }
            ExprKind::Field { base, name } => {
                if let Some(t) = self.ctx_access(e, *base, name) {
                    return t;
                }
                if let Some(ns) = self.namespace_of(*base) {
                    self.sema.expr_res[base.idx()] = Res::Namespace;
                    let t = self.ns_member(e, ns, name);
                    if let Res::Func(f) = self.sema.expr_res[e.idx()] {
                        return self.func_value(f, ex.span);
                    }
                    if let Res::EnumVariant(ed, vidx) = self.sema.expr_res[e.idx()]
                        && self.sema.enums[&ed].generic
                    {
                        return self.generic_unit_variant(e, ed, vidx, expected, ex.span);
                    }
                    return t;
                }
                let bt = self.expr(*base, None);
                self.field_type(bt, name, e)
            }
            ExprKind::Index { base, index } => {
                let bt = self.expr(*base, None);
                let it = self.expr(*index, Some(TypePool::USIZE));
                if !self.sema.types.is_integer(it) && !self.sema.types.is_lenient(it) {
                    self.err(Diagnostic::error("E0308", "index must be an integer", self.ast.expr(*index).span, format!("found `{}`", self.tn(it))));
                }
                let target = match self.sema.types.get(bt) {
                    Type::Ptr { pointee, .. } if matches!(self.sema.types.get(*pointee), Type::Array { .. } | Type::Slice { .. } | Type::Simd { .. }) => *pointee,
                    _ => bt,
                };
                match self.sema.types.get(target).clone() {
                    Type::String => TypePool::U8,
                    Type::Array { elem, len } => {
                        if let Some(iv) = self.eval_const_int(*index)
                            && (iv < 0 || iv as usize >= len)
                        {
                            self.err(Diagnostic::error(
                                "E0820",
                                format!("array index `{iv}` is out of bounds for array of length `{len}`"),
                                self.ast.expr(*index).span,
                                "index out of bounds",
                            ));
                        }
                        elem
                    }
                    Type::Simd { elem, lanes } => {
                        if let Some(iv) = self.eval_const_int(*index)
                            && (iv < 0 || iv as usize >= lanes as usize)
                        {
                            self.err(Diagnostic::error(
                                "E0820",
                                format!("SIMD lane index `{iv}` is out of bounds for `{}` (length `{lanes}`)", self.tn(target)),
                                self.ast.expr(*index).span,
                                "index out of bounds",
                            ));
                        }
                        elem
                    }
                    Type::Slice { elem, .. } => elem,
                    Type::Error | Type::CUnknown => bt,
                    _ => {
                        self.err(Diagnostic::error("E0608", format!("cannot index into a value of type `{}`", self.tn(bt)), self.ast.expr(*base).span, "not indexable"));
                        TypePool::ERROR
                    }
                }
            }
            ExprKind::Slice { base, start, end } => {
                let bt = self.expr(*base, None);
                let st = self.expr(*start, Some(TypePool::USIZE));
                let et = self.expr(*end, Some(TypePool::USIZE));
                if !self.sema.types.is_integer(st) && !self.sema.types.is_lenient(st) {
                    self.err(Diagnostic::error("E0308", "slice start must be an integer", self.ast.expr(*start).span, format!("found `{}`", self.tn(st))));
                }
                if !self.sema.types.is_integer(et) && !self.sema.types.is_lenient(et) {
                    self.err(Diagnostic::error("E0308", "slice end must be an integer", self.ast.expr(*end).span, format!("found `{}`", self.tn(et))));
                }
                let want_mut = matches!(exp_kind, Some(Type::Slice { mutable: true, .. }));
                match self.sema.types.get(bt).clone() {
                    Type::Array { elem, len } => {
                        if let (Some(sv), Some(ev)) = (self.eval_const_int(*start), self.eval_const_int(*end))
                            && (sv < 0 || ev < sv || ev as usize > len)
                        {
                            self.err(Diagnostic::error(
                                "E0820",
                                format!("slice range `{sv}..{ev}` is out of bounds for array of length `{len}`"),
                                ex.span,
                                "range out of bounds",
                            ));
                        }
                        self.sema.types.slice(elem, want_mut)
                    }
                    Type::Slice { elem, mutable } => self.sema.types.slice(elem, want_mut && mutable),
                    Type::String => self.sema.types.slice(TypePool::U8, false),
                    Type::Error | Type::CUnknown => bt,
                    _ => {
                        self.err(Diagnostic::error("E0608", format!("cannot slice a value of type `{}`", self.tn(bt)), self.ast.expr(*base).span, "not sliceable"));
                        TypePool::ERROR
                    }
                }
            }
            ExprKind::ArrayLit(elems) => {
                let (exp_elem, exp_len) = match exp_kind {
                    Some(Type::Array { elem, len }) => (Some(elem), Some(len)),
                    Some(Type::Slice { elem, .. }) => (Some(elem), None),
                    _ => (None, None),
                };
                if elems.is_empty() {
                    if let Some(t) = expected.filter(|t| matches!(self.sema.types.get(*t), Type::Array { .. })) {
                        return t;
                    }
                    self.err(Diagnostic::error("E0282", "cannot infer type of empty array literal `[]`", ex.span, "type annotations needed"));
                    return TypePool::ERROR;
                }
                let first_ty = self.expr(elems[0], exp_elem);
                let elem_ty = exp_elem.unwrap_or(first_ty);
                if exp_elem.is_some() {
                    self.check_coerce(elems[0], first_ty, elem_ty);
                }
                for &el in &elems[1..] {
                    self.coerce(el, elem_ty);
                }
                if let Some(len) = exp_len
                    && elems.len() != len
                {
                    self.err(Diagnostic::error(
                        "E0308",
                        format!("array literal has {} element{}, expected {len}", elems.len(), if elems.len() == 1 { "" } else { "s" }),
                        ex.span,
                        format!("expected {len} elements"),
                    ));
                    return self.sema.types.array(elem_ty, len);
                }
                self.sema.types.array(elem_ty, elems.len())
            }
            ExprKind::Call { callee, type_args, args } => self.call(e, *callee, type_args, args, expected),
            ExprKind::Unary { op, operand } => {
                let pass = if matches!(op, UnOp::Neg | UnOp::BitNot | UnOp::Not) { expected } else { None };
                let t = self.expr(*operand, pass);
                let ut = self.sema.underlying(t);
                let span = self.ast.expr(*operand).span;
                if *op != UnOp::Deref && self.atomic_operand(t, span) {
                    return TypePool::ERROR;
                }
                match op {
                    UnOp::Neg
                        if self.sema.types.is_numeric(ut)
                            || self.sema.types.is_lenient(t)
                            || self.param_ops(t) == OpBound::Num
                            || matches!(self.sema.types.get(t), Type::Simd { elem, .. } if self.sema.types.is_float(*elem) || matches!(self.sema.types.get(*elem), Type::Int(k) if k.signed())) =>
                    {
                        t
                    }
                    UnOp::BitNot
                        if self.sema.types.is_integer(ut)
                            || self.sema.types.is_lenient(t)
                            || matches!(self.sema.types.get(t), Type::Simd { elem, .. } if self.sema.types.is_integer(*elem)) =>
                    {
                        t
                    }
                    UnOp::Not if ut == TypePool::BOOL || self.sema.types.is_lenient(t) => t,
                    UnOp::Deref => match self.sema.types.get(t).clone() {
                        Type::Ptr { pointee, .. } => {
                            if matches!(self.sema.types.get(pointee), Type::Void) {
                                self.err(Diagnostic::error("E0614", "cannot dereference a `void*` pointer", span, "points to `void`").with_help("cast it to a typed pointer first with `as`"));
                                return TypePool::ERROR;
                            }
                            pointee
                        }
                        Type::Error | Type::CUnknown => t,
                        _ => {
                            self.err(Diagnostic::error("E0614", format!("type `{}` cannot be dereferenced", self.tn(t)), span, "not a pointer"));
                            TypePool::ERROR
                        }
                    },
                    _ => {
                        let what = match op {
                            UnOp::Not => "`!` requires a `bool`",
                            UnOp::Neg => "`-` requires a number",
                            _ => "`~` requires an integer",
                        };
                        self.err(Diagnostic::error("E0600", format!("cannot apply unary operator to type `{}`", self.tn(t)), span, what));
                        TypePool::ERROR
                    }
                }
            }
            ExprKind::AddrOf { mutable, operand } => {
                let pass = match exp_kind {
                    Some(Type::Ptr { pointee, .. }) if matches!(self.ast.expr(*operand).kind, ExprKind::StructLit { .. }) => Some(pointee),
                    _ => None,
                };
                let t = self.expr(*operand, pass);
                if t == TypePool::ERROR {
                    return t;
                }
                if let ExprKind::Index { base, .. } = self.ast.expr(*operand).kind {
                    let bt = self.sema.ty(base);
                    let target = self.sema.types.pointee(bt).map(|p| p.0).unwrap_or(bt);
                    if self.sema.types.is_simd(target) {
                        self.err(Diagnostic::error(
                            "E0745",
                            format!("cannot take the address of a SIMD vector lane (`{}`)", self.tn(target)),
                            ex.span,
                            "SIMD lanes do not have individual addresses",
                        ).with_help("store the vector to an array or slice first with `.store(...)`"));
                        return TypePool::ERROR;
                    }
                }
                if let Some(Type::Slice { elem: se, mutable: sm }) = exp_kind
                    && let Type::Array { elem: ae, .. } = self.sema.types.get(t).clone()
                    && se == ae
                    && (*mutable || !sm)
                {
                    self.sema.coercions.insert(e, Coercion::ArrayToSlice { mutable: *mutable });
                    return self.sema.types.slice(ae, *mutable);
                }
                self.sema.types.ptr(t, *mutable, false)
            }
            ExprKind::Binary { op, lhs, rhs } => self.binary(*op, *lhs, *rhs, expected, ex.span),
            ExprKind::Assign { op, target, value } => {
                let tt = self.expr(*target, None);
                if matches!(self.sema.types.get(tt), Type::Atomic(_)) {
                    self.expr(*value, None);
                    self.err(
                        Diagnostic::error("E0907", format!("cannot assign to an `{}`", self.tn(tt)), self.ast.expr(*target).span, "atomic value")
                            .with_help(if op.is_some() { "use `.add(v)` / `.sub(v)` / `.and(v)` / `.or(v)` / `.xor(v)`" } else { "use `.store(v)`" }),
                    );
                    return tt;
                }
                self.check_assign_rhs(*op, *target, tt, *value);
                tt
            }
            ExprKind::Cast { expr, ty } => {
                let target = self.resolve_type(*ty);
                let utarget = self.sema.underlying(target);
                let from = self.expr(*expr, if self.sema.types.is_numeric(utarget) || utarget == TypePool::BOOL { Some(target) } else { None });
                let ufrom = self.sema.underlying(from);
                let types = &self.sema.types;
                let from_simple_enum = matches!(types.get(ufrom), Type::Enum(d) if !self.sema.enums[d].is_tagged) || matches!(types.get(ufrom), Type::CppEnum { .. });
                let target_simple_enum = matches!(types.get(utarget), Type::Enum(d) if !self.sema.enums[d].is_tagged) || matches!(types.get(utarget), Type::CppEnum { .. });
                let ok = types.is_lenient(from)
                    || types.is_lenient(target)
                    || (types.is_numeric(ufrom) && types.is_numeric(utarget))
                    || (ufrom == TypePool::BOOL && (types.is_integer(utarget) || utarget == TypePool::BOOL))
                    || ((from_simple_enum || types.is_integer(ufrom)) && (target_simple_enum || types.is_integer(utarget)))
                    || (types.is_ptr(from) && types.is_ptr(target))
                    || (types.is_ptr(from) && matches!(types.get(utarget), Type::Int(IntKind::Usize | IntKind::Isize)))
                    || ufrom == utarget
                    || from == target;
                if !ok {
                    self.err(Diagnostic::error("E0605", format!("non-primitive cast: `{}` as `{}`", self.tn(from), self.tn(target)), ex.span, "invalid cast"));
                }
                target
            }
            ExprKind::StructLit { ty, fields } => self.struct_lit(e, *ty, fields, ex.span, expected),
            ExprKind::Try { operand } => self.check_try(*operand, ex.span),
            ExprKind::Catch { operand, binding, handler } => self.check_catch(e, *operand, binding.as_ref(), *handler, ex.span),
            ExprKind::Coalesce { lhs, rhs } => {
                let lt = self.expr(*lhs, None);
                if let Some(shape) = self.sema.try_shape(self.ast, lt) {
                    return self.coalesce_value(shape, lt, *lhs, *rhs);
                }
                match self.sema.types.get(lt).clone() {
                    Type::Ptr { nullable: true, .. } | Type::Iface { nullable: true, .. } | Type::Fn { nullable: true, .. } => {
                        let nonnull = self.sema.types.non_null(lt).unwrap();
                        let rt = self.expr(*rhs, Some(nonnull));
                        if self.compat(rt, nonnull).is_ok() {
                            self.check_coerce(*rhs, rt, nonnull);
                            nonnull
                        } else if self.compat(rt, lt).is_ok() {
                            lt
                        } else {
                            self.err(Diagnostic::error("E0308", "mismatched types", self.ast.expr(*rhs).span, format!("expected `{}`, found `{}`", self.tn(nonnull), self.tn(rt))));
                            TypePool::ERROR
                        }
                    }
                    Type::Error | Type::CUnknown => {
                        self.expr(*rhs, None);
                        lt
                    }
                    _ => {
                        self.expr(*rhs, None);
                        self.err(
                            Diagnostic::error("E0308", "`??` requires a nullable pointer on its left side", self.ast.expr(*lhs).span, format!("`{}` can never be null", self.tn(lt)))
                                .with_help("remove the `??` fallback"),
                        );
                        TypePool::ERROR
                    }
                }
            }
            ExprKind::Error => TypePool::ERROR,
        }
    }

    fn field_type(&mut self, bt: TypeId, name: &Ident, e: ExprId) -> TypeId {
        if name.name.is_empty() {
            return TypePool::ERROR;
        }
        let target = match self.sema.types.get(bt) {
            Type::Ptr { pointee, .. } => *pointee,
            _ => bt,
        };
        match self.sema.types.get(target).clone() {
            Type::Struct(d) => {
                let info = self.sema.structs[&d].clone();
                match info.fields.iter().find(|f| f.name == name.name) {
                    Some(f) => {
                        if !f.is_pub && info.module != self.module {
                            self.err(
                                Diagnostic::error("E0616", format!("field `{}` of struct `{}` is private", name.name, info.name), name.span, "private field")
                                    .with_label(f.span, "declared here without `pub`"),
                            );
                        }
                        f.ty
                    }
                    None => {
                        let mut d = Diagnostic::error("E0609", format!("no field `{}` on type `{}`", name.name, info.name), name.span, "unknown field");
                        if self.sema.methods.contains_key(&(d_of(target, &self.sema.types), name.name.clone())) {
                            d = d.with_help(format!("`{}` is a method; call it with `.{}(...)`", name.name, name.name));
                        } else {
                            let names: Vec<String> = info.fields.iter().map(|f| format!("`{}`", f.name)).collect();
                            if !names.is_empty() {
                                d = d.with_note(format!("available fields are: {}", names.join(", ")));
                            }
                        }
                        self.err(d);
                        TypePool::ERROR
                    }
                }
            }
            Type::String => match name.name.as_str() {
                "len" => TypePool::USIZE,
                "ptr" => self.sema.types.ptr(TypePool::U8, false, false),
                _ => {
                    self.err(Diagnostic::error("E0609", format!("no field `{}` on type `string`", name.name), name.span, "unknown field").with_note("`string` has the fields `len` and `ptr`"));
                    TypePool::ERROR
                }
            },
            Type::Slice { elem, mutable } => match name.name.as_str() {
                "len" => TypePool::USIZE,
                "ptr" => self.sema.types.ptr(elem, mutable, false),
                _ => {
                    self.err(Diagnostic::error("E0609", format!("no field `{}` on slice type `{}`", name.name, self.tn(target)), name.span, "unknown field").with_note("slices have the fields `len` and `ptr`"));
                    TypePool::ERROR
                }
            },
            Type::Array { elem, .. } => match name.name.as_str() {
                "len" => TypePool::USIZE,
                "ptr" => self.sema.types.ptr(elem, false, false),
                _ => {
                    self.err(Diagnostic::error("E0609", format!("no field `{}` on array type `{}`", name.name, self.tn(target)), name.span, "unknown field").with_note("arrays have `.len`"));
                    TypePool::ERROR
                }
            },
            Type::Arena => match name.name.as_str() {
                "len" | "cap" => TypePool::USIZE,
                _ => {
                    self.err(Diagnostic::error("E0609", format!("no field `{}` on `Arena`", name.name), name.span, "unknown field"));
                    TypePool::ERROR
                }
            },
            Type::Simd { .. } => match name.name.as_str() {
                "len" => TypePool::USIZE,
                _ => {
                    self.err(Diagnostic::error("E0609", format!("no field `{}` on SIMD type `{}`", name.name, self.tn(target)), name.span, "unknown field").with_note("SIMD vectors have `.len`"));
                    TypePool::ERROR
                }
            },
            Type::CNamed(c) => match self.sema.c_field_type(&c, &name.name) {
                Some(t) => t,
                None if !self.sema.c_record_known(&c) => TypePool::C_UNKNOWN,
                None => {
                    self.err(Diagnostic::error("E0609", format!("no field `{}` on C type `{c}`", name.name), name.span, "unknown field"));
                    TypePool::ERROR
                }
            },
            Type::CppRecord { header, record } => {
                let is_pod = self.sema.cpp_headers[header].records[record].is_pod;
                let qname = self.sema.cpp_headers[header].records[record].qualified_name.clone();
                if !is_pod {
                    self.err(Diagnostic::error(
                        "E0609",
                        format!("cannot directly access field `{}` on opaque C++ class `{qname}`", name.name),
                        name.span,
                        "non-POD C++ class; use methods instead",
                    ));
                    return TypePool::ERROR;
                }
                let mut types = std::mem::take(&mut self.sema.types);
                let ft = crate::cpp_shim::cpp_field_type(&self.sema.cpp_headers, header, record, &name.name, &mut types);
                self.sema.types = types;
                match ft {
                    Some(t) => {
                        self.mark_cpp_type_used(t);
                        t
                    }
                    None => {
                        self.err(Diagnostic::error("E0609", format!("no field `{}` on C++ struct `{qname}`", name.name), name.span, "unknown field"));
                        TypePool::ERROR
                    }
                }
            }
            Type::Error | Type::CUnknown => target,
            _ => {
                let _ = e;
                self.err(Diagnostic::error("E0609", format!("type `{}` has no fields", self.tn(bt)), name.span, "unknown field"));
                TypePool::ERROR
            }
        }
    }

    /// Resolves built-in calls and hands back an already checked receiver for ordinary method lookup.
    fn try_builtin_call(
        &mut self,
        e: ExprId,
        callee: ExprId,
        type_args: &[TypeExprId],
        args: &[ExprId],
        receiver_ty: &mut Option<TypeId>,
    ) -> Option<TypeId> {
        if let Some(t) = self.simd_constructor(e, callee, args) {
            return Some(t);
        }
        let ExprKind::Field { base, name } = &self.ast.expr(callee).kind.clone() else { return None };
        let base = *base;
        let name = name.clone();
        let span = self.ast.expr(e).span;

        // Static constructors: `Arena.create(cap)`, `string.format(&mut arena, fmt, ...)`, `Pool<T>.create(cap)`
        if let ExprKind::Ident(bname) = &self.ast.expr(base).kind.clone()
            && self.lookup_local(bname).is_none()
            && self.lookup_item(self.module, bname).is_none()
        {
            if bname == "Parallel"
                && let Some(t) = self.parallel_static(e, base, &name, args)
            {
                return Some(t);
            }
            if let Some(t) = self.simd_static(e, base, bname, &name, args) {
                return Some(t);
            }
            match (bname.as_str(), name.name.as_str()) {
                ("Arena", "create") => {
                    self.sema.expr_res[base.idx()] = Res::Namespace;
                    if args.len() != 1 {
                        self.err(Diagnostic::error("E0061", format!("`Arena.create` takes 1 argument but {} were supplied", args.len()), span, "expected 1 argument (`usize` capacity)"));
                        for a in args {
                            self.expr(*a, None);
                        }
                    } else {
                        self.coerce(args[0], TypePool::USIZE);
                    }
                    self.sema.builtin_calls.insert(e, BuiltinCall::ArenaCreate);
                    return Some(TypePool::ARENA);
                }
                ("string", "format") => {
                    self.sema.expr_res[base.idx()] = Res::Namespace;
                    let arena_ptr = self.sema.types.ptr(TypePool::ARENA, true, false);
                    if args.len() < 2 {
                        self.err(Diagnostic::error("E0061", "`string.format` requires at least 2 arguments (`&mut Arena`, format string)", span, "expected at least 2 arguments"));
                        for a in args {
                            self.expr(*a, None);
                        }
                    } else {
                        self.coerce(args[0], arena_ptr);
                        if !matches!(self.ast.expr(args[1]).kind, ExprKind::Str(_)) {
                            self.err(Diagnostic::error("E0308", "`string.format` format argument must be a string literal", self.ast.expr(args[1]).span, "expected string literal"));
                        }
                        self.sema.coercions.insert(args[1], Coercion::StrLitToCStr);
                        let cchar = self.sema.types.intern(Type::CChar);
                        let cstr = self.sema.types.ptr(cchar, false, false);
                        self.set(args[1], cstr);
                        for &a in &args[2..] {
                            if matches!(self.ast.expr(a).kind, ExprKind::Str(_)) {
                                self.sema.coercions.insert(a, Coercion::StrLitToCStr);
                                self.set(a, cstr);
                            } else {
                                let t = self.expr(a, None);
                                if t == TypePool::STRING || matches!(self.sema.types.get(t), Type::Struct(_)) {
                                    self.err(Diagnostic::error("E0617", format!("cannot pass `{}` directly to `string.format` varargs", self.tn(t)), self.ast.expr(a).span, "not C-varargs compatible"));
                                }
                            }
                        }
                    }
                    self.sema.builtin_calls.insert(e, BuiltinCall::StringFormat);
                    return Some(TypePool::STRING);
                }
                _ => {}
            }
        }

        // `ctx.field(...)`: a function pointer stored in the context, handled by `call`.
        if self.is_ctx_ident(base) {
            return None;
        }
        // Check receiver type for Arena or Pool<T> methods
        if self.namespace_of(base).is_some() {
            self.sema.expr_res[base.idx()] = Res::Namespace;
            if name.name.is_empty() {
                return Some(TypePool::ERROR);
            }
            return None;
        }
        if let ExprKind::Ident(bname) = &self.ast.expr(base).kind
            && self.lookup_local(bname).is_none()
            && self.lookup_item(self.module, bname).is_some_and(|it| !matches!(it, Item::Global(_)))
        {
            return None;
        }
        let bt = self.expr(base, None);
        *receiver_ty = Some(bt);
        if name.name.is_empty() {
            return Some(TypePool::ERROR);
        }
        let target = match self.sema.types.get(bt) {
            Type::Ptr { pointee, .. } => *pointee,
            _ => bt,
        };
        if let Some(t) = self.concurrency_method(e, target, &name, args) {
            return Some(t);
        }
        if let Some(t) = self.simd_method(e, target, &name, args) {
            return Some(t);
        }
        match self.sema.types.get(target).clone() {
            Type::Arena => match name.name.as_str() {
                "alloc" => {
                    let elem = if type_args.len() == 1 {
                        self.resolve_type(type_args[0])
                    } else {
                        self.err(Diagnostic::error("E0282", "`arena.alloc` requires a type argument, e.g. `arena.alloc<Player>()`", name.span, "missing `<T>`"));
                        TypePool::ERROR
                    };
                    if !args.is_empty() {
                        self.err(Diagnostic::error("E0061", "`arena.alloc<T>()` takes 0 arguments", span, "unexpected arguments"));
                        for a in args {
                            self.expr(*a, None);
                        }
                    }
                    self.sema.builtin_calls.insert(e, BuiltinCall::ArenaAlloc(elem));
                    Some(self.sema.types.ptr(elem, true, false))
                }
                "alloc_slice" => {
                    let elem = if type_args.len() == 1 {
                        self.resolve_type(type_args[0])
                    } else {
                        self.err(Diagnostic::error("E0282", "`arena.alloc_slice` requires a type argument, e.g. `arena.alloc_slice<int>(64)`", name.span, "missing `<T>`"));
                        TypePool::ERROR
                    };
                    if args.len() != 1 {
                        self.err(Diagnostic::error("E0061", "`arena.alloc_slice<T>(n)` takes 1 argument", span, "expected length argument"));
                        for a in args {
                            self.expr(*a, None);
                        }
                    } else {
                        self.coerce(args[0], TypePool::USIZE);
                    }
                    self.sema.builtin_calls.insert(e, BuiltinCall::ArenaAllocSlice(elem));
                    Some(self.sema.types.slice(elem, true))
                }
                "reset" => {
                    if !args.is_empty() {
                        self.err(Diagnostic::error("E0061", "`arena.reset()` takes 0 arguments", span, "unexpected arguments"));
                    }
                    self.sema.builtin_calls.insert(e, BuiltinCall::ArenaReset);
                    Some(TypePool::VOID)
                }
                "destroy" => {
                    if !args.is_empty() {
                        self.err(Diagnostic::error("E0061", "`arena.destroy()` takes 0 arguments", span, "unexpected arguments"));
                    }
                    self.sema.builtin_calls.insert(e, BuiltinCall::ArenaDestroy);
                    Some(TypePool::VOID)
                }
                _ => {
                    self.err(Diagnostic::error("E0599", format!("no method named `{}` on `Arena`", name.name), name.span, "unknown method"));
                    Some(TypePool::ERROR)
                }
            },
            _ => None,
        }
    }

    /// Checks a call, reusing the receiver type from built-in lookup to visit chained calls only once.
    fn call(&mut self, e: ExprId, callee: ExprId, type_args: &[TypeExprId], args: &[ExprId], expected: Option<TypeId>) -> TypeId {
        let mut receiver_ty = None;
        if let Some(ret) = self.try_builtin_call(e, callee, type_args, args, &mut receiver_ty) {
            return ret;
        }
        let callee_ex = self.ast.expr(callee).clone();
        let mut method_recv: Option<TypeId> = None;
        if let ExprKind::Field { base, name } = &callee_ex.kind
            && let Some(t) = self.ctx_access(callee, *base, name)
        {
            self.set(callee, t);
            if matches!(self.sema.types.get(t), Type::Fn { .. }) {
                return self.fn_ptr_call(e, callee, t, args);
            }
            if !self.sema.types.is_lenient(t) {
                self.err(Diagnostic::error("E0618", format!("context field `{}` is not a function", name.name), name.span, "not callable"));
            }
            for a in args {
                self.expr(*a, None);
            }
            return TypePool::ERROR;
        }
        let func = match &callee_ex.kind {
            ExprKind::Field { base, name } => {
                if let Some(ns) = self.namespace_of(*base) {
                    self.sema.expr_res[base.idx()] = Res::Namespace;
                    if matches!(ns, Item::CppNs { .. } | Item::CppRecord { .. }) {
                        return self.cpp_ns_call(e, callee, ns, name, args);
                    }
                    let t = self.ns_member(callee, ns, name);
                    match self.sema.expr_res[callee.idx()].clone() {
                        Res::Func(f) => Some(f),
                        Res::CValue(_) if t == TypePool::C_UNKNOWN => {
                            let header = match ns {
                                Item::CNs(h) => self.sema.headers[h].header.clone(),
                                _ => String::new(),
                            };
                            self.err(
                                Diagnostic::error("E0425", format!("cannot find function `{}` in C header `{header}`", name.name), name.span, "not declared by the header")
                                    .with_note("function-like macros cannot be imported; wrap them in a C function"),
                            );
                            None
                        }
                        Res::None => None,
                        _ => {
                            self.err(Diagnostic::error("E0618", format!("`{}` is not a function", name.name), name.span, "not callable"));
                            None
                        }
                    }
                } else {
                    let bt = receiver_ty.unwrap_or_else(|| self.expr(*base, None));
                    self.set(callee, TypePool::ERROR);
                    let target = self.sema.types.pointee(bt).map(|p| p.0).unwrap_or(bt);
                    match self.sema.types.get(target).clone() {
                        Type::Iface { decl, .. } => return self.iface_call(e, *base, bt, decl, name, args),
                        Type::Param(p) => return self.bound_call(e, bt, p, name, args),
                        Type::CppRecord { header, record } => return self.cpp_method_call(e, *base, bt, header, record, name, args),
                        _ => {}
                    }
                    if let Some(sd) = self.sema.struct_of(bt)
                        && !self.sema.methods.contains_key(&(self.sema.origin(sd), name.name.clone()))
                        && let Some(Type::Fn { .. }) = self.sema.structs.get(&sd).and_then(|i| i.fields.iter().find(|f| f.name == name.name)).map(|f| self.sema.types.get(f.ty).clone())
                    {
                        let t = self.field_type(bt, name, callee);
                        self.set(callee, t);
                        return self.fn_ptr_call(e, callee, t, args);
                    }
                    match self.sema.struct_of(bt) {
                        Some(sd) => match self.sema.methods.get(&(self.sema.origin(sd), name.name.clone())).copied() {
                            Some(f) => {
                                let finfo = self.sema.func(f).clone();
                                if !finfo.is_pub && finfo.module != Some(self.module) && !self.in_instance {
                                    self.err(
                                        Diagnostic::error("E0624", format!("method `{}` is private", name.name), name.span, "private method")
                                            .with_label(self.decl_span(finfo.decl.unwrap()), "defined here without `pub`"),
                                    );
                                }
                                if !finfo.generic
                                    && let Some(want) = finfo.params.first().and_then(|p| self.sema.struct_of(p.ty))
                                    && want != sd
                                    && !self.sema.types.is_lenient(bt)
                                {
                                    self.err(Diagnostic::error(
                                        "E0599",
                                        format!("method `{}` is defined for `{}`, not for `{}`", name.name, self.tn(finfo.params[0].ty), self.tn(bt)),
                                        name.span,
                                        "receiver type mismatch",
                                    ));
                                }
                                method_recv = Some(bt);
                                Some(f)
                            }
                            None => {
                                let sname = self.sema.structs.get(&sd).map(|i| i.name.clone()).or_else(|| self.sema.enums.get(&sd).map(|i| i.name.clone())).unwrap_or_default();
                                let mut d = Diagnostic::error("E0599", format!("no method named `{}` found for struct `{sname}`", name.name), name.span, "method not found");
                                d = d.with_help(format!("methods are functions whose first parameter is `self`, e.g. `void {}({sname}* self)`", name.name));
                                self.err(d);
                                None
                            }
                        },
                        None => {
                            if !self.sema.types.is_lenient(bt) {
                                self.err(Diagnostic::error("E0599", format!("no method named `{}` found for type `{}`", name.name, self.tn(bt)), name.span, "method not found"));
                            }
                            None
                        }
                    }
                }
            }
            ExprKind::Ident(name) if self.lookup_local(name).is_none() => match self.lookup_item(self.module, name) {
                Some(Item::Func(f)) => {
                    self.sema.expr_res[callee.idx()] = Res::Func(f);
                    Some(f)
                }
                Some(Item::Struct(_)) => {
                    self.err(
                        Diagnostic::error("E0423", format!("`{name}` is a struct, not a function"), callee_ex.span, "not callable")
                            .with_help(format!("construct it with `{name} {{ field: value, ... }}`")),
                    );
                    None
                }
                Some(Item::Global(g)) if matches!(self.sema.types.get(self.sema.global(g).ty), Type::Fn { .. }) => {
                    let t = self.expr(callee, None);
                    return self.fn_ptr_call(e, callee, t, args);
                }
                Some(_) => {
                    self.err(Diagnostic::error("E0618", format!("`{name}` is not a function"), callee_ex.span, "not callable"));
                    None
                }
                None => {
                    self.err(Diagnostic::error("E0425", format!("cannot find function `{name}` in this scope"), callee_ex.span, "not found in this scope"));
                    None
                }
            },
            _ => {
                let t = self.expr(callee, None);
                if matches!(self.sema.types.get(t), Type::Fn { .. }) {
                    return self.fn_ptr_call(e, callee, t, args);
                }
                if !self.sema.types.is_lenient(t) {
                    self.err(Diagnostic::error("E0618", format!("expected function, found `{}`", self.tn(t)), callee_ex.span, "not callable"));
                }
                None
            }
        };
        let Some(f) = func else {
            for a in args {
                self.expr(*a, None);
            }
            return TypePool::ERROR;
        };
        if self.sema.func(f).generic {
            return self.generic_call(e, callee, f, type_args, args, method_recv, expected);
        }
        if !type_args.is_empty() {
            let span = self.ast.ty(type_args[0]).span.to(self.ast.ty(*type_args.last().unwrap()).span);
            self.err(Diagnostic::error("E0107", format!("function `{}` takes no type arguments", self.sema.func(f).name), span, "unexpected type arguments"));
        }
        if self.marks_use() {
            self.sema.funcs[f.0 as usize].used = true;
        }
        let finfo = self.sema.func(f).clone();
        let mut params: &[ParamInfo] = &finfo.params;
        if let Some(rt) = method_recv {
            let adjust = recv_adjust(finfo.self_kind, self.sema.types.is_ptr(rt));
            self.sema.method_calls.insert(e, MethodCall { func: f, adjust });
            params = &params[1..];
        }
        let span = self.ast.expr(e).span;
        let ok_arity = if finfo.variadic { args.len() >= params.len() } else { args.len() == params.len() };
        if !ok_arity {
            let at_least = if finfo.variadic { "at least " } else { "" };
            let plural = if params.len() == 1 { "" } else { "s" };
            let mut d = Diagnostic::error(
                "E0061",
                format!("function `{}` takes {at_least}{} argument{plural} but {} {} supplied", finfo.name, params.len(), args.len(), if args.len() == 1 { "was" } else { "were" }),
                span,
                format!("expected {at_least}{} argument{plural}", params.len()),
            );
            if let Some(decl) = finfo.decl {
                d = d.with_label(self.decl_span(decl), "function defined here");
            }
            self.err(d);
        }
        for (i, a) in args.iter().enumerate() {
            match params.get(i) {
                Some(p) => match self.c_fn_ptr_param(f, i) {
                    Some(c_ty) => {
                        let at = self.expr(*a, None);
                        if matches!(self.sema.types.get(at), Type::Fn { nullable: false, .. }) {
                            self.sema.c_fn_casts.insert(*a, c_ty);
                        } else {
                            self.check_coerce(*a, at, p.ty);
                        }
                    }
                    None => {
                        self.coerce(*a, p.ty);
                    }
                },
                None => {
                    if matches!(self.ast.expr(*a).kind, ExprKind::Str(_)) && finfo.variadic {
                        self.sema.coercions.insert(*a, Coercion::StrLitToCStr);
                        let cstr = self.sema.types.intern(Type::CChar);
                        let t = self.sema.types.ptr(cstr, false, false);
                        self.set(*a, t);
                    } else {
                        let t = self.expr(*a, None);
                        if t == TypePool::STRING || matches!(self.sema.types.get(t), Type::Struct(_)) {
                            self.err(
                                Diagnostic::error("E0617", format!("cannot pass a `{}` value to a variadic C function", self.tn(t)), self.ast.expr(*a).span, "not C-compatible")
                                    .with_help(if t == TypePool::STRING { "pass `(int)len` and `ptr`, e.g. `printf(\"%.*s\", s.len as int, s.ptr)`" } else { "pass individual fields instead" }),
                            );
                        }
                    }
                }
            }
        }
        finfo.ret
    }

    fn binary(&mut self, op: BinOp, lhs: ExprId, rhs: ExprId, expected: Option<TypeId>, span: Span) -> TypeId {
        if op.is_logical() {
            self.coerce(lhs, TypePool::BOOL);
            self.without_try("the right side of `&&` / `||` is not always evaluated", |b| b.coerce(rhs, TypePool::BOOL));
            return TypePool::BOOL;
        }
        let outer = if op.is_comparison() { None } else { expected.filter(|t| self.sema.types.is_numeric(self.sema.underlying(*t))) };
        // A shift has its left operand's type: the shift count never types the shifted value
        // (`i64 x = 1 << n;` shifts a 64-bit 1, whatever `n`'s type).
        let (lt, rt) = if matches!(op, BinOp::Shl | BinOp::Shr) {
            let lt = self.expr(lhs, outer);
            (lt, self.expr(rhs, None))
        } else if is_literal(self.ast, lhs) && !is_literal(self.ast, rhs) {
            let rt = self.expr(rhs, outer);
            let lt = self.expr(lhs, Some(rt));
            (lt, rt)
        } else {
            let lt = self.expr(lhs, outer);
            let rt = self.expr(rhs, Some(lt));
            (lt, rt)
        };
        if self.atomic_operand(lt, self.ast.expr(lhs).span) || self.atomic_operand(rt, self.ast.expr(rhs).span) {
            return TypePool::ERROR;
        }
        let types = &self.sema.types;
        if types.is_lenient(lt) || types.is_lenient(rt) {
            return if op.is_comparison() { TypePool::BOOL } else if types.is_lenient(lt) { rt } else { lt };
        }
        if matches!(types.get(lt), Type::Param(_)) || matches!(types.get(rt), Type::Param(_)) {
            return self.param_binary(op, lt, rt, lhs, rhs, span);
        }
        if types.is_simd(lt) || types.is_simd(rt) {
            return self.simd_binary(op, lt, rt, lhs, rhs, span);
        }
        let mismatch = |b: &mut Self, help: Option<String>| {
            let mut d = Diagnostic::error(
                "E0369",
                format!("cannot apply `{}` to `{}` and `{}`", op.symbol(), b.tn(lt), b.tn(rt)),
                span,
                "incompatible operands",
            )
            .with_label(b.ast.expr(lhs).span, format!("`{}`", b.tn(lt)))
            .with_label(b.ast.expr(rhs).span, format!("`{}`", b.tn(rt)));
            if let Some(h) = help {
                d = d.with_help(h);
            }
            b.err(d);
            TypePool::ERROR
        };
        if matches!(types.get(lt), Type::Distinct(_)) || matches!(types.get(rt), Type::Distinct(_)) {
            if op.is_comparison() {
                if lt == rt {
                    let u = self.sema.underlying(lt);
                    if u == TypePool::BOOL {
                        if !matches!(op, BinOp::Eq | BinOp::Ne) {
                            mismatch(self, None);
                        }
                        return TypePool::BOOL;
                    }
                    if types.is_numeric(u) {
                        return TypePool::BOOL;
                    }
                }
                mismatch(self, Some("convert one side with `as`".into()));
                return TypePool::BOOL;
            }
            if matches!(op, BinOp::Shl | BinOp::Shr) {
                let ul = self.sema.underlying(lt);
                if types.is_integer(ul) && (types.is_integer(rt) || rt == lt) {
                    return lt;
                }
                return mismatch(self, Some("convert one side explicitly with `as`".into()));
            }
            if lt == rt {
                let u = self.sema.underlying(lt);
                let ok_kind = if op.is_bitwise() || op == BinOp::Rem { types.is_integer(u) } else { types.is_numeric(u) };
                if ok_kind {
                    return lt;
                }
                return mismatch(self, None);
            }
            return mismatch(self, Some("convert one side explicitly with `as`".into()));
        }
        if op.is_comparison() {
            let nullable_ref = |t: TypeId| matches!(types.get(t), Type::Iface { nullable: true, .. } | Type::Fn { nullable: true, .. });
            if (nullable_ref(lt) && rt == TypePool::NULL) || (nullable_ref(rt) && lt == TypePool::NULL) {
                if !matches!(op, BinOp::Eq | BinOp::Ne) {
                    mismatch(self, None);
                }
                return TypePool::BOOL;
            }
            let lp = types.is_ptr(lt) || lt == TypePool::NULL;
            let rp = types.is_ptr(rt) || rt == TypePool::NULL;
            if lp && rp {
                if !matches!(op, BinOp::Eq | BinOp::Ne) {
                    mismatch(self, Some("pointers can only be compared with `==` and `!=`".into()));
                }
                return TypePool::BOOL;
            }
            if lt == TypePool::BOOL && rt == TypePool::BOOL {
                if !matches!(op, BinOp::Eq | BinOp::Ne) {
                    mismatch(self, None);
                }
                return TypePool::BOOL;
            }
            if lt == rt && (matches!(types.get(lt), Type::Enum(d) if !self.sema.enums[d].is_tagged) || matches!(types.get(lt), Type::CppEnum { .. })) {
                if !matches!(op, BinOp::Eq | BinOp::Ne) {
                    mismatch(self, Some("enums can only be compared with `==` and `!=`".into()));
                }
                return TypePool::BOOL;
            }
            if lt == TypePool::STRING && rt == TypePool::STRING {
                if !matches!(op, BinOp::Eq | BinOp::Ne) {
                    mismatch(self, Some("strings can only be compared with `==` and `!=`".into()));
                }
                return TypePool::BOOL;
            }
            if lt == rt && matches!(types.get(lt), Type::Struct(_)) && self.sema.is_eq(lt) {
                if !matches!(op, BinOp::Eq | BinOp::Ne) {
                    mismatch(self, Some("structs can only be compared with `==` and `!=`".into()));
                }
                return TypePool::BOOL;
            }
            if types.is_numeric(lt) && types.is_numeric(rt) && (self.compat(rt, lt).is_ok() || self.compat(lt, rt).is_ok()) {
                return TypePool::BOOL;
            }
            mismatch(self, if types.is_numeric(lt) && types.is_numeric(rt) { Some("convert one side with `as`".into()) } else { None });
            return TypePool::BOOL;
        }
        let ok_kind = if op.is_bitwise() || op == BinOp::Rem {
            types.is_integer(lt) && types.is_integer(rt)
        } else {
            types.is_numeric(lt) && types.is_numeric(rt)
        };
        if !ok_kind {
            return mismatch(self, None);
        }
        if matches!(op, BinOp::Shl | BinOp::Shr) {
            return lt;
        }
        if self.compat(rt, lt).is_ok() {
            lt
        } else if self.compat(lt, rt).is_ok() {
            rt
        } else {
            mismatch(self, Some("convert one side explicitly with `as`".into()))
        }
    }

    fn resolve_enum_variant_path(&mut self, path: &[Ident]) -> Option<(DeclId, usize)> {
        let (ed, vident) = if path.len() == 2 {
            match self.lookup_item(self.module, &path[0].name) {
                Some(Item::Enum(d)) => (d, &path[1]),
                _ => return None,
            }
        } else if path.len() == 3 {
            match self.lookup_item(self.module, &path[0].name) {
                Some(Item::Module(m)) => match self.lookup_item(m, &path[1].name) {
                    Some(Item::Enum(d)) => {
                        let is_pub = self.sema.enums[&d].is_pub;
                        self.check_pub(is_pub, "enum", &path[1], Some(d));
                        (d, &path[2])
                    }
                    _ => return None,
                },
                _ => return None,
            }
        } else {
            return None;
        };
        let einfo = self.sema.enums[&ed].clone();
        match einfo.variants.iter().enumerate().find(|(_, v)| v.name == vident.name) {
            Some((idx, _)) => Some((ed, idx)),
            None => {
                self.err(Diagnostic::error("E0599", format!("no variant `{}` on enum `{}`", vident.name, einfo.name), vident.span, "unknown variant"));
                Some((ed, usize::MAX))
            }
        }
    }

    /// E0381 for each field a struct or variant literal leaves out whose zero value would be a null non-null
    /// pointer, interface or function pointer.
    fn check_omitted_fields(&mut self, what: &str, decl_fields: &[FieldInfo], given: &[(Ident, ExprId)], span: Span) {
        for f in decl_fields {
            if given.iter().any(|(n, _)| n.name == f.name) {
                continue;
            }
            if let Some(path) = self.sema.zero_null_path(f.ty) {
                self.err(
                    Diagnostic::error("E0381", format!("missing field `{}` in `{what}`: `{}{path}` is non-null", f.name, f.name), span, "an omitted field is zero-initialized, which would make it null")
                        .with_help(format!("give `{}` a value, or make it nullable with `?`", f.name)),
                );
            }
        }
    }

    fn struct_lit(&mut self, e: ExprId, ty: TypeExprId, fields: &[(Ident, ExprId)], span: Span, expected: Option<TypeId>) -> TypeId {
        if let TypeExprKind::Named(path) = &self.ast.ty(ty).kind.clone()
            && let Some((ed, vidx)) = self.resolve_enum_variant_path(path)
        {
            let mut seen: HashSet<String> = HashSet::new();
            for (fname, _) in fields {
                if !seen.insert(fname.name.clone()) {
                    self.err(Diagnostic::error("E0062", format!("field `{}` specified more than once", fname.name), fname.span, "used more than once"));
                }
            }
            if vidx == usize::MAX {
                for (_, v) in fields {
                    self.expr(*v, None);
                }
                return TypePool::ERROR;
            }
            let ed = if self.sema.enums[&ed].generic { self.infer_generic_lit(ed, Some(vidx), fields, span, expected) } else { Some(ed) };
            let Some(ed) = ed else {
                return TypePool::ERROR;
            };
            let einfo = self.sema.enums[&ed].clone();
            let vinfo = &einfo.variants[vidx];
            for (fname, value) in fields {
                match vinfo.fields.iter().find(|f| f.name == fname.name) {
                    Some(f) => {
                        { let want = self.init_ty(f.ty); self.coerce(*value, want); }
                    }
                    None => {
                        self.expr(*value, None);
                        self.err(Diagnostic::error("E0560", format!("variant `{}.{}` has no field named `{}`", einfo.name, vinfo.name, fname.name), fname.span, "unknown field"));
                    }
                }
            }
            self.check_omitted_fields(&format!("{}.{}", einfo.name, vinfo.name), &vinfo.fields, fields, span);
            self.sema.expr_res[e.idx()] = Res::EnumVariant(ed, vidx);
            return self.sema.types.intern(Type::Enum(ed));
        }
        let t = match self.generic_lit_origin(ty) {
            Some(origin) => match self.infer_generic_lit(origin, None, fields, span, expected) {
                Some(d) => self.sema.types.intern(Type::Struct(d)),
                None => return TypePool::ERROR,
            },
            None => self.resolve_type(ty),
        };
        let mut seen: HashSet<String> = HashSet::new();
        for (fname, _) in fields {
            if !seen.insert(fname.name.clone()) {
                self.err(Diagnostic::error("E0062", format!("field `{}` specified more than once", fname.name), fname.span, "used more than once"));
            }
        }
        match self.sema.types.get(t).clone() {
            Type::Struct(d) => {
                let info = self.sema.structs[&d].clone();
                for (fname, value) in fields {
                    match info.fields.iter().find(|f| f.name == fname.name) {
                        Some(f) => {
                            if !f.is_pub && info.module != self.module {
                                self.err(Diagnostic::error("E0451", format!("field `{}` of struct `{}` is private", fname.name, info.name), fname.span, "private field"));
                            }
                            { let want = self.init_ty(f.ty); self.coerce(*value, want); }
                        }
                        None => {
                            self.expr(*value, None);
                            self.err(Diagnostic::error("E0560", format!("struct `{}` has no field named `{}`", info.name, fname.name), fname.span, "unknown field"));
                        }
                    }
                }
                self.check_omitted_fields(&info.name, &info.fields, fields, span);
                t
            }
            Type::CNamed(c) => {
                for (fname, value) in fields {
                    match self.sema.c_field_type(&c, &fname.name) {
                        Some(ft) => {
                            { let want = self.init_ty(ft); self.coerce(*value, want); }
                        }
                        None => {
                            self.expr(*value, None);
                            if self.sema.c_record_known(&c) {
                                self.err(Diagnostic::error("E0560", format!("C struct `{c}` has no field named `{}`", fname.name), fname.span, "unknown field"));
                            }
                        }
                    }
                }
                t
            }
            Type::CppRecord { header, record } => {
                let is_pod = self.sema.cpp_headers[header].records[record].is_pod;
                let qname = self.sema.cpp_headers[header].records[record].qualified_name.clone();
                self.sema.cpp_used_records.insert((header, record));
                if !is_pod {
                    for (_, v) in fields {
                        self.expr(*v, None);
                    }
                    self.err(
                        Diagnostic::error("E0574", format!("cannot construct opaque C++ class `{qname}` with a struct literal"), span, "non-POD C++ class")
                            .with_help(format!("construct it on the heap with `{}.new(...)`", self.sema.cpp_headers[header].records[record].name)),
                    );
                    return TypePool::ERROR;
                }
                for (fname, value) in fields {
                    let mut types = std::mem::take(&mut self.sema.types);
                    let ft = crate::cpp_shim::cpp_field_type(&self.sema.cpp_headers, header, record, &fname.name, &mut types);
                    self.sema.types = types;
                    match ft {
                        Some(ft) => {
                            self.mark_cpp_type_used(ft);
                            let want = self.init_ty(ft);
                            self.coerce(*value, want);
                        }
                        None => {
                            self.expr(*value, None);
                            self.err(Diagnostic::error("E0560", format!("C++ struct `{qname}` has no field named `{}`", fname.name), fname.span, "unknown field"));
                        }
                    }
                }
                t
            }
            Type::Error => {
                for (_, v) in fields {
                    self.expr(*v, None);
                }
                t
            }
            _ => {
                for (_, v) in fields {
                    self.expr(*v, None);
                }
                self.err(Diagnostic::error("E0574", format!("`{}` is not a struct type", self.tn(t)), span, "struct literal of a non-struct type"));
                TypePool::ERROR
            }
        }
    }
}

/// How a method-call receiver is adjusted (&, &mut, * or none) for the method's self kind.
fn recv_adjust(self_kind: Option<SelfKind>, recv_is_ptr: bool) -> RecvAdjust {
    match (self_kind, recv_is_ptr) {
        (Some(SelfKind::Value), true) => RecvAdjust::Deref,
        (Some(SelfKind::Value), false) => RecvAdjust::None,
        (Some(SelfKind::Ptr), false) => RecvAdjust::AddrOf,
        (Some(SelfKind::MutPtr), false) => RecvAdjust::AddrOfMut,
        (_, true) => RecvAdjust::None,
        (None, false) => RecvAdjust::None,
    }
}

fn d_of(t: TypeId, types: &TypePool) -> DeclId {
    match types.get(t) {
        Type::Struct(d) => *d,
        _ => DeclId(u32::MAX),
    }
}
