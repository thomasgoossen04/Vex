//! Interned semantic types stored in a flat `TypePool` and referenced by `TypeId`.

use crate::ast::DeclId;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TypeId(pub u32);

/// Integer widths/signedness with Vex and C names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum IntKind {
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
    Isize,
    Usize,
}

impl IntKind {
    pub fn signed(self) -> bool {
        matches!(self, IntKind::I8 | IntKind::I16 | IntKind::I32 | IntKind::I64 | IntKind::Isize)
    }

    pub fn bits(self) -> u32 {
        match self {
            IntKind::I8 | IntKind::U8 => 8,
            IntKind::I16 | IntKind::U16 => 16,
            IntKind::I32 | IntKind::U32 => 32,
            IntKind::I64 | IntKind::U64 | IntKind::Isize | IntKind::Usize => 64,
        }
    }

    pub fn vex_name(self) -> &'static str {
        match self {
            IntKind::I8 => "i8",
            IntKind::I16 => "i16",
            IntKind::I32 => "int",
            IntKind::I64 => "i64",
            IntKind::U8 => "u8",
            IntKind::U16 => "u16",
            IntKind::U32 => "u32",
            IntKind::U64 => "u64",
            IntKind::Isize => "isize",
            IntKind::Usize => "usize",
        }
    }

    pub fn c_name(self) -> &'static str {
        match self {
            IntKind::I8 => "int8_t",
            IntKind::I16 => "int16_t",
            IntKind::I32 => "int32_t",
            IntKind::I64 => "int64_t",
            IntKind::U8 => "uint8_t",
            IntKind::U16 => "uint16_t",
            IntKind::U32 => "uint32_t",
            IntKind::U64 => "uint64_t",
            IntKind::Isize => "ptrdiff_t",
            IntKind::Usize => "size_t",
        }
    }
}

/// Interned semantic types; M6 adds Param(index) for generic parameters, Iface { decl, mutable, nullable } fat pointers
/// and Fn { params, ret, nullable } function pointers. Generic instances are ordinary Struct/Enum decls.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Type {
    Error,
    Void,
    Bool,
    Int(IntKind),
    F32,
    F64,
    CChar,
    String,
    Null,
    Ptr { pointee: TypeId, mutable: bool, nullable: bool },
    Array { elem: TypeId, len: usize },
    Slice { elem: TypeId, mutable: bool },
    Arena,
    Struct(DeclId),
    Enum(DeclId),
    Distinct(DeclId),
    CNamed(String),
    CppRecord { header: usize, record: usize },
    CppEnum { header: usize, enum_idx: usize },
    CUnknown,
    /// Generic type parameter (index into `Sema::type_params`) inside a generic definition.
    Param(u32),
    /// Interface fat pointer `{ void* instance; const VTable* vtable; }`.
    Iface { decl: DeclId, mutable: bool, nullable: bool },
    /// Function pointer `fn(params) -> ret`; `nullable` for `(fn(..) -> R)?`.
    Fn { params: Vec<TypeId>, ret: TypeId, nullable: bool },
    /// `atomic<T>` (T an integer, `bool` or pointer): C23 `_Atomic(T)`.
    Atomic(TypeId),
    /// `Mutex<T>`: a lock owning a `T` (zero value = unlocked).
    Mutex(TypeId),
    /// `Job<T>`: handle of a `spawn`ed call returning `T` (`Job<void>` for `void`).
    Job(TypeId),
    /// Built-in SIMD vector type (e.g. `f32x4`, `i32x4`, `u8x16`).
    Simd { elem: TypeId, lanes: u8 },
}

/// Interns Types into TypeIds; well-known ids are associated constants.
#[derive(Clone)]
pub struct TypePool {
    pub types: Vec<Type>,
    map: HashMap<Type, TypeId>,
}

impl Default for TypePool {
    fn default() -> Self {
        let mut p = TypePool { types: Vec::new(), map: HashMap::new() };
        for t in [
            Type::Error,
            Type::Void,
            Type::Bool,
            Type::Int(IntKind::I32),
            Type::String,
            Type::Null,
            Type::CUnknown,
            Type::F64,
            Type::Int(IntKind::U8),
            Type::Int(IntKind::Usize),
            Type::Arena,
        ] {
            p.intern(t);
        }
        p
    }
}

impl TypePool {
    pub const ERROR: TypeId = TypeId(0);
    pub const VOID: TypeId = TypeId(1);
    pub const BOOL: TypeId = TypeId(2);
    pub const INT: TypeId = TypeId(3);
    pub const STRING: TypeId = TypeId(4);
    pub const NULL: TypeId = TypeId(5);
    pub const C_UNKNOWN: TypeId = TypeId(6);
    pub const F64: TypeId = TypeId(7);
    pub const U8: TypeId = TypeId(8);
    pub const USIZE: TypeId = TypeId(9);
    pub const ARENA: TypeId = TypeId(10);

    /// Returns the id of a type, adding it if new.
    pub fn intern(&mut self, t: Type) -> TypeId {
        if let Some(id) = self.map.get(&t) {
            return *id;
        }
        let id = TypeId(self.types.len() as u32);
        self.types.push(t.clone());
        self.map.insert(t, id);
        id
    }

    pub fn get(&self, id: TypeId) -> &Type {
        &self.types[id.0 as usize]
    }

    pub fn ptr(&mut self, pointee: TypeId, mutable: bool, nullable: bool) -> TypeId {
        self.intern(Type::Ptr { pointee, mutable, nullable })
    }

    pub fn array(&mut self, elem: TypeId, len: usize) -> TypeId {
        self.intern(Type::Array { elem, len })
    }

    pub fn slice(&mut self, elem: TypeId, mutable: bool) -> TypeId {
        self.intern(Type::Slice { elem, mutable })
    }

    pub fn simd(&mut self, elem: TypeId, lanes: u8) -> TypeId {
        self.intern(Type::Simd { elem, lanes })
    }

    pub fn is_simd(&self, id: TypeId) -> bool {
        matches!(self.get(id), Type::Simd { .. })
    }

    pub fn simd_parts(&self, id: TypeId) -> Option<(TypeId, u8)> {
        match self.get(id) {
            Type::Simd { elem, lanes } => Some((*elem, *lanes)),
            _ => None,
        }
    }

    pub fn simd_elem_bytes(&self, elem: TypeId) -> usize {
        match self.get(elem) {
            Type::Int(IntKind::I8 | IntKind::U8) => 1,
            Type::Int(IntKind::I16 | IntKind::U16) => 2,
            Type::Int(IntKind::I32 | IntKind::U32) | Type::F32 => 4,
            Type::Int(IntKind::I64 | IntKind::U64) | Type::F64 => 8,
            _ => 4,
        }
    }

    /// Matching signed integer mask vector type of the same lane count and element width.
    pub fn simd_mask_type(&mut self, id: TypeId) -> Option<TypeId> {
        let (elem, lanes) = self.simd_parts(id)?;
        let mask_elem = match self.simd_elem_bytes(elem) {
            1 => self.intern(Type::Int(IntKind::I8)),
            2 => self.intern(Type::Int(IntKind::I16)),
            4 => self.intern(Type::Int(IntKind::I32)),
            8 => self.intern(Type::Int(IntKind::I64)),
            _ => return None,
        };
        Some(self.simd(mask_elem, lanes))
    }

    pub fn simd_vex_name(&self, elem: TypeId, lanes: u8) -> String {
        let en = match self.get(elem) {
            Type::F32 => "f32",
            Type::F64 => "f64",
            Type::Int(IntKind::I8) => "i8",
            Type::Int(IntKind::I16) => "i16",
            Type::Int(IntKind::I32) => "i32",
            Type::Int(IntKind::I64) => "i64",
            Type::Int(IntKind::U8) => "u8",
            Type::Int(IntKind::U16) => "u16",
            Type::Int(IntKind::U32) => "u32",
            Type::Int(IntKind::U64) => "u64",
            _ => "f32",
        };
        format!("{en}x{lanes}")
    }

    pub fn simd_from_name(&mut self, name: &str) -> Option<TypeId> {
        let (elem, lanes) = match name {
            "f32x2" => (Type::F32, 2),
            "f32x4" => (Type::F32, 4),
            "f32x8" => (Type::F32, 8),
            "f64x2" => (Type::F64, 2),
            "f64x4" => (Type::F64, 4),
            "i8x16" => (Type::Int(IntKind::I8), 16),
            "i16x8" => (Type::Int(IntKind::I16), 8),
            "i32x2" => (Type::Int(IntKind::I32), 2),
            "i32x4" => (Type::Int(IntKind::I32), 4),
            "i32x8" => (Type::Int(IntKind::I32), 8),
            "i64x2" => (Type::Int(IntKind::I64), 2),
            "i64x4" => (Type::Int(IntKind::I64), 4),
            "u8x16" => (Type::Int(IntKind::U8), 16),
            "u16x8" => (Type::Int(IntKind::U16), 8),
            "u32x2" => (Type::Int(IntKind::U32), 2),
            "u32x4" => (Type::Int(IntKind::U32), 4),
            "u32x8" => (Type::Int(IntKind::U32), 8),
            "u64x2" => (Type::Int(IntKind::U64), 2),
            "u64x4" => (Type::Int(IntKind::U64), 4),
            _ => return None,
        };
        let elem_id = self.intern(elem);
        Some(self.simd(elem_id, lanes))
    }

    pub fn is_numeric(&self, id: TypeId) -> bool {
        matches!(self.get(id), Type::Int(_) | Type::F32 | Type::F64 | Type::CChar)
    }

    pub fn is_integer(&self, id: TypeId) -> bool {
        matches!(self.get(id), Type::Int(_) | Type::CChar)
    }

    pub fn is_float(&self, id: TypeId) -> bool {
        matches!(self.get(id), Type::F32 | Type::F64)
    }

    pub fn is_ptr(&self, id: TypeId) -> bool {
        matches!(self.get(id), Type::Ptr { .. })
    }

    pub fn is_lenient(&self, id: TypeId) -> bool {
        matches!(self.get(id), Type::Error | Type::CUnknown)
    }

    pub fn pointee(&self, id: TypeId) -> Option<(TypeId, bool, bool)> {
        match self.get(id) {
            Type::Ptr { pointee, mutable, nullable } => Some((*pointee, *mutable, *nullable)),
            _ => None,
        }
    }

    pub fn is_nullable(&self, id: TypeId) -> bool {
        matches!(self.get(id), Type::Ptr { nullable: true, .. } | Type::Iface { nullable: true, .. } | Type::Fn { nullable: true, .. })
    }

    /// The non-null version of a nullable pointer, interface or function pointer type.
    pub fn non_null(&mut self, id: TypeId) -> Option<TypeId> {
        match self.get(id).clone() {
            Type::Ptr { pointee, mutable, nullable: true } => Some(self.ptr(pointee, mutable, false)),
            Type::Iface { decl, mutable, nullable: true } => Some(self.intern(Type::Iface { decl, mutable, nullable: false })),
            Type::Fn { params, ret, nullable: true } => Some(self.intern(Type::Fn { params, ret, nullable: false })),
            _ => None,
        }
    }

    /// True if the type mentions a generic type parameter anywhere (directly or in an argument list).
    pub fn has_param(&self, id: TypeId, inst_args: &dyn Fn(DeclId) -> Option<Vec<TypeId>>) -> bool {
        match self.get(id) {
            Type::Param(_) => true,
            Type::Ptr { pointee: t, .. }
            | Type::Array { elem: t, .. }
            | Type::Slice { elem: t, .. }
            | Type::Atomic(t)
            | Type::Mutex(t)
            | Type::Job(t) => self.has_param(*t, inst_args),
            Type::Fn { params, ret, .. } => params.iter().any(|p| self.has_param(*p, inst_args)) || self.has_param(*ret, inst_args),
            Type::Struct(d) | Type::Enum(d) => inst_args(*d).is_some_and(|args| args.iter().any(|a| self.has_param(*a, inst_args))),
            _ => false,
        }
    }

    pub fn display(&self, id: TypeId, struct_name: &dyn Fn(DeclId) -> String, param_name: &dyn Fn(u32) -> String) -> String {
        let display = |t: TypeId| self.display(t, struct_name, param_name);
        match self.get(id) {
            Type::Error => "{error}".into(),
            Type::Void => "void".into(),
            Type::Bool => "bool".into(),
            Type::Int(k) => k.vex_name().into(),
            Type::F32 => "f32".into(),
            Type::F64 => "f64".into(),
            Type::CChar => "char".into(),
            Type::String => "string".into(),
            Type::Null => "null".into(),
            Type::Ptr { pointee, mutable, nullable } => {
                let inner = display(*pointee);
                let m = if *mutable { "mut " } else { "" };
                if *nullable { format!("{m}{inner}?") } else { format!("{m}{inner}*") }
            }
            Type::Array { elem, len } => format!("{}[{len}]", display(*elem)),
            Type::Slice { elem, mutable } => {
                let m = if *mutable { "mut " } else { "" };
                format!("{m}{}[]", display(*elem))
            }
            Type::Arena => "Arena".into(),
            Type::Atomic(elem) => format!("atomic<{}>", display(*elem)),
            Type::Mutex(elem) => format!("Mutex<{}>", display(*elem)),
            Type::Job(elem) => format!("Job<{}>", display(*elem)),
            Type::Simd { elem, lanes } => self.simd_vex_name(*elem, *lanes),
            Type::Struct(d) | Type::Enum(d) | Type::Distinct(d) => struct_name(*d),
            Type::CNamed(n) => n.clone(),
            Type::CppRecord { header, record } => format!("cpp#{header}.{record}"),
            Type::CppEnum { header, enum_idx } => format!("cpp_enum#{header}.{enum_idx}"),
            Type::CUnknown => "{C value}".into(),
            Type::Param(i) => param_name(*i),
            Type::Iface { decl, mutable, nullable } => {
                let m = if *mutable { "mut " } else { "" };
                let q = if *nullable { "?" } else { "" };
                format!("{m}{}{q}", struct_name(*decl))
            }
            Type::Fn { params, ret, nullable } => {
                let ps: Vec<String> = params.iter().map(|p| display(*p)).collect();
                let f = format!("fn({}) -> {}", ps.join(", "), display(*ret));
                if *nullable { format!("({f})?") } else { f }
            }
        }
    }
}
