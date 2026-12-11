//! Emits readable C23 source from the typed AST, lowering `defer`, method sugar, slices and nullability.

use crate::ast::*;
use crate::binder::{AttrTargetKind, BoundPat, BuiltinCall, Coercion, EmbedUse, FuncId, RecvAdjust, Reflect, Res, Sema, SelfKind};
use crate::embed::EmbedPaths;
use crate::types::{IntKind, Type, TypeId, TypePool};
use crate::span::{FileId, SourceMap, Span};
use std::collections::{HashMap, HashSet};
use std::fmt::Write;

mod concurrency;
mod errors;
mod schema;
mod simd;

/// C runtime prelude emitted into every program: vx_string, VX_STR, vx_panic, vx_string_at.
const PRELUDE: &str = r#"typedef struct vx_string {
    const uint8_t* ptr;
    size_t len;
} vx_string;

#define VX_STR(s) ((vx_string){ (const uint8_t*)(s), sizeof(s) - 1 })

[[noreturn, maybe_unused]] static inline void vx_panic(const char* msg) {
    fputs("vex panic: ", stderr);
    fputs(msg, stderr);
    fputc('\n', stderr);
    fflush(stderr);
    abort();
}

[[maybe_unused]] static inline uint8_t vx_string_at(vx_string s, size_t i) {
    if (i >= s.len) vx_panic("string index out of bounds");
    return s.ptr[i];
}

[[maybe_unused]] static inline bool vx_string_eq(vx_string a, vx_string b) {
    return a.len == b.len && (a.len == 0 || memcmp(a.ptr, b.ptr, a.len) == 0);
}

[[maybe_unused]] static inline size_t vx_bounds_check(size_t i, size_t len, const char* what) {
    if (i >= len) vx_panic(what);
    return i;
}

[[maybe_unused]] static inline void vx_slice_check(size_t lo, size_t hi, size_t len) {
    if (lo > hi || hi > len) vx_panic("slice range out of bounds");
}

#define VX_DIV_SET(T, N) \
    [[maybe_unused]] static inline T vx_div_set_##N(T* p, T b) { return *p = vx_div_##N(*p, b); } \
    [[maybe_unused]] static inline T vx_rem_set_##N(T* p, T b) { return *p = vx_rem_##N(*p, b); }
#define VX_SDIV(T, N, MIN) \
    [[maybe_unused]] static inline T vx_div_##N(T a, T b) { \
        if (b == 0) vx_panic("integer division by zero"); \
        if (b == -1 && a == MIN) vx_panic("integer division overflow"); \
        return a / b; \
    } \
    [[maybe_unused]] static inline T vx_rem_##N(T a, T b) { \
        if (b == 0) vx_panic("integer division by zero"); \
        return b == -1 ? 0 : a % b; \
    } \
    VX_DIV_SET(T, N)
#define VX_UDIV(T, N) \
    [[maybe_unused]] static inline T vx_div_##N(T a, T b) { \
        if (b == 0) vx_panic("integer division by zero"); \
        return a / b; \
    } \
    [[maybe_unused]] static inline T vx_rem_##N(T a, T b) { \
        if (b == 0) vx_panic("integer division by zero"); \
        return a % b; \
    } \
    VX_DIV_SET(T, N)
VX_SDIV(int8_t, i8, INT8_MIN)
VX_SDIV(int16_t, i16, INT16_MIN)
VX_SDIV(int32_t, i32, INT32_MIN)
VX_SDIV(int64_t, i64, INT64_MIN)
VX_SDIV(ptrdiff_t, isize, PTRDIFF_MIN)
VX_UDIV(uint8_t, u8)
VX_UDIV(uint16_t, u16)
VX_UDIV(uint32_t, u32)
VX_UDIV(uint64_t, u64)
VX_UDIV(size_t, usize)
#undef VX_DIV_SET
#undef VX_SDIV
#undef VX_UDIV

/* float -> integer casts saturate (NaN -> 0) instead of being undefined out of range. */
#define VX_F2I(T, N, LO, HI) \
    [[maybe_unused]] static inline T vx_f2i_##N(double x) { \
        return x != x ? (T)0 : x <= (double)(LO) ? (T)(LO) : x >= (double)(HI) ? (T)(HI) : (T)x; \
    }
VX_F2I(int8_t, i8, INT8_MIN, INT8_MAX)
VX_F2I(int16_t, i16, INT16_MIN, INT16_MAX)
VX_F2I(int32_t, i32, INT32_MIN, INT32_MAX)
VX_F2I(int64_t, i64, INT64_MIN, INT64_MAX)
VX_F2I(ptrdiff_t, isize, PTRDIFF_MIN, PTRDIFF_MAX)
VX_F2I(uint8_t, u8, 0, UINT8_MAX)
VX_F2I(uint16_t, u16, 0, UINT16_MAX)
VX_F2I(uint32_t, u32, 0, UINT32_MAX)
VX_F2I(uint64_t, u64, 0, UINT64_MAX)
VX_F2I(size_t, usize, 0, SIZE_MAX)
#undef VX_F2I

typedef struct vx_arena {
    uint8_t* buf;
    size_t cap;
    size_t len;
} vx_arena;

[[maybe_unused]] static inline vx_arena vx_arena_create(size_t cap) {
    uint8_t* buf = cap > 0 ? (uint8_t*)calloc(1, cap) : nullptr;
    if (cap > 0 && buf == nullptr) vx_panic("Arena.create: out of memory");
    return (vx_arena){ .buf = buf, .cap = cap, .len = 0 };
}

[[maybe_unused]] static inline void* vx_arena_alloc(vx_arena* a, size_t size, size_t align) {
    size_t mask = align > 0 ? align - 1 : 0;
    size_t aligned = (a->len + mask) & ~mask;
    if (aligned + size > a->cap) vx_panic("Arena.alloc: capacity exceeded");
    void* ptr = a->buf + aligned;
    if (size > 0) memset(ptr, 0, size);
    a->len = aligned + size;
    return ptr;
}

[[maybe_unused]] static inline void vx_arena_reset(vx_arena* a) {
    a->len = 0;
}

[[maybe_unused]] static inline void vx_arena_destroy(vx_arena* a) {
    free(a->buf);
    a->buf = nullptr;
    a->cap = 0;
    a->len = 0;
}

[[maybe_unused]] static inline vx_string vx_string_format(vx_arena* a, const char* fmt, ...) {
    va_list args;
    va_start(args, fmt);
    va_list copy;
    va_copy(copy, args);
    int n = vsnprintf(nullptr, 0, fmt, copy);
    va_end(copy);
    if (n < 0) {
        va_end(args);
        vx_panic("string.format: formatting failed");
    }
    uint8_t* buf = (uint8_t*)vx_arena_alloc(a, (size_t)n + 1, 1);
    vsnprintf((char*)buf, (size_t)n + 1, fmt, args);
    va_end(args);
    return (vx_string){ .ptr = buf, .len = (size_t)n };
}
"#;

const C_KEYWORDS: &[&str] = &[
    "auto", "break", "case", "char", "const", "continue", "default", "do", "double", "else", "enum", "extern", "float", "for", "goto", "if", "inline", "int",
    "long", "register", "restrict", "return", "short", "signed", "sizeof", "static", "struct", "switch", "typedef", "union", "unsigned", "void", "volatile",
    "while", "alignas", "alignof", "bool", "constexpr", "false", "nullptr", "static_assert", "thread_local", "true", "typeof", "typeof_unqual", "main",
];

/// Emits the complete program as a single C23 translation unit.
pub fn emit(ast: &AstPool, sema: &Sema, sources: &SourceMap, source_name: &str, test_mode: bool, release: bool, embed_paths: &EmbedPaths) -> String {
    let mut e = Emitter::new(ast, sema, sources, test_mode, release, embed_paths);
    e.reach = crate::reach::compute(ast, sema, test_mode);
    e.program(source_name);
    e.out
}

/// The program as several C files for incremental builds: one shared header (types, prototypes and `extern`
/// declarations of everything shared) and one translation unit per Vex module, plus `data` for embedded files
/// and reflection tables. Units are `(name, code)`; `name` is the module's C prefix (or `vx_data`).
pub struct SplitC {
    pub header: String,
    pub units: Vec<(String, String)>,
}

/// Emits the program split per module (see `SplitC`); `header_name` is how the units `#include` the header.
/// Private functions and globals stay `static` unless another unit refers to them. Release builds are tree
/// shaken like unity builds; debug builds are not (reachability changes would rewrite the shared header and
/// recompile every unit).
pub fn emit_split(ast: &AstPool, sema: &Sema, sources: &SourceMap, source_name: &str, release: bool, embed_paths: &EmbedPaths, header_name: &str) -> SplitC {
    let mut e = Emitter::new(ast, sema, sources, false, release, embed_paths);
    e.split = true;
    if release {
        e.reach = crate::reach::compute(ast, sema, false);
    }
    e.compute_external();
    e.split_program(source_name, header_name)
}

#[derive(Clone)]
enum DeferItem {
    Stmt(StmtId),
    /// `errdefer stmt;`: runs only when leaving the enclosing function with a failure.
    ErrStmt(StmtId),
    /// Restore emitted by `with <place> <op>= <value>;`: `<place> = <old>;`.
    Restore { place: String, old: String },
}

enum DeferMode {
    Normal,
    Error,
    Dynamic(String),
}

struct DeferScope {
    items: Vec<DeferItem>,
    is_loop: bool,
    continue_label: Option<String>,
    /// Raw C run first when the scope is left (`vx_group_wait(..)` of a `scope` block).
    raw_exit: Option<String>,
}

struct Emitter<'a> {
    ast: &'a AstPool,
    sema: &'a Sema,
    sources: &'a SourceMap,
    embed_paths: &'a EmbedPaths,
    out: String,
    indent: usize,
    defers: Vec<DeferScope>,
    ret: TypeId,
    void_main: bool,
    const_ctx: bool,
    test_mode: bool,
    release: bool,
    in_test: bool,
    tmp_id: u32,
    /// Emitting one translation unit per module (`emit_split`).
    split: bool,
    /// Split mode: private functions / globals referenced from another unit (given external linkage).
    external_funcs: HashSet<FuncId>,
    external_globals: HashSet<usize>,
    /// Lifted `parallel for` bodies and `spawn` helpers of the function being emitted (placed before it).
    lifted: String,
    /// Captured outer locals inside a lifted `parallel for` body: local → C expression.
    local_override: HashMap<crate::binder::LocalId, String>,
    /// `vx_group` variables of the enclosing `scope` blocks.
    scope_groups: Vec<String>,
    /// Tree shaking (unity builds of programs): only reachable functions, globals and interface glue are
    /// emitted. `None` keeps everything (split builds, libraries).
    reach: Option<crate::reach::Reach>,
}

fn local_name(name: &str) -> String {
    if C_KEYWORDS.contains(&name) || name.starts_with("vx_") || name.starts_with("_vx") { format!("{name}_") } else { name.to_string() }
}

fn c_string(bytes: &[u8]) -> String {
    let mut s = String::from("\"");
    for &b in bytes {
        match b {
            b'"' => s.push_str("\\\""),
            b'\\' => s.push_str("\\\\"),
            b'\n' => s.push_str("\\n"),
            b'\t' => s.push_str("\\t"),
            b'\r' => s.push_str("\\r"),
            0x20..=0x7e => s.push(b as char),
            _ => {
                let _ = write!(s, "\\{b:03o}");
            }
        }
    }
    s.push('"');
    s
}

fn c_char(b: u8) -> String {
    match b {
        b'\'' => "'\\''".into(),
        b'\\' => "'\\\\'".into(),
        b'\n' => "'\\n'".into(),
        b'\t' => "'\\t'".into(),
        b'\r' => "'\\r'".into(),
        0x20..=0x7e => format!("'{}'", b as char),
        _ => format!("'\\{b:03o}'"),
    }
}

impl<'a> Emitter<'a> {
    fn new(ast: &'a AstPool, sema: &'a Sema, sources: &'a SourceMap, test_mode: bool, release: bool, embed_paths: &'a EmbedPaths) -> Emitter<'a> {
        Emitter {
            ast,
            sema,
            sources,
            embed_paths,
            out: String::new(),
            indent: 0,
            defers: Vec::new(),
            ret: TypePool::VOID,
            void_main: false,
            const_ctx: false,
            test_mode,
            release,
            in_test: false,
            tmp_id: 0,
            split: false,
            external_funcs: HashSet::new(),
            external_globals: HashSet::new(),
            lifted: String::new(),
            local_override: HashMap::new(),
            scope_groups: Vec::new(),
            reach: None,
        }
    }

    fn span_loc(&self, span: Span) -> String {
        let sf = self.sources.get(span.file_id);
        let (line, col) = sf.offset_to_line_col_utf16(span.start);
        format!("{}:{}:{}", sf.name, line + 1, col + 1)
    }

    fn span_text(&self, span: Span) -> String {
        let sf = self.sources.get(span.file_id);
        sf.text
            .get(span.range())
            .unwrap_or("")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// The module whose translation unit holds function `f` (generic instances live with their generic).
    fn func_home(&self, f: FuncId) -> ModuleId {
        self.sema.func(f).module.unwrap_or(ModuleId(0))
    }

    /// Split mode: finds private functions and globals named from another module's unit (generic instance
    /// bodies resolving bound methods, reflection tables, interface glue) so they get external linkage.
    fn compute_external(&mut self) {
        let mut file_module: HashMap<FileId, ModuleId> = HashMap::new();
        for (i, m) in self.ast.modules.iter().enumerate() {
            if let Some(id) = m.path.first() {
                file_module.insert(id.span.file_id, ModuleId(i as u32));
            }
        }
        let user_fn = |sema: &Sema, f: FuncId| sema.func(f).decl.is_some() && !sema.func(f).generic && !sema.func(f).is_pub;
        let mut ext_f = HashSet::new();
        let mut ext_g = HashSet::new();
        let refer = |e: ExprId, res: Res, ext_f: &mut HashSet<FuncId>, ext_g: &mut HashSet<usize>| {
            let Some(&home) = file_module.get(&self.ast.expr(e).span.file_id) else { return };
            match res {
                Res::Func(f) if user_fn(self.sema, f) && self.func_home(f) != home => {
                    ext_f.insert(f);
                }
                Res::Global(g) if !self.sema.globals[g.0 as usize].is_pub && self.sema.globals[g.0 as usize].module != home => {
                    ext_g.insert(g.0 as usize);
                }
                _ => {}
            }
        };
        for (i, res) in self.sema.expr_res.iter().enumerate() {
            if matches!(res, Res::Func(_) | Res::Global(_)) {
                refer(ExprId(i as u32), res.clone(), &mut ext_f, &mut ext_g);
            }
        }
        for (e, mc) in &self.sema.method_calls {
            refer(*e, Res::Func(mc.func), &mut ext_f, &mut ext_g);
        }
        // Context field initializers are emitted in the data unit.
        for f in &self.sema.ctx_fields {
            let Some((d, fi)) = f.decl else { continue };
            let DeclKind::Context { fields, .. } = &self.ast.decl(d).kind else { continue };
            let Some(init) = fields[fi].init else { continue };
            let mut stack = vec![init];
            while let Some(x) = stack.pop() {
                match &self.ast.expr(x).kind {
                    ExprKind::AddrOf { operand, .. } => stack.push(*operand),
                    ExprKind::StructLit { fields, .. } => stack.extend(fields.iter().map(|(_, v)| *v)),
                    ExprKind::Cast { expr, .. } => stack.push(*expr),
                    _ => {}
                }
                if let Res::Global(g) = self.sema.expr_res[x.idx()]
                    && !self.sema.globals[g.0 as usize].is_pub
                {
                    ext_g.insert(g.0 as usize);
                }
            }
        }
        // Reflection tables live in the data unit.
        for (a, items) in &self.sema.collected {
            if !matches!(self.sema.attributes.get(a).map(|i| i.target), Some(AttrTargetKind::Fn(_))) {
                continue;
            }
            for (item, _) in items {
                if let Some(&f) = self.sema.decl_func.get(item)
                    && user_fn(self.sema, f)
                {
                    ext_f.insert(f);
                }
            }
        }
        // Interface thunks live with their struct.
        for (sd, imps) in &self.sema.impls {
            let home = self.sema.structs[sd].module;
            for imp in imps {
                for &f in &imp.methods {
                    if user_fn(self.sema, f) && self.func_home(f) != home {
                        ext_f.insert(f);
                    }
                }
            }
        }
        self.external_funcs = ext_f;
        self.external_globals = ext_g;
    }


    fn line(&mut self, s: &str) {
        for _ in 0..self.indent {
            self.out.push_str("    ");
        }
        self.out.push_str(s);
        self.out.push('\n');
    }

    fn c_type(&self, t: TypeId) -> String {
        let types = &self.sema.types;
        match types.get(t) {
            Type::Void => "void".into(),
            Type::Bool => "bool".into(),
            Type::Int(k) => k.c_name().into(),
            Type::F32 => "float".into(),
            Type::F64 => "double".into(),
            Type::CChar => "char".into(),
            Type::String => "vx_string".into(),
            Type::Null | Type::Error | Type::CUnknown => "void*".into(),
            Type::Ptr { pointee, mutable, .. } => {
                let inner = self.c_type(*pointee);
                if self.is_ptr_like(*pointee) {
                    if *mutable { format!("{inner}*") } else { format!("{inner} const*") }
                } else if *mutable {
                    format!("{inner}*")
                } else {
                    format!("const {inner}*")
                }
            }
            Type::Array { .. } => self.c_type_ident(t),
            Type::Slice { .. } => self.c_type_ident(t),
            Type::Arena => "vx_arena".into(),
            Type::Struct(d) => self.sema.structs[d].c_name.clone(),
            Type::Enum(d) => self.sema.enums[d].c_name.clone(),
            Type::Distinct(d) => self.sema.distincts[d].c_name.clone(),
            Type::CNamed(n) => n.clone(),
            Type::CppRecord { header, record } => crate::cpp_shim::cpp_record_c_name(*header, *record),
            Type::CppEnum { header, enum_idx } => crate::cpp_shim::int_c_name(self.sema.cpp_headers[*header].enums[*enum_idx].underlying).into(),
            Type::Iface { decl, .. } => self.sema.ifaces[decl].c_name.clone(),
            Type::Fn { .. } => self.fn_typedef(t),
            Type::Param(_) => "void".into(),
            Type::Atomic(e) => format!("_Atomic({})", self.c_type(*e)),
            Type::Mutex(_) => self.c_type_ident(t),
            Type::Job(_) => "vx_job*".into(),
            Type::Simd { elem, lanes } => format!("vx_{}", types.simd_vex_name(*elem, *lanes)),
        }
    }

    /// Zero initializer: `{}`, except for atomic scalars, which C does not let you brace-initialize.
    fn zero_init(&self, t: TypeId) -> String {
        match self.sema.types.get(t) {
            Type::Atomic(e) if self.sema.types.is_ptr(*e) => "nullptr".into(),
            Type::Atomic(e) if *e == TypePool::BOOL => "false".into(),
            Type::Atomic(_) => "0".into(),
            _ => "{}".into(),
        }
    }

    /// Pointer types and `Job<T>` handles (a `vx_job*`): bindings get east-const `T* const`.
    fn is_ptr_like(&self, t: TypeId) -> bool {
        matches!(self.sema.types.get(t), Type::Ptr { .. } | Type::Job(_))
    }

    /// Function pointer types share one typedef per signature (nullable or not): `vx_fn_<id>`.
    fn fn_canon(&self, t: TypeId) -> TypeId {
        let Type::Fn { params, ret, .. } = self.sema.types.get(t) else { return t };
        let want = Type::Fn { params: params.clone(), ret: *ret, nullable: false };
        self.sema.types.types.iter().position(|x| *x == want).map(|i| TypeId(i as u32)).unwrap_or(t)
    }

    fn fn_typedef(&self, t: TypeId) -> String {
        format!("vx_fn_{}", self.fn_canon(t).0)
    }

    /// True when every `vx_fn_<id>` typedef directly referenced by `t` has been emitted.
    fn fn_dep_ready(&self, t: TypeId, emitted: &HashSet<TypeId>) -> bool {
        match self.sema.types.get(t) {
            Type::Fn { .. } => emitted.contains(&self.fn_canon(t)),
            Type::Ptr { pointee, .. } => self.fn_dep_ready(*pointee, emitted),
            _ => true,
        }
    }

    fn c_type_ident(&self, t: TypeId) -> String {
        match self.sema.types.get(t) {
            Type::Void => "void".into(),
            Type::Bool => "bool".into(),
            Type::Int(k) => k.c_name().into(),
            Type::F32 => "float".into(),
            Type::F64 => "double".into(),
            Type::CChar => "char".into(),
            Type::String => "vx_string".into(),
            Type::Ptr { pointee, mutable, .. } => {
                let m = if *mutable { "mptr" } else { "ptr" };
                format!("vx_{m}_{}", self.c_type_ident(*pointee))
            }
            Type::Array { elem, len } => format!("vx_arr_{len}_{}", self.c_type_ident(*elem)),
            Type::Slice { elem, mutable } => {
                let prefix = if *mutable { "vx_mslice_" } else { "vx_slice_" };
                format!("{prefix}{}", self.c_type_ident(*elem))
            }
            Type::Arena => "vx_arena".into(),
            Type::Struct(d) => self.sema.structs[d].c_name.clone(),
            Type::Enum(d) => self.sema.enums[d].c_name.clone(),
            Type::Distinct(d) => self.sema.distincts[d].c_name.clone(),
            Type::CNamed(n) => n.replace(' ', "_"),
            Type::CppRecord { header, record } => crate::cpp_shim::cpp_record_c_name(*header, *record),
            Type::CppEnum { header, enum_idx } => crate::cpp_shim::int_c_name(self.sema.cpp_headers[*header].enums[*enum_idx].underlying).into(),
            Type::Null | Type::Error | Type::CUnknown => "voidp".into(),
            Type::Iface { decl, .. } => self.sema.ifaces[decl].c_name.clone(),
            Type::Fn { .. } => self.fn_typedef(t),
            Type::Param(_) => "void".into(),
            Type::Atomic(e) => format!("vx_atomic_{}", self.c_type_ident(*e)),
            Type::Mutex(e) => format!("vx_mutex_{}", self.c_type_ident(*e)),
            Type::Job(_) => "vx_job".into(),
            Type::Simd { elem, lanes } => format!("vx_{}", self.sema.types.simd_vex_name(*elem, *lanes)),
        }
    }

    fn fresh_tmp(&mut self, prefix: &str) -> String {
        let id = self.tmp_id;
        self.tmp_id += 1;
        format!("_vx_{prefix}_{id}")
    }

    fn decl(&self, t: TypeId, mutable: bool, name: &str) -> String {
        if self.sema.types.is_lenient(t) {
            return if mutable { format!("auto {name}") } else { format!("const auto {name}") };
        }
        let ct = self.c_type(t);
        if mutable {
            format!("{ct} {name}")
        } else if self.is_ptr_like(t) {
            format!("{ct} const {name}")
        } else {
            format!("const {ct} {name}")
        }
    }

    fn program(&mut self, source_name: &str) {
        self.prologue(source_name);
        let ifaces = self.emit_types();
        self.emit_context_types();
        self.emit_embeds();
        self.emit_globals(None);
        let funcs = self.emitted_funcs();
        let protos: Vec<String> = funcs.iter().filter(|f| !self.sema.func(**f).is_main).map(|f| self.signature(*f) + ";").collect();
        if !protos.is_empty() {
            self.out.push('\n');
            for p in protos {
                self.out.push_str(&p);
                self.out.push('\n');
            }
        }
        self.emit_iface_dispatchers(&ifaces);
        self.emit_impl_glue(None);
        self.emit_reflection();
        self.emit_kind_c_snippets();
        let defs = self.runtime_state_defs("static ");
        self.out.push_str(&defs);
        self.out.push_str("[[maybe_unused]] int vx_argc = 0;\n[[maybe_unused]] char** vx_argv = nullptr;\n");
        let rt = self.runtime_functions();
        self.out.push_str(&rt);
        for f in funcs {
            self.function(f);
        }
        if self.test_mode {
            self.emit_tests();
        }
    }

    /// Functions with a body to emit (not generic definitions, not `main` in test mode).
    fn emitted_funcs(&self) -> Vec<FuncId> {
        (0..self.sema.funcs.len() as u32)
            .map(FuncId)
            .filter(|f| self.sema.func(*f).decl.is_some() && !self.sema.func(*f).generic && !(self.test_mode && self.sema.func(*f).is_main))
            .filter(|f| self.sema.func(*f).module.is_none_or(|m| !self.sema.replaced_modules.contains(&m)))
            .filter(|f| self.reach.as_ref().is_none_or(|r| r.func(*f)))
            .collect()
    }

    fn emit_kind_c_snippets(&mut self) {
        if self.sema.kind_c_snippets.is_empty() {
            return;
        }
        self.out.push('\n');
        for snippet in &self.sema.kind_c_snippets {
            self.out.push_str(snippet);
            if !snippet.ends_with('\n') {
                self.out.push('\n');
            }
        }
    }

    /// Whether `f` is shared through the split header (public, or referenced from another unit).
    fn func_is_shared(&self, f: FuncId) -> bool {
        let info = self.sema.func(f);
        !info.is_main && (info.is_pub || self.external_funcs.contains(&f))
    }

    fn global_is_shared(&self, gi: usize) -> bool {
        self.sema.globals[gi].is_pub || self.external_globals.contains(&gi)
    }

    fn split_program(&mut self, source_name: &str, header_name: &str) -> SplitC {
        let guard: String = header_name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_uppercase() } else { '_' }).collect();
        // `VX_PROGRAM_` keeps the guard apart from std's C shims (`vx_gc.h` is `VX_GC_RUNTIME_H`, `vx_sys.h` `VX_SYS_H`).
        let _ = writeln!(self.out, "#ifndef VX_PROGRAM_{guard}\n#define VX_PROGRAM_{guard}");
        self.prologue(source_name);
        let ifaces = self.emit_types();
        self.emit_context_types();
        let externs = self.runtime_state_externs();
        self.out.push_str(&externs);
        self.out.push_str("extern int vx_argc;\nextern char** vx_argv;\n");
        let rt = self.runtime_functions();
        self.out.push_str(&rt);
        self.emit_iface_dispatchers(&ifaces);
        // `extern` declarations of everything the units share.
        let mut decls = Vec::new();
        let mut impls: Vec<(DeclId, DeclId)> = self.sema.impls.iter().flat_map(|(sd, v)| v.iter().map(|i| (*sd, i.iface))).collect();
        impls.sort();
        for (sd, iface) in impls {
            let (sc, ic) = (&self.sema.structs[&sd].c_name, &self.sema.ifaces[&iface].c_name);
            decls.push(format!("extern const {ic}_VTable {sc}__{ic}__vtable;"));
        }
        for (i, _) in self.sema.embeds.files.iter().enumerate() {
            decls.push(format!("extern const uint8_t vx_embed_{i}[];"));
        }
        if let Some(ed) = self.sema.embed_file_decl {
            let ec = &self.sema.structs[&ed].c_name;
            for (i, entries) in self.sema.embeds.dirs.iter().enumerate() {
                if !entries.is_empty() {
                    decls.push(format!("extern const {ec} vx_embed_dir_{i}[{}];", entries.len()));
                }
            }
        }
        for (ec, name, n, _) in self.reflection_tables() {
            decls.push(format!("extern const {ec} {name}[{n}];"));
        }
        for gi in 0..self.sema.globals.len() {
            if self.global_is_shared(gi) {
                let g = &self.sema.globals[gi];
                decls.push(format!("extern {};", self.decl(g.ty, g.mutable, &g.c_name)));
            }
        }
        let funcs = self.emitted_funcs();
        for &f in &funcs {
            if self.func_is_shared(f) {
                decls.push(self.signature(f) + ";");
            }
        }
        if !decls.is_empty() {
            self.out.push('\n');
            for d in decls {
                self.out.push_str(&d);
                self.out.push('\n');
            }
        }
        self.out.push_str("\n#endif\n");
        let header = std::mem::take(&mut self.out);

        let mut units = Vec::new();
        for mi in 0..self.ast.modules.len() {
            let m = ModuleId(mi as u32);
            let mine: Vec<FuncId> = funcs.iter().copied().filter(|f| self.func_home(*f) == m).collect();
            let has_globals = self.sema.globals.iter().any(|g| g.module == m);
            let has_impls = self.sema.impls.keys().any(|sd| self.sema.structs[sd].module == m);
            if mine.is_empty() && !has_globals && !has_impls {
                continue;
            }
            let _ = writeln!(self.out, "// Generated by the Vex compiler from {source_name}. Do not edit.\n#include \"{header_name}\"");
            if mine.iter().any(|f| self.sema.func(*f).is_main) {
                self.out.push_str("\nint vx_argc = 0;\nchar** vx_argv = nullptr;\n");
            }
            self.emit_globals(Some(m));
            let protos: Vec<String> = mine.iter().filter(|f| !self.func_is_shared(**f) && !self.sema.func(**f).is_main).map(|f| self.signature(*f) + ";").collect();
            if !protos.is_empty() {
                self.out.push('\n');
                for p in protos {
                    self.out.push_str(&p);
                    self.out.push('\n');
                }
            }
            self.emit_impl_glue(Some(m));
            for f in mine {
                self.function(f);
            }
            units.push((self.ast.module(m).c_prefix(), std::mem::take(&mut self.out)));
        }
        let _ = writeln!(self.out, "// Generated by the Vex compiler from {source_name}. Do not edit.\n#include \"{header_name}\"");
        let empty = self.out.len();
        self.emit_embeds();
        self.emit_reflection();
        self.emit_kind_c_snippets();
        let defs = self.runtime_state_defs("");
        self.out.push_str(&defs);
        if self.out.len() > empty {
            units.push(("vx_data".to_string(), std::mem::take(&mut self.out)));
        }
        SplitC { header, units }
    }

    /// Header comment, standard and `@c_import` includes, and the runtime prelude.
    fn prologue(&mut self, source_name: &str) {
        let _ = writeln!(self.out, "// Generated by the Vex compiler from {source_name}. Do not edit.");
        self.out.push_str("#if !defined(_WIN32) && !defined(_POSIX_C_SOURCE)\n#define _POSIX_C_SOURCE 200809L\n#endif\n");
        self.out.push_str("#if !defined(_WIN32) && !defined(_DEFAULT_SOURCE)\n#define _DEFAULT_SOURCE\n#endif\n");
        self.out.push_str("#if defined(__APPLE__) && !defined(_DARWIN_C_SOURCE)\n#define _DARWIN_C_SOURCE\n#endif\n");
        self.out.push_str("#if defined(_WIN32) && !defined(_CRT_RAND_S)\n#define _CRT_RAND_S\n#endif\n");
        let needs_fork = self.test_mode && self.sema.tests.iter().any(|t| t.should_panic.is_some());
        for inc in ["stdint.h", "stddef.h", "stdio.h", "stdlib.h", "string.h", "stdarg.h"] {
            let _ = writeln!(self.out, "#include <{inc}>");
        }
        if self.needs_atomics() {
            self.out.push_str("#include <stdatomic.h>\n");
        }
        if self.needs_simd_math() {
            self.out.push_str("#include <math.h>\n");
        }
        if self.sema.uses_threads {
            self.out.push_str(concurrency::OS_INCLUDES);
        }
        if needs_fork {
            self.out.push_str("#if !defined(_WIN32) && !defined(__wasi__)\n#include <sys/wait.h>\n#include <unistd.h>\n#elif defined(_WIN32)\n#ifndef WIN32_LEAN_AND_MEAN\n#define WIN32_LEAN_AND_MEAN\n#endif\n#include <windows.h>\n#endif\n");
        }
        for h in &self.sema.c_includes {
            let _ = writeln!(self.out, "#include \"{h}\"");
        }
        self.out.push('\n');
        self.out.push_str(PRELUDE);
        if self.test_mode {
            self.out.push_str("static int _vx_test_failed = 0;\n");
        }
    }

    /// All type definitions (interfaces, structs, enums, slices, arrays, pools, handles, function pointers) in
    /// dependency order. Returns the interfaces, sorted.
    fn emit_types(&mut self) -> Vec<DeclId> {
        let mut emitted_arrays: HashSet<TypeId> = HashSet::new();
        let mut emitted_fns: HashSet<TypeId> = HashSet::new();
        // Types mentioning generic parameters only exist in generic definitions, which are not emitted.
        let all_type_ids: Vec<TypeId> = (0..self.sema.types.types.len() as u32).map(TypeId).filter(|t| !self.sema.has_param(*t)).collect();
        let struct_order: Vec<DeclId> = self.sema.struct_order.iter().copied().filter(|d| !self.is_generic_decl(*d)).collect();
        let mut ifaces: Vec<DeclId> = self.sema.ifaces.keys().copied().collect();
        ifaces.sort();

        if !self.sema.cpp_used_records.is_empty() || !self.sema.cpp_shims.is_empty() {
            self.out.push('\n');
            crate::cpp_shim::emit_record_typedefs(self.sema, &mut self.out, false);
            crate::cpp_shim::emit_c_prototypes(self.sema, &mut self.out);
        }

        if !struct_order.is_empty()
            || !self.sema.distincts.is_empty()
            || !ifaces.is_empty()
            || all_type_ids
                .iter()
                .any(|t| matches!(self.sema.types.get(*t), Type::Slice { .. } | Type::Array { .. } | Type::Fn { .. } | Type::Mutex(_) | Type::Simd { .. }))
        {
            self.out.push('\n');
            // 0. Distinct type typedefs (topologically ordered for distinct-of-distinct).
            if !self.sema.distincts.is_empty() {
                let mut distinct_ids: Vec<DeclId> = self.sema.distincts.keys().copied().collect();
                distinct_ids.sort_by_key(|d| d.0);
                let mut emitted_distinct: HashSet<DeclId> = HashSet::new();
                loop {
                    let mut progress = false;
                    for &d in &distinct_ids {
                        if emitted_distinct.contains(&d) {
                            continue;
                        }
                        let info = &self.sema.distincts[&d];
                        if info.base == TypePool::ERROR {
                            emitted_distinct.insert(d);
                            continue;
                        }
                        let ready = match self.sema.types.get(info.base) {
                            Type::Distinct(dep) => emitted_distinct.contains(dep),
                            _ => true,
                        };
                        if ready {
                            let base_c = self.c_type(info.base);
                            let _ = writeln!(self.out, "typedef {base_c} {};", info.c_name);
                            emitted_distinct.insert(d);
                            progress = true;
                        }
                    }
                    if !progress {
                        break;
                    }
                }
            }
            self.emit_simd_types(&all_type_ids);
            // 1. Interface forward typedefs.
            for d in &ifaces {
                let c = &self.sema.ifaces[d].c_name;
                let _ = writeln!(self.out, "typedef struct {c}_VTable {c}_VTable;");
                let _ = writeln!(self.out, "typedef struct {c} {{ void* instance; const {c}_VTable* vtable; }} {c};");
            }
            // 2. Struct / tagged-enum forward typedefs and simple enum definitions.
            for d in &struct_order {
                if let Some(s) = self.sema.structs.get(d) {
                    let c = &s.c_name;
                    let _ = writeln!(self.out, "typedef struct {c} {c};");
                } else if let Some(en) = self.sema.enums.get(d) {
                    let c = &en.c_name;
                    if en.is_tagged {
                        let _ = writeln!(self.out, "typedef struct {c} {c};");
                    } else {
                        let _ = writeln!(self.out, "typedef enum {c} : int32_t {{");
                        for v in &en.variants {
                            let _ = writeln!(self.out, "    {} = {},", v.c_tag, v.discr);
                        }
                        let _ = writeln!(self.out, "}} {c};");
                    }
                }
            }
            // 3. Forward typedefs for arrays, slices and mutexes so pointers, slices and fn pointers can name them in any order.
            let mut fwd_seen: HashSet<String> = HashSet::new();
            for &tid in &all_type_ids {
                if matches!(self.sema.types.get(tid), Type::Array { .. } | Type::Slice { .. } | Type::Mutex(_)) {
                    let cname = self.c_type(tid);
                    if fwd_seen.insert(cname.clone()) {
                        let _ = writeln!(self.out, "typedef struct {cname} {cname};");
                    }
                }
            }
            // 4. Function pointer typedefs (fixpoint for nested function pointer signatures).
            loop {
                let mut progress = false;
                for &tid in &all_type_ids {
                    if emitted_fns.contains(&tid) {
                        continue;
                    }
                    if let Type::Fn { ref params, ret, .. } = self.sema.types.get(tid).clone() {
                        let canon = self.fn_canon(tid);
                        if emitted_fns.contains(&canon) {
                            emitted_fns.insert(tid);
                            continue;
                        }
                        if params.iter().all(|p| self.fn_dep_ready(*p, &emitted_fns)) && self.fn_dep_ready(ret, &emitted_fns) {
                            let ps: Vec<String> = params.iter().map(|p| self.c_type(*p)).collect();
                            let ps = if ps.is_empty() { "void".to_string() } else { ps.join(", ") };
                            let _ = writeln!(self.out, "typedef {} (*{})({ps});", self.c_type(ret), self.fn_typedef(tid));
                            emitted_fns.insert(canon);
                            emitted_fns.insert(tid);
                            progress = true;
                        }
                    }
                }
                if !progress {
                    break;
                }
            }
            // 6. Slice struct bodies (only store pointers, so forward declarations suffice).
            let mut body_seen: HashSet<String> = HashSet::new();
            let mut slice_convs: Vec<String> = Vec::new();
            for &tid in &all_type_ids {
                if let Type::Slice { elem, mutable } = self.sema.types.get(tid).clone() {
                    let sname = self.c_type(tid);
                    if body_seen.insert(sname.clone()) {
                        let elem_c = self.c_type(elem);
                        // East const for pointer elements: `const T*` + `const` would be `const const T**`.
                        let ptr_c = if mutable {
                            format!("{elem_c}*")
                        } else if self.is_ptr_like(elem) {
                            format!("{elem_c} const*")
                        } else {
                            format!("const {elem_c}*")
                        };
                        let _ = writeln!(self.out, "struct {sname} {{ {ptr_c} ptr; size_t len; }};");
                        // `mut T[]` → `T[]` (Coercion::MutSliceToSlice) when the read-only slice type exists;
                        // a function so the operand is evaluated once. Emitted after all slice bodies.
                        if mutable && let Some(ro) = self.slice_type(elem, false) {
                            let ro_c = self.c_type(ro);
                            slice_convs.push(format!(
                                "[[maybe_unused]] static inline {ro_c} {ro_c}_from_mut({sname} s) {{ return ({ro_c}){{ .ptr = s.ptr, .len = s.len }}; }}"
                            ));
                        }
                    }
                }
            }
            for conv in slice_convs {
                let _ = writeln!(self.out, "{conv}");
            }
            // 7. Structs, tagged enums, and fixed-size arrays in value-dependency order.
            let mut arr_seen: HashSet<String> = HashSet::new();
            for d in struct_order.clone() {
                self.emit_ready_arrays(&all_type_ids, &mut emitted_arrays, &mut arr_seen, Some(d));
                if let Some(info) = self.sema.structs.get(&d) {
                    let _ = writeln!(self.out, "\nstruct {} {{", info.c_name);
                    for (fi, f) in info.fields.iter().enumerate() {
                        let align_prefix = if info.auto_pad {
                            let a = self.auto_pad_field_align(f.ty);
                            let eff = if fi == 0 && a < 16 { 16 } else { a };
                            if eff > 0 { format!("alignas({eff}) ") } else { String::new() }
                        } else {
                            String::new()
                        };
                        let _ = writeln!(self.out, "    {align_prefix}{} {};", self.c_type(f.ty), local_name(&f.name));
                    }
                    if info.fields.is_empty() {
                        // ISO C has no empty structs (a GNU extension, -Wgnu-empty-struct).
                        self.out.push_str("    char vx_empty;\n");
                    }
                    self.out.push_str("};\n");
                } else if let Some(en) = self.sema.enums.get(&d)
                    && en.is_tagged
                {
                    let c = &en.c_name;
                    let _ = writeln!(self.out, "\ntypedef enum {c}_Tag : uint32_t {{");
                    for (idx, v) in en.variants.iter().enumerate() {
                        let _ = writeln!(self.out, "    {} = {idx},", v.c_tag);
                    }
                    let _ = writeln!(self.out, "}} {c}_Tag;");
                    let _ = writeln!(self.out, "struct {c} {{");
                    let _ = writeln!(self.out, "    {c}_Tag tag;");
                    let has_payload = en.variants.iter().any(|v| !v.fields.is_empty());
                    if has_payload {
                        self.out.push_str("    union {\n");
                        for v in &en.variants {
                            if !v.fields.is_empty() {
                                self.out.push_str("        struct { ");
                                for f in &v.fields {
                                    let _ = write!(self.out, "{} {}; ", self.c_type(f.ty), local_name(&f.name));
                                }
                                let _ = writeln!(self.out, "}} {};", local_name(&v.name));
                            }
                        }
                        self.out.push_str("    } data;\n");
                    }
                    self.out.push_str("};\n");
                }
            }
            self.emit_ready_arrays(&all_type_ids, &mut emitted_arrays, &mut arr_seen, None);
            // 8. Structural equality helpers for plain `eq` structs (emitted in dependency order).
            for d in &struct_order {
                if let Some(info) = self.sema.structs.get(d)
                    && !info.generic
                    && info.fields.iter().all(|f| self.sema.is_eq(f.ty))
                {
                    let info = info.clone();
                    self.emit_struct_eq(&info);
                }
            }
            // 9. Interface vtable definitions.
            for d in &ifaces {
                let info = self.sema.ifaces[d].clone();
                let _ = writeln!(self.out, "\nstruct {}_VTable {{", info.c_name);
                for m in &info.methods {
                    let mut ps = vec!["void* self".to_string()];
                    ps.extend(m.params.iter().map(|p| self.c_type(p.ty)));
                    let _ = writeln!(self.out, "    {} (*{})({});", self.c_type(m.ret), local_name(&m.name), ps.join(", "));
                }
                if info.methods.is_empty() {
                    self.out.push_str("    char unused;\n");
                }
                self.out.push_str("};\n");
            }
        }

        ifaces
    }

    /// Global definitions: all of them (`None`), or those of one module's unit (split mode).
    fn emit_globals(&mut self, module: Option<ModuleId>) {
        let gis: Vec<usize> = (0..self.sema.globals.len())
            .filter(|gi| module.is_none_or(|m| self.sema.globals[*gi].module == m))
            .filter(|gi| self.reach.as_ref().is_none_or(|r| r.global(*gi)))
            .collect();
        if gis.is_empty() {
            return;
        }
        self.out.push('\n');
        for gi in gis {
            let g = self.sema.globals[gi].clone();
            let storage = if g.is_pub || self.external_globals.contains(&gi) { "" } else { "static " };
            let decl = self.decl(g.ty, g.mutable, &g.c_name);
            let init = match &self.ast.decl(g.decl).kind {
                DeclKind::Global { init: Some(init), .. } => {
                    self.const_ctx = true;
                    let s = self.init_expr(*init);
                    self.const_ctx = false;
                    s
                }
                _ => self.zero_init(g.ty),
            };
            let _ = writeln!(self.out, "{storage}{decl} = {init};");
        }
    }

    fn auto_pad_field_align(&self, tid: TypeId) -> usize {
        if let Type::Struct(sd) = self.sema.types.get(tid)
            && let Some(si) = self.sema.structs.get(sd)
        {
            let owner = self.ast.module(si.module).dotted();
            if owner == "std.math.vec" {
                return match si.name.as_str() {
                    "Vec2" => 8,
                    "Vec3" | "Vec4" => 16,
                    _ => 0,
                };
            }
            if owner == "std.math.mat" && matches!(si.name.as_str(), "Mat3" | "Mat4") {
                return 16;
            }
            if si.auto_pad {
                return 16;
            }
        }
        0
    }

    fn emit_ready_arrays(&mut self, all_types: &[TypeId], emitted: &mut HashSet<TypeId>, arr_seen: &mut HashSet<String>, before_decl: Option<DeclId>) {
        loop {
            let mut progress = false;
            for &tid in all_types {
                if emitted.contains(&tid) {
                    continue;
                }
                let (elem, len) = match self.sema.types.get(tid).clone() {
                    Type::Array { elem, len } => (elem, Some(len)),
                    Type::Mutex(elem) => (elem, None),
                    _ => continue,
                };
                {
                    let ready = match self.sema.types.get(elem) {
                        Type::Struct(d) => before_decl != Some(*d) && self.decl_emitted(*d, before_decl),
                        Type::Enum(d) if self.sema.enums[d].is_tagged => before_decl != Some(*d) && self.decl_emitted(*d, before_decl),
                        Type::Array { .. } | Type::Mutex(_) => emitted.contains(&elem),
                        _ => true,
                    };
                    if ready {
                        let aname = self.c_type(tid);
                        if arr_seen.insert(aname.clone()) {
                            let elem_c = self.c_type(elem);
                            match len {
                                Some(len) => {
                                    let _ = writeln!(self.out, "struct {aname} {{ {elem_c} data[{len}]; }};");
                                }
                                None => {
                                    let _ = writeln!(self.out, "struct {aname} {{ _Atomic(uint32_t) state; {elem_c} value; }};");
                                }
                            }
                        }
                        emitted.insert(tid);
                        progress = true;
                    }
                }
            }
            if !progress {
                break;
            }
        }
    }

    fn is_generic_decl(&self, d: DeclId) -> bool {
        self.sema.structs.get(&d).is_some_and(|s| s.generic) || self.sema.enums.get(&d).is_some_and(|e| e.generic)
    }

    fn decl_emitted(&self, target: DeclId, before_decl: Option<DeclId>) -> bool {
        let Some(before) = before_decl else { return true };
        for &d in &self.sema.struct_order {
            if d == before {
                return false;
            }
            if d == target {
                return true;
            }
        }
        true
    }

    fn emit_struct_eq(&mut self, info: &crate::binder::StructInfo) {
        let c = &info.c_name;
        if info.fields.is_empty() {
            let _ = writeln!(self.out, "[[maybe_unused]] static inline bool vx_eq_{c}({c} a, {c} b) {{ (void)a; (void)b; return true; }}");
            return;
        }
        let conds: Vec<String> = info
            .fields
            .iter()
            .map(|f| {
                let fname = local_name(&f.name);
                match self.sema.types.get(f.ty) {
                    Type::String => format!("vx_string_eq(a.{fname}, b.{fname})"),
                    Type::Struct(fd) => format!("vx_eq_{}(a.{fname}, b.{fname})", self.sema.structs[fd].c_name),
                    _ => format!("a.{fname} == b.{fname}"),
                }
            })
            .collect();
        let _ = writeln!(self.out, "[[maybe_unused]] static inline bool vx_eq_{c}({c} a, {c} b) {{ return {}; }}", conds.join(" && "));
    }

    /// Static inline interface dispatchers `I__m(I self, ..)` and `I__or`.
    fn emit_iface_dispatchers(&mut self, ifaces: &[DeclId]) {
        if ifaces.is_empty() {
            return;
        }
        self.out.push('\n');
        for d in ifaces {
            let info = self.sema.ifaces[d].clone();
            let ic = &info.c_name;
            for m in &info.methods {
                let mut ps = vec![format!("{ic} self")];
                let mut args = vec!["self.instance".to_string()];
                for (i, p) in m.params.iter().enumerate() {
                    ps.push(format!("{} a{i}", self.c_type(p.ty)));
                    args.push(format!("a{i}"));
                }
                let ret = self.c_type(m.ret);
                let ret_kw = if m.ret == TypePool::VOID { "" } else { "return " };
                let _ = writeln!(
                    self.out,
                    "[[maybe_unused]] static inline {ret} {ic}__{}({}) {{ {ret_kw}self.vtable->{}({}); }}",
                    m.name,
                    ps.join(", "),
                    local_name(&m.name),
                    args.join(", ")
                );
            }
            let _ = writeln!(self.out, "[[maybe_unused]] static inline {ic} {ic}__or({ic} a, {ic} b) {{ return a.instance != nullptr ? a : b; }}");
        }
    }

    /// Thunks `S__I__m(void* self, ..)` and vtables `S__I__vtable` of every `struct S : I` (or only of the
    /// structs of one module's unit, in split mode, where the vtable is shared through the header).
    fn emit_impl_glue(&mut self, module: Option<ModuleId>) {
        let mut impls: Vec<(DeclId, crate::binder::ImplInfo)> = self.sema.impls.iter().flat_map(|(sd, v)| v.iter().map(|i| (*sd, i.clone()))).collect();
        impls.retain(|(sd, i)| module.is_none_or(|m| self.sema.structs[sd].module == m) && self.reach.as_ref().is_none_or(|r| r.impl_glue(*sd, i.iface)));
        impls.sort_by_key(|(sd, i)| (*sd, i.iface));
        if !impls.is_empty() {
            self.out.push('\n');
        }
        for (sd, imp) in impls {
            let sc = self.sema.structs[&sd].c_name.clone();
            let iinfo = self.sema.ifaces[&imp.iface].clone();
            let ic = &iinfo.c_name;
            let mut slots = Vec::new();
            for (m, f) in iinfo.methods.iter().zip(&imp.methods) {
                let finfo = self.sema.func(*f).clone();
                let thunk = format!("{sc}__{ic}__{}", m.name);
                let recv = match finfo.self_kind {
                    Some(SelfKind::Value) => format!("*(const {sc}*)self"),
                    Some(SelfKind::Ptr) => format!("(const {sc}*)self"),
                    _ => format!("({sc}*)self"),
                };
                let mut ps = vec!["void* self".to_string()];
                let mut args = vec![recv];
                for (i, p) in m.params.iter().enumerate() {
                    ps.push(format!("{} a{i}", self.c_type(p.ty)));
                    args.push(format!("a{i}"));
                }
                let ret_kw = if m.ret == TypePool::VOID { "" } else { "return " };
                let _ = writeln!(
                    self.out,
                    "[[maybe_unused]] static {} {thunk}({}) {{ {ret_kw}{}({}); }}",
                    self.c_type(m.ret),
                    ps.join(", "),
                    finfo.c_name,
                    args.join(", ")
                );
                slots.push(format!(".{} = {thunk}", local_name(&m.name)));
            }
            let body = if slots.is_empty() { "{}".to_string() } else { format!("{{ {} }}", slots.join(", ")) };
            let storage = if self.split { "" } else { "[[maybe_unused]] static " };
            let _ = writeln!(self.out, "{storage}const {ic}_VTable {sc}__{ic}__vtable = {body};");
        }
    }

    fn const_str(s: &str) -> String {
        format!("{{ (const uint8_t*){}, {} }}", c_string(s.as_bytes()), s.len())
    }

    fn attr_init(&mut self, b: &crate::binder::BoundAttr) -> String {
        let fields = self.sema.structs[&b.attr].fields.clone();
        let saved = self.const_ctx;
        self.const_ctx = true;
        let parts: Vec<String> = b.args.iter().map(|(i, v)| format!(".{} = {}", local_name(&fields[*i].name), self.init_expr(*v))).collect();
        self.const_ctx = saved;
        if parts.is_empty() { "{}".into() } else { format!("{{ {} }}", parts.join(", ")) }
    }

    fn collect_array(&self, a: DeclId) -> (String, usize) {
        let n = self.sema.collected.get(&a).map(|v| v.len()).unwrap_or(0);
        (format!("vx_collect_{}", self.sema.structs[&a].c_name), n)
    }

    fn field_entries(&self, sd: DeclId, attr: Option<DeclId>) -> Vec<(usize, Option<crate::binder::BoundAttr>)> {
        let n = self.sema.structs[&sd].fields.len();
        match attr {
            None => (0..n).map(|i| (i, None)).collect(),
            Some(a) => (0..n)
                .flat_map(|i| {
                    self.sema.field_attrs.get(&(self.sema.origin(sd), i)).into_iter().flatten().filter(move |b| b.attr == a).map(move |b| (i, Some(b.clone())))
                })
                .collect(),
        }
    }

    fn fields_array(&self, sd: DeclId, attr: Option<DeclId>) -> (String, usize) {
        let sc = &self.sema.structs[&sd].c_name;
        let name = match attr {
            Some(a) => format!("vx_fields_{sc}__{}", self.sema.structs[&a].c_name),
            None => format!("vx_fields_{sc}"),
        };
        (name, self.field_entries(sd, attr).len())
    }

    /// Arrays behind `@collect(Attr)` and `@fields(T[, Attr])`.
    fn emit_reflection(&mut self) {
        let storage = if self.split { "" } else { "[[maybe_unused]] static " };
        for (ec, name, n, rows) in self.reflection_tables() {
            let _ = writeln!(self.out, "\n{storage}const {ec} {name}[{n}] = {{\n{rows}\n}};");
        }
    }

    /// `(entry type, array name, length, initializer rows)` of every reflection table, in first-use order.
    fn reflection_tables(&mut self) -> Vec<(String, String, usize, String)> {
        let mut tables = Vec::new();
        let mut reflects: Vec<(ExprId, Reflect)> = self.sema.reflects.iter().map(|(e, r)| (*e, r.clone())).collect();
        reflects.sort_by_key(|(e, _)| *e);
        let mut done: HashSet<String> = HashSet::new();
        for (_, r) in reflects {
            match r {
                Reflect::Collect { attr } => {
                    let (name, n) = self.collect_array(attr);
                    if n == 0 || !done.insert(name.clone()) {
                        continue;
                    }
                    let info = self.sema.attributes[&attr].clone();
                    let ec = self.sema.structs[&info.entry.unwrap()].c_name.clone();
                    let mut rows = Vec::new();
                    for (item, idx) in self.sema.collected[&attr].clone() {
                        let b = self.sema.decl_attrs[&item][idx].clone();
                        let init = self.attr_init(&b);
                        let iname = self.ast.decl(item).name().map(|n| n.name.clone()).unwrap_or_default();
                        let row = match info.target {
                            AttrTargetKind::Fn(_) => {
                                let f = self.sema.decl_func[&item];
                                format!("{{ .attr = {init}, .name = {}, .func = {} }}", Self::const_str(&iname), self.sema.func(f).c_name)
                            }
                            _ => {
                                let sc = &self.sema.structs[&item].c_name;
                                format!("{{ .attr = {init}, .name = {}, .size = sizeof({sc}), .align = alignof({sc}) }}", Self::const_str(&iname))
                            }
                        };
                        rows.push(format!("    {row},"));
                    }
                    tables.push((ec, name, n, rows.join("\n")));
                }
                Reflect::Fields { strukt, attr } => {
                    let (name, n) = self.fields_array(strukt, attr);
                    if n == 0 || !done.insert(name.clone()) {
                        continue;
                    }
                    let sinfo = self.sema.structs[&strukt].clone();
                    let ec = match attr {
                        Some(a) => self.sema.structs[&self.sema.attributes[&a].entry.unwrap()].c_name.clone(),
                        None => "vx_FieldInfo".into(),
                    };
                    let mut rows = Vec::new();
                    for (i, b) in self.field_entries(strukt, attr) {
                        let f = &sinfo.fields[i];
                        let mut parts = Vec::new();
                        if let Some(b) = b {
                            parts.push(format!(".attr = {}", self.attr_init(&b)));
                        }
                        parts.push(format!(".name = {}", Self::const_str(&f.name)));
                        parts.push(format!(".offset = offsetof({}, {})", sinfo.c_name, local_name(&f.name)));
                        parts.push(format!(".size = sizeof({})", self.c_type(f.ty)));
                        parts.push(format!(".type_name = {}", Self::const_str(&self.sema.type_name(f.ty))));
                        rows.push(format!("    {{ {} }},", parts.join(", ")));
                    }
                    tables.push((ec, name, n, rows.join("\n")));
                }
                Reflect::Schema(idx) => {
                    if done.insert(format!("vx_schema_{idx}")) {
                        tables.extend(self.schema_tables(idx));
                    }
                }
            }
        }
        tables
    }

    /// `static const uint8_t vx_embed_<i>[]` per embedded file (C23 `#embed`, or the bytes for
    /// `EmbedPaths::Inline`) plus a trailing NUL that is not counted in the length, and
    /// `static const vx_EmbedFile vx_embed_dir_<i>[]` per `@embed_dir`. Emitted before globals.
    fn emit_embeds(&mut self) {
        let embeds = &self.sema.embeds;
        for (i, f) in embeds.files.iter().enumerate() {
            let align = if f.align > 1 { format!("alignas({}) ", f.align) } else { String::new() };
            let storage = if self.split { "" } else { "[[maybe_unused]] static " };
            let _ = writeln!(self.out, "\n{storage}{align}const uint8_t vx_embed_{i}[] = {{");
            match (self.embed_paths, &f.data) {
                (EmbedPaths::Inline, Some(data)) => {
                    for chunk in data.chunks(16) {
                        let bytes: Vec<String> = chunk.iter().map(|b| format!("0x{b:02x}")).collect();
                        let _ = writeln!(self.out, "    {},", bytes.join(", "));
                    }
                }
                (EmbedPaths::RelativeTo(dir), _) => {
                    let rel = crate::embed::relative_to(&f.path, &crate::embed::normalize(dir));
                    let _ = writeln!(self.out, "#embed \"{}\" suffix(,)", rel.to_string_lossy().replace('\\', "/"));
                }
                _ => {
                    let _ = writeln!(self.out, "#embed \"{}\" suffix(,)", f.path.to_string_lossy().replace('\\', "/"));
                }
            }
            self.out.push_str("    0\n};\n");
        }
        if embeds.dirs.iter().all(|d| d.is_empty()) {
            return;
        }
        let Some(ed) = self.sema.embed_file_decl else { return };
        let ec = self.sema.structs[&ed].c_name.clone();
        for (i, entries) in embeds.dirs.iter().enumerate() {
            if entries.is_empty() {
                continue;
            }
            let storage = if self.split { "" } else { "[[maybe_unused]] static " };
            let _ = writeln!(self.out, "\n{storage}const {ec} vx_embed_dir_{i}[{}] = {{", entries.len());
            for (name, f) in entries {
                let _ = writeln!(self.out, "    {{ .name = {}, .data = {{ .ptr = vx_embed_{f}, .len = {} }} }},", Self::const_str(name), embeds.files[*f].len);
            }
            self.out.push_str("};\n");
        }
    }

    fn emit_tests(&mut self) {
        let tests = self.sema.tests.clone();
        for t in &tests {
            let DeclKind::Test { body, .. } = &self.ast.decl(t.decl).kind else { continue };
            let start = self.out.len();
            let _ = writeln!(self.out, "\nstatic void {}(void) {{", t.c_name);
            let StmtKind::Block(stmts) = &self.ast.stmt(*body).kind else { continue };
            let stmts = stmts.clone();
            self.indent = 1;
            self.ret = TypePool::VOID;
            self.void_main = false;
            self.in_test = true;
            self.defers.push(DeferScope { items: Vec::new(), is_loop: false, continue_label: None, raw_exit: None });
            let terminated = self.stmts(&stmts);
            if !terminated {
                self.emit_scope_defers(self.defers.len() - 1);
            }
            self.defers.pop();
            self.in_test = false;
            self.indent = 0;
            self.out.push_str("}\n");
            let lifted = std::mem::take(&mut self.lifted);
            self.out.insert_str(start, &lifted);
        }

        let has_should_panic = tests.iter().any(|t| t.should_panic.is_some());
        self.out.push_str("\ntypedef struct vx_test_entry {\n    const char* module;\n    const char* name;\n    void (*fn)(void);\n    bool should_panic;\n    const char* expected_msg;\n} vx_test_entry;\n\n");
        self.out.push_str("int main(int argc, char** argv) {\n");
        self.out.push_str("    vx_argc = argc;\n    vx_argv = argv;\n");
        self.out.push_str("    const char* filter = argc > 1 ? argv[1] : nullptr;\n");
        if tests.is_empty() {
            self.out.push_str("    (void)filter;\n    printf(\"running 0 tests\\n\\ntest result: ok. 0 passed; 0 failed\\n\");\n    return 0;\n}\n");
            return;
        }
        self.out.push_str("    const vx_test_entry tests[] = {\n");
        for t in &tests {
            let sp = t.should_panic.is_some();
            let expected = match &t.should_panic {
                Some(Some(msg)) => c_string(msg.as_bytes()),
                _ => "nullptr".into(),
            };
            let _ = writeln!(
                self.out,
                "        {{ {}, {}, {}, {}, {} }},",
                c_string(t.module_dotted.as_bytes()),
                c_string(t.name.as_bytes()),
                t.c_name,
                if sp { "true" } else { "false" },
                expected
            );
        }
        self.out.push_str("    };\n");
        let _ = writeln!(self.out, "    const size_t total = {};", tests.len());
        if has_should_panic {
            self.out.push_str("#ifdef _WIN32\n");
            self.out.push_str("    if (argc >= 3 && strcmp(argv[1], \"--__vx_run_panic_test__\") == 0) {\n");
            self.out.push_str("        SetErrorMode(SEM_NOGPFAULTERRORBOX | SEM_FAILCRITICALERRORS);\n");
            self.out.push_str("        size_t idx = (size_t)strtoull(argv[2], nullptr, 10);\n");
            self.out.push_str("        if (idx < total) {\n");
            self.out.push_str("            tests[idx].fn();\n");
            self.out.push_str("            fflush(stdout);\n            fflush(stderr);\n");
            self.out.push_str("            _exit(_vx_test_failed ? 1 : 0);\n");
            self.out.push_str("        }\n");
            self.out.push_str("        _exit(2);\n");
            self.out.push_str("    }\n");
            self.out.push_str("#endif\n");
        }
        self.out.push_str("    size_t passed = 0;\n    size_t failed = 0;\n    size_t ran = 0;\n");
        self.out.push_str("    for (size_t i = 0; i < total; i++) {\n");
        self.out.push_str("        if (filter != nullptr && strstr(tests[i].name, filter) == nullptr && strstr(tests[i].module, filter) == nullptr) continue;\n");
        self.out.push_str("        ran++;\n        _vx_test_failed = 0;\n");
        self.out.push_str("        printf(\"test %s :: %s ... \", tests[i].module, tests[i].name);\n        fflush(stdout);\n");
        if has_should_panic {
            self.out.push_str("        if (tests[i].should_panic) {\n");
            self.out.push_str("#ifndef _WIN32\n");
            self.out.push_str("            int fds[2];\n");
            self.out.push_str("            if (pipe(fds) != 0) {\n");
            self.out.push_str("                printf(\"FAILED (pipe error)\\n\");\n                failed++;\n                continue;\n");
            self.out.push_str("            }\n");
            self.out.push_str("            fflush(stdout);\n            fflush(stderr);\n");
            self.out.push_str("            pid_t pid = fork();\n");
            self.out.push_str("            if (pid == 0) {\n");
            self.out.push_str("                close(fds[0]);\n");
            self.out.push_str("                dup2(fds[1], STDERR_FILENO);\n");
            self.out.push_str("                close(fds[1]);\n");
            self.out.push_str("                tests[i].fn();\n");
            self.out.push_str("                _exit(_vx_test_failed ? 1 : 0);\n");
            self.out.push_str("            }\n");
            self.out.push_str("            close(fds[1]);\n");
            self.out.push_str("            char buf[4096];\n            size_t n = 0;\n            ssize_t r;\n");
            self.out.push_str("            while (n + 1 < sizeof(buf) && (r = read(fds[0], buf + n, sizeof(buf) - 1 - n)) > 0) n += (size_t)r;\n");
            self.out.push_str("            buf[n] = '\\0';\n            close(fds[0]);\n");
            self.out.push_str("            int status = 0;\n            waitpid(pid, &status, 0);\n");
            self.out.push_str("            bool panicked = WIFSIGNALED(status) || (WIFEXITED(status) && WEXITSTATUS(status) != 0);\n");
            self.out.push_str("            if (!panicked) {\n");
            self.out.push_str("                printf(\"FAILED (expected panic, did not panic)\\n\");\n                failed++;\n");
            self.out.push_str("            } else if (tests[i].expected_msg != nullptr && strstr(buf, tests[i].expected_msg) == nullptr) {\n");
            self.out.push_str("                printf(\"FAILED (panic message did not contain \\\"%s\\\")\\n\", tests[i].expected_msg);\n                failed++;\n");
            self.out.push_str("            } else {\n");
            self.out.push_str("                printf(\"ok\\n\");\n                passed++;\n");
            self.out.push_str("            }\n");
            self.out.push_str("#else\n");
            self.out.push_str("            SECURITY_ATTRIBUTES sa = { sizeof(sa), nullptr, TRUE };\n");
            self.out.push_str("            HANDLE rd = nullptr, wr = nullptr;\n");
            self.out.push_str("            if (!CreatePipe(&rd, &wr, &sa, 0)) {\n");
            self.out.push_str("                printf(\"FAILED (pipe error)\\n\");\n                failed++;\n                continue;\n");
            self.out.push_str("            }\n");
            self.out.push_str("            SetHandleInformation(rd, HANDLE_FLAG_INHERIT, 0);\n");
            self.out.push_str("            char exe[MAX_PATH];\n            DWORD elen = GetModuleFileNameA(nullptr, exe, MAX_PATH);\n");
            self.out.push_str("            if (elen == 0 || elen >= MAX_PATH) {\n");
            self.out.push_str("                CloseHandle(rd); CloseHandle(wr);\n");
            self.out.push_str("                printf(\"FAILED (GetModuleFileName error)\\n\");\n                failed++;\n                continue;\n");
            self.out.push_str("            }\n");
            self.out.push_str("            char cmdline[MAX_PATH + 64];\n");
            self.out.push_str("            snprintf(cmdline, sizeof(cmdline), \"\\\"%s\\\" --__vx_run_panic_test__ %zu\", exe, i);\n");
            self.out.push_str("            STARTUPINFOA si = {0};\n            si.cb = sizeof(si);\n            si.dwFlags = STARTF_USESTDHANDLES;\n");
            self.out.push_str("            si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);\n");
            self.out.push_str("            si.hStdOutput = GetStdHandle(STD_OUTPUT_HANDLE);\n");
            self.out.push_str("            si.hStdError = wr;\n");
            self.out.push_str("            PROCESS_INFORMATION pi = {0};\n");
            self.out.push_str("            fflush(stdout);\n            fflush(stderr);\n");
            self.out.push_str("            if (!CreateProcessA(exe, cmdline, nullptr, nullptr, TRUE, 0, nullptr, nullptr, &si, &pi)) {\n");
            self.out.push_str("                CloseHandle(rd); CloseHandle(wr);\n");
            self.out.push_str("                printf(\"FAILED (CreateProcess error)\\n\");\n                failed++;\n                continue;\n");
            self.out.push_str("            }\n");
            self.out.push_str("            CloseHandle(wr);\n");
            self.out.push_str("            char buf[4096];\n            size_t n = 0;\n            DWORD got = 0;\n");
            self.out.push_str("            while (n + 1 < sizeof(buf) && ReadFile(rd, buf + n, (DWORD)(sizeof(buf) - 1 - n), &got, nullptr) && got > 0) n += (size_t)got;\n");
            self.out.push_str("            buf[n] = '\\0';\n            CloseHandle(rd);\n");
            self.out.push_str("            WaitForSingleObject(pi.hProcess, INFINITE);\n");
            self.out.push_str("            DWORD exit_code = 0;\n            GetExitCodeProcess(pi.hProcess, &exit_code);\n");
            self.out.push_str("            CloseHandle(pi.hProcess);\n            CloseHandle(pi.hThread);\n");
            self.out.push_str("            bool panicked = exit_code != 0;\n");
            self.out.push_str("            if (!panicked) {\n");
            self.out.push_str("                printf(\"FAILED (expected panic, did not panic)\\n\");\n                failed++;\n");
            self.out.push_str("            } else if (tests[i].expected_msg != nullptr && strstr(buf, tests[i].expected_msg) == nullptr) {\n");
            self.out.push_str("                printf(\"FAILED (panic message did not contain \\\"%s\\\")\\n\", tests[i].expected_msg);\n                failed++;\n");
            self.out.push_str("            } else {\n");
            self.out.push_str("                printf(\"ok\\n\");\n                passed++;\n");
            self.out.push_str("            }\n");
            self.out.push_str("#endif\n");
            self.out.push_str("            continue;\n");
            self.out.push_str("        }\n");
        }
        self.out.push_str("        tests[i].fn();\n");
        self.out.push_str("        if (_vx_test_failed == 0) {\n            printf(\"ok\\n\");\n            passed++;\n        } else {\n            printf(\"FAILED\\n\");\n            failed++;\n        }\n");
        self.out.push_str("    }\n");
        self.out.push_str("    printf(\"\\ntest result: %s. %zu passed; %zu failed; %zu total\\n\", failed == 0 ? \"ok\" : \"FAILED\", passed, failed, ran);\n");
        self.out.push_str("    return failed == 0 ? 0 : 1;\n}\n");
    }

    fn signature(&self, f: FuncId) -> String {
        let info = self.sema.func(f);
        if info.is_main {
            return "int main(int argc, char** argv)".into();
        }
        let mut s = String::new();
        let internal = !info.is_pub && !self.external_funcs.contains(&f);
        if internal || self.test_mode {
            if !info.used || self.test_mode {
                s.push_str("[[maybe_unused]] ");
            }
            if internal {
                s.push_str("static ");
            }
        }
        let params: Vec<String> = info.params.iter().map(|p| self.decl(p.ty, p.mutable, &local_name(&p.name))).collect();
        let params = if params.is_empty() { "void".to_string() } else { params.join(", ") };
        let _ = write!(s, "{} {}({params})", self.c_type(info.ret), info.c_name);
        s
    }

    fn function(&mut self, f: FuncId) {
        let info = self.sema.func(f).clone();
        let DeclKind::Func { body, .. } = &self.ast.decl(info.decl.unwrap()).kind else { return };
        self.ret = info.ret;
        self.void_main = info.is_main && info.ret == TypePool::VOID;
        let sig = self.signature(f);
        let start = self.out.len();
        let _ = write!(self.out, "\n{sig} ");
        let StmtKind::Block(stmts) = &self.ast.stmt(*body).kind else { return };
        let mut stmts = stmts.clone();
        self.out.push_str("{\n");
        self.indent = 1;
        if info.is_main {
            self.line("vx_argc = argc;");
            self.line("vx_argv = argv;");
        }
        self.defers.push(DeferScope { items: Vec::new(), is_loop: false, continue_label: None, raw_exit: None });
        let terminated = self.stmts(&stmts);
        if !terminated {
            self.emit_scope_defers(self.defers.len() - 1);
            if self.void_main {
                self.line("return 0;");
            }
        }
        self.defers.pop();
        stmts.clear();
        self.indent = 0;
        self.out.push_str("}\n");
        let lifted = std::mem::take(&mut self.lifted);
        self.out.insert_str(start, &lifted);
    }

    fn stmts(&mut self, stmts: &[StmtId]) -> bool {
        let mut terminated = false;
        for s in stmts {
            terminated = self.stmt(*s);
        }
        terminated
    }

    /// Whether `e` is a stable place (no indexing or pointer indirection) that can be referenced
    /// directly on both assignment and restore in `with` without hoisting its address.
    fn is_simple_with_place(&self, e: ExprId) -> bool {
        match &self.ast.expr(e).kind {
            ExprKind::Ident(_) => true,
            ExprKind::Field { base, .. } => {
                matches!(self.sema.expr_res[e.idx()], Res::Ctx(_) | Res::Global(_) | Res::CValue(_))
                    || (!self.sema.types.is_ptr(self.sema.ty(*base)) && self.is_simple_with_place(*base))
            }
            _ => false,
        }
    }

    fn emit_scope_defers(&mut self, idx: usize) {
        self.emit_scope_defers_mode(idx, &DeferMode::Normal);
    }

    fn emit_scope_defers_mode(&mut self, idx: usize, mode: &DeferMode) {
        if let Some(raw) = self.defers[idx].raw_exit.clone() {
            self.line(&raw);
        }
        let pending: Vec<DeferItem> = self.defers[idx].items.iter().rev().cloned().collect();
        let mut i = 0;
        while i < pending.len() {
            match &pending[i] {
                DeferItem::Stmt(d) => {
                    self.deferred(*d);
                    i += 1;
                }
                DeferItem::Restore { place, old } => {
                    self.line(&format!("{place} = {old};"));
                    i += 1;
                }
                DeferItem::ErrStmt(_) => {
                    let start = i;
                    while i < pending.len() && matches!(pending[i], DeferItem::ErrStmt(_)) {
                        i += 1;
                    }
                    match mode {
                        DeferMode::Normal => {}
                        DeferMode::Error => {
                            for item in &pending[start..i] {
                                if let DeferItem::ErrStmt(d) = item {
                                    self.deferred(*d);
                                }
                            }
                        }
                        DeferMode::Dynamic(cond) => {
                            self.line(&format!("if ({cond}) {{"));
                            self.indent += 1;
                            for item in &pending[start..i] {
                                if let DeferItem::ErrStmt(d) = item {
                                    self.deferred(*d);
                                }
                            }
                            self.indent -= 1;
                            self.line("}");
                        }
                    }
                }
            }
        }
    }

    fn has_active_defers(&self, mode: &DeferMode) -> bool {
        self.defers.iter().any(|scope| {
            scope.raw_exit.is_some()
                || scope.items.iter().any(|item| match item {
                    DeferItem::Stmt(_) | DeferItem::Restore { .. } => true,
                    DeferItem::ErrStmt(_) => !matches!(mode, DeferMode::Normal),
                })
        })
    }

    /// Classifies a `return <expr>;` as statically Ok, statically Err, or runtime-checked.
    fn classify_return(&self, v: ExprId) -> DeferMode {
        let has_errdefer = self.defers.iter().any(|s| s.items.iter().any(|i| matches!(i, DeferItem::ErrStmt(_))));
        if !has_errdefer {
            return DeferMode::Normal;
        }
        let Some(shape) = self.sema.try_shape(self.ast, self.ret) else {
            return DeferMode::Normal;
        };
        match &self.ast.expr(v).kind {
            ExprKind::Call { callee, .. } => {
                if let Res::Func(f) = self.sema.expr_res[callee.idx()] {
                    let info = self.sema.func(f);
                    let orig = info.inst.as_ref().map(|(g, _)| self.sema.func(*g)).unwrap_or(info);
                    if let Some(m) = orig.module {
                        let path = &self.ast.module(m).path;
                        if path.len() == 2 && path[0].name == "std" && path[1].name == "core" {
                            match orig.name.as_str() {
                                "ok" | "some" => return DeferMode::Normal,
                                "err" | "none" => return DeferMode::Error,
                                _ => {}
                            }
                        }
                    }
                }
            }
            ExprKind::StructLit { .. } | ExprKind::Field { .. } => {
                if let Res::EnumVariant(ed, vidx) = self.sema.expr_res[v.idx()]
                    && ed == shape.decl
                {
                    if vidx == shape.ok {
                        return DeferMode::Normal;
                    }
                    if vidx == shape.fail {
                        return DeferMode::Error;
                    }
                }
            }
            _ => {}
        }
        DeferMode::Dynamic(self.failed("_vx_ret", &shape))
    }

    fn deferred(&mut self, s: StmtId) {
        let saved = std::mem::take(&mut self.defers);
        match &self.ast.stmt(s).kind {
            StmtKind::Expr(_) => {
                self.stmt(s);
            }
            _ => self.stmt_as_block(s, false),
        }
        self.defers = saved;
    }

    fn block(&mut self, stmts: &[StmtId], is_loop: bool) {
        self.block_with_label(stmts, is_loop, None);
    }

    fn block_with_label(&mut self, stmts: &[StmtId], is_loop: bool, continue_label: Option<String>) {
        self.defers.push(DeferScope { items: Vec::new(), is_loop, continue_label: continue_label.clone(), raw_exit: None });
        self.indent += 1;
        let terminated = self.stmts(stmts);
        if !terminated {
            self.emit_scope_defers(self.defers.len() - 1);
        }
        if let Some(lbl) = continue_label {
            self.line(&format!("{lbl}:;"));
        }
        self.indent -= 1;
        self.defers.pop();
    }

    fn body(&mut self, s: StmtId, is_loop: bool) {
        self.body_with_label(s, is_loop, None);
    }

    fn body_with_label(&mut self, s: StmtId, is_loop: bool, continue_label: Option<String>) {
        match &self.ast.stmt(s).kind {
            StmtKind::Block(stmts) => {
                let stmts = stmts.clone();
                self.block_with_label(&stmts, is_loop, continue_label)
            }
            _ => self.block_with_label(&[s], is_loop, continue_label),
        }
    }

    fn stmt_as_block(&mut self, s: StmtId, is_loop: bool) {
        self.line("{");
        self.body(s, is_loop);
        self.line("}");
    }

    fn stmt(&mut self, s: StmtId) -> bool {
        let stmt = self.ast.stmt(s).clone();
        match &stmt.kind {
            StmtKind::Block(stmts) => {
                self.line("{");
                self.block(stmts, false);
                self.line("}");
            }
            StmtKind::Var { binding, init } => {
                let l = self.sema.stmt_local[&s];
                let info = self.sema.local(l);
                let decl = self.decl(info.ty, binding.mutable, &local_name(&binding.name.name));
                let ty = info.ty;
                let value = match init {
                    Some(i) => self.init_expr(*i),
                    None => self.zero_init(ty),
                };
                self.line(&format!("{decl} = {value};"));
            }
            StmtKind::Expr(e) => {
                let s = match &self.ast.expr(*e).kind {
                    ExprKind::Spawn { call } => {
                        let s = self.spawn_expr(*e, *call, true);
                        format!("(void){s}")
                    }
                    ExprKind::Try { .. } | ExprKind::Catch { .. } => {
                        // The hoisted lines do the work; the payload itself is unused.
                        let _ = self.expr(*e);
                        return false;
                    }
                    _ => self.expr(*e),
                };
                self.line(&format!("{s};"));
            }
            StmtKind::If { .. } => {
                self.if_chain(s);
            }
            StmtKind::While { cond, body } => {
                let c = self.expr(*cond);
                self.line(&format!("while ({c}) {{"));
                self.body(*body, true);
                self.line("}");
            }
            StmtKind::For { kind, body } => {
                self.for_stmt(s, kind.clone(), *body);
            }
            StmtKind::ParFor { kind, body, .. } => {
                self.par_for(s, &kind.clone(), *body);
            }
            StmtKind::Scope(body) => {
                self.scope_stmt(s, *body);
            }
            StmtKind::Match { scrutinee, arms } => {
                self.match_stmt(s, *scrutinee, &arms.clone());
            }
            StmtKind::Assert { cond, msg } => {
                self.assert_stmt(stmt.span, *cond, *msg, false);
            }
            StmtKind::DebugAssert { cond, msg } => {
                self.assert_stmt(stmt.span, *cond, *msg, true);
            }
            StmtKind::AssertEq { lhs, rhs } => {
                self.assert_eq_stmt(stmt.span, *lhs, *rhs);
            }
            StmtKind::StaticAssert { .. } => {}
            StmtKind::Panic(msg) => {
                self.panic_stmt(stmt.span, *msg);
                return true;
            }
            StmtKind::Discard(e) => {
                let expr = self.expr(*e);
                self.line(&format!("(void)({expr});"));
            }
            StmtKind::Return(value) => {
                self.ret_stmt(*value);
                return true;
            }
            StmtKind::Defer(inner) => {
                self.defers.last_mut().unwrap().items.push(DeferItem::Stmt(*inner));
            }
            StmtKind::ErrDefer(inner) => {
                self.defers.last_mut().unwrap().items.push(DeferItem::ErrStmt(*inner));
            }
            StmtKind::With { target, op, value } => {
                let place_c = if self.is_simple_with_place(*target) {
                    self.expr(*target)
                } else {
                    let raw = self.expr(*target);
                    let wp = self.fresh_tmp("wp");
                    self.line(&format!("auto {wp} = &({raw});"));
                    format!("(*{wp})")
                };
                let val_c = self.wrap(*value, 2);
                let ty = self.sema.ty(*target);
                let old = self.fresh_tmp("old");
                let old_decl = self.decl(ty, false, &old);
                self.line(&format!("{old_decl} = {place_c};"));
                let sym = op.map(|o| o.symbol()).unwrap_or("");
                self.line(&format!("{place_c} {sym}= {val_c};"));
                self.defers.last_mut().unwrap().items.push(DeferItem::Restore { place: place_c, old });
            }
            StmtKind::Break | StmtKind::Continue => {
                let is_break = matches!(stmt.kind, StmtKind::Break);
                let mut i = self.defers.len();
                let mut target_label = None;
                while i > 0 {
                    i -= 1;
                    self.emit_scope_defers(i);
                    if self.defers[i].is_loop {
                        if !is_break {
                            target_label = self.defers[i].continue_label.clone();
                        }
                        break;
                    }
                }
                if let Some(lbl) = target_label {
                    self.line(&format!("goto {lbl};"));
                } else {
                    self.line(if is_break { "break;" } else { "continue;" });
                }
                return true;
            }
            StmtKind::Error => {}
        }
        false
    }

    fn if_chain(&mut self, s: StmtId) {
        let StmtKind::If { cond, then, els } = self.ast.stmt(s).kind.clone() else { return };
        match cond {
            IfCond::Expr(c) => {
                let c = self.expr(c);
                self.line(&format!("if ({c}) {{"));
                self.body(then, false);
                self.else_part(els);
            }
            IfCond::Unwrap { binding, value } => {
                let l = self.sema.stmt_local[&s];
                let info = self.sema.local(l);
                let name = local_name(&binding.name.name);
                let decl = self.decl(info.ty, binding.mutable, &name);
                let v = self.expr(value);
                self.line("{");
                self.indent += 1;
                self.line(&format!("{decl} = {v};"));
                if self.is_iface(info.ty) {
                    self.line(&format!("if ({name}.instance != nullptr) {{"));
                } else {
                    self.line(&format!("if ({name} != nullptr) {{"));
                }
                self.body(then, false);
                self.else_part(els);
                self.indent -= 1;
                self.line("}");
            }
        }
    }

    fn else_part(&mut self, els: Option<StmtId>) {
        match els {
            None => self.line("}"),
            Some(e) => {
                if matches!(&self.ast.stmt(e).kind, StmtKind::If { cond: IfCond::Expr(c), .. } if !self.needs_pre_lines(*c)) {
                    let StmtKind::If { cond: IfCond::Expr(c), then, els } = self.ast.stmt(e).kind.clone() else { return };
                    let c = self.expr(c);
                    self.line(&format!("}} else if ({c}) {{"));
                    self.body(then, false);
                    self.else_part(els);
                } else {
                    self.line("} else {");
                    self.body(e, false);
                    self.line("}");
                }
            }
        }
    }

    fn ret_stmt(&mut self, value: Option<ExprId>) {
        let ret_kw = if self.void_main { "return 0;" } else { "return;" };
        match value {
            Some(v) => {
                let mode = self.classify_return(v);
                let expr = self.expr(v);
                self.return_c_mode(expr, &mode);
            }
            None => {
                for i in (0..self.defers.len()).rev() {
                    self.emit_scope_defers(i);
                }
                self.line(ret_kw);
            }
        }
    }

    /// `return <expr>;` for an already emitted C expression, running every pending `defer` (and
    /// `errdefer` when `on_error` is true) after computing it.
    fn return_c(&mut self, expr: String, on_error: bool) {
        let mode = if on_error { DeferMode::Error } else { DeferMode::Normal };
        self.return_c_mode(expr, &mode);
    }

    fn return_c_mode(&mut self, expr: String, mode: &DeferMode) {
        if !self.has_active_defers(mode) {
            self.line(&format!("return {expr};"));
            return;
        }
        self.line("{");
        self.indent += 1;
        let decl = self.decl(self.ret, true, "_vx_ret");
        self.line(&format!("{decl} = {expr};"));
        for i in (0..self.defers.len()).rev() {
            self.emit_scope_defers_mode(i, mode);
        }
        self.line("return _vx_ret;");
        self.indent -= 1;
        self.line("}");
    }

    fn stmt_contains_continue(&self, s: StmtId) -> bool {
        match &self.ast.stmt(s).kind {
            StmtKind::Continue => true,
            StmtKind::Block(stmts) => stmts.iter().any(|st| self.stmt_contains_continue(*st)),
            StmtKind::If { then, els, .. } => self.stmt_contains_continue(*then) || els.is_some_and(|e| self.stmt_contains_continue(e)),
            StmtKind::Match { arms, .. } => arms.iter().any(|a| self.stmt_contains_continue(a.body)),
            _ => false,
        }
    }

    fn stmt_contains_defer(&self, s: StmtId) -> bool {
        match &self.ast.stmt(s).kind {
            StmtKind::Defer(_) | StmtKind::With { .. } => true,
            StmtKind::Block(stmts) => stmts.iter().any(|st| self.stmt_contains_defer(*st)),
            StmtKind::If { then, els, .. } => self.stmt_contains_defer(*then) || els.is_some_and(|e| self.stmt_contains_defer(e)),
            StmtKind::Match { arms, .. } => arms.iter().any(|a| self.stmt_contains_defer(a.body)),
            _ => false,
        }
    }

    fn for_stmt(&mut self, s: StmtId, kind: ForKind, body: StmtId) {
        let cont_lbl = if self.stmt_contains_continue(body) && self.stmt_contains_defer(body) {
            Some(self.fresh_tmp("cont"))
        } else {
            None
        };
        match kind {
            ForKind::Range { var, start, end } => {
                let fl = self.sema.for_locals[&s].clone();
                let vty = self.sema.local(fl.var).ty;
                let ct = self.c_type(vty);
                let vname = local_name(&var.name);
                let cur_tmp = self.fresh_tmp("i");
                let end_tmp = self.fresh_tmp("end");
                let st_s = self.expr(start);
                let en_s = self.expr(end);
                self.line("{");
                self.indent += 1;
                self.line(&format!("const {ct} {end_tmp} = {en_s};"));
                self.line(&format!("for ({ct} {cur_tmp} = {st_s}; {cur_tmp} < {end_tmp}; {cur_tmp}++) {{"));
                self.indent += 1;
                self.line(&format!("const {ct} {vname} = {cur_tmp};"));
                self.indent -= 1;
                self.body_with_label(body, true, cont_lbl);
                self.line("}");
                self.indent -= 1;
                self.line("}");
            }
            ForKind::Iter { index, var, by_ptr, iter, .. } => {
                let fl = self.sema.for_locals[&s].clone();
                let vty = self.sema.local(fl.var).ty;
                let vdecl = self.decl(vty, false, &local_name(&var.name));
                let it_ty = self.sema.ty(iter);
                let base_ty = match self.sema.types.get(it_ty) {
                    Type::Ptr { pointee, .. } => *pointee,
                    _ => it_ty,
                };
                let idx_tmp = self.fresh_tmp("idx");
                self.line("{");
                self.indent += 1;
                let (data_expr, len_expr) = match self.sema.types.get(base_ty).clone() {
                    Type::Array { len, .. } => {
                        let arr_s = self.expr(iter);
                        let ptr_tmp = self.fresh_tmp("arr");
                        let elem_ty = match self.sema.types.get(base_ty) {
                            Type::Array { elem, .. } => *elem,
                            _ => TypePool::ERROR,
                        };
                        let elem_c = self.c_type(elem_ty);
                        let is_mut_ptr = matches!(self.sema.types.get(vty), Type::Ptr { mutable: true, .. });
                        let qual = if is_mut_ptr { "" } else { "const " };
                        let arrow = if self.sema.types.is_ptr(it_ty) { "->" } else { "." };
                        self.line(&format!("{qual}{elem_c}* const {ptr_tmp} = ({arr_s}){arrow}data;"));
                        (ptr_tmp, len.to_string())
                    }
                    Type::Slice { .. } | Type::String => {
                        let sl_s = self.expr(iter);
                        let sl_tmp = self.fresh_tmp("sl");
                        let sl_c = self.c_type(base_ty);
                        let deref = if self.sema.types.is_ptr(it_ty) { format!("*({sl_s})") } else { sl_s };
                        self.line(&format!("const {sl_c} {sl_tmp} = {deref};"));
                        (format!("{sl_tmp}.ptr"), format!("{sl_tmp}.len"))
                    }
                    _ => ("nullptr".into(), "0".into()),
                };
                self.line(&format!("for (size_t {idx_tmp} = 0; {idx_tmp} < {len_expr}; {idx_tmp}++) {{"));
                self.indent += 1;
                if let Some(idx_ident) = index {
                    self.line(&format!("const size_t {} = {idx_tmp};", local_name(&idx_ident.name)));
                }
                if by_ptr {
                    self.line(&format!("{vdecl} = &{data_expr}[{idx_tmp}];"));
                } else {
                    self.line(&format!("{vdecl} = {data_expr}[{idx_tmp}];"));
                }
                self.indent -= 1;
                self.body_with_label(body, true, cont_lbl);
                self.line("}");
                self.indent -= 1;
                self.line("}");
            }
            ForKind::CStyle { init, cond, step } => {
                let init_s = match init {
                    Some(st) => match &self.ast.stmt(st).kind {
                        StmtKind::Var { binding, init } => {
                            let l = self.sema.stmt_local[&st];
                            let info = self.sema.local(l);
                            let decl = self.decl(info.ty, binding.mutable, &local_name(&binding.name.name));
                            let ty = info.ty;
                            let val = init.map(|i| self.init_expr(i)).unwrap_or_else(|| self.zero_init(ty));
                            format!("{decl} = {val}")
                        }
                        StmtKind::Expr(e) => self.expr(*e),
                        _ => String::new(),
                    },
                    None => String::new(),
                };
                let cond_s = cond.map(|c| self.expr(c)).unwrap_or_default();
                let step_s = step.map(|e| self.expr(e)).unwrap_or_default();
                self.line(&format!("for ({init_s}; {cond_s}; {step_s}) {{"));
                self.body_with_label(body, true, cont_lbl);
                self.line("}");
            }
        }
    }

    fn match_stmt(&mut self, s: StmtId, scrutinee: ExprId, arms: &[MatchArm]) {
        let st = self.sema.ty(scrutinee);
        let by_ptr = self.sema.types.is_ptr(st);
        let target_ty = match self.sema.types.get(st) {
            Type::Ptr { pointee, .. } => *pointee,
            _ => st,
        };
        let bound_arms = self.sema.match_arms.get(&s).cloned().unwrap_or_default();
        let scr_tmp = self.fresh_tmp("match");
        let scr_s = self.expr(scrutinee);
        self.line("{");
        self.indent += 1;
        if by_ptr {
            let decl = self.decl(st, false, &scr_tmp);
            self.line(&format!("{decl} = {scr_s};"));
        } else {
            let decl = self.decl(target_ty, false, &scr_tmp);
            self.line(&format!("{decl} = {scr_s};"));
        }
        let arrow = if by_ptr { "->" } else { "." };

        if target_ty == TypePool::STRING {
            for (idx, (arm, bpat)) in arms.iter().zip(bound_arms.iter()).enumerate() {
                let prefix = if idx == 0 { "if" } else { "} else if" };
                match bpat {
                    BoundPat::Expr(pe) => {
                        let p_s = self.expr(*pe);
                        self.line(&format!("{prefix} (vx_string_eq({scr_tmp}, {p_s})) {{"));
                    }
                    BoundPat::Wildcard => {
                        if idx == 0 {
                            self.line("{");
                        } else {
                            self.line("} else {");
                        }
                    }
                    _ => {}
                }
                self.body(arm.body, false);
            }
            if !arms.is_empty() {
                self.line("}");
            }
        } else {
            let switch_val = match self.sema.types.get(target_ty) {
                Type::Enum(d) if self.sema.enums[d].is_tagged => format!("{scr_tmp}{arrow}tag"),
                _ => scr_tmp.clone(),
            };
            self.line(&format!("switch ({switch_val}) {{"));
            self.indent += 1;
            for (arm, bpat) in arms.iter().zip(bound_arms.iter()) {
                match bpat {
                    BoundPat::Wildcard => {
                        self.line("default: {");
                        self.body(arm.body, false);
                        self.line("    break;");
                        self.line("}");
                    }
                    BoundPat::Expr(pe) => {
                        let p_s = self.expr(*pe);
                        self.line(&format!("case {p_s}: {{"));
                        self.body(arm.body, false);
                        self.line("    break;");
                        self.line("}");
                    }
                    BoundPat::Variant { enum_decl, variant_idx, bindings } => {
                        let einfo = self.sema.enums[enum_decl].clone();
                        let vinfo = &einfo.variants[*variant_idx];
                        self.line(&format!("case {}: {{", vinfo.c_tag));
                        self.indent += 1;
                        for (fname, lid, field_by_ptr) in bindings {
                            let linfo = self.sema.local(*lid);
                            let bdecl = self.decl(linfo.ty, false, &local_name(&linfo.name));
                            let fpath = format!("{scr_tmp}{arrow}data.{}.{}", local_name(&vinfo.name), local_name(fname));
                            if *field_by_ptr {
                                self.line(&format!("{bdecl} = &{fpath};"));
                            } else {
                                self.line(&format!("{bdecl} = {fpath};"));
                            }
                        }
                        self.indent -= 1;
                        self.body(arm.body, false);
                        self.line("    break;");
                        self.line("}");
                    }
                }
            }
            self.indent -= 1;
            self.line("}");
            // An exhaustive switch whose arms all return: gcc does not assume a switch covers every enum
            // value and would warn that a non-void function can reach its end (-Wreturn-type).
            let has_default = bound_arms.iter().any(|b| matches!(b, BoundPat::Wildcard));
            if !has_default && self.ast.always_returns(s) {
                self.line("unreachable();");
            }
        }
        self.indent -= 1;
        self.line("}");
    }

    fn assert_stmt(&mut self, span: Span, cond: ExprId, msg: Option<ExprId>, is_debug: bool) {
        if is_debug && self.release && !self.test_mode {
            return;
        }
        let c = self.expr(cond);
        let msg_s = msg.map(|m| self.expr(m));
        let loc = self.span_loc(span);
        let cond_src = self.span_text(self.ast.expr(cond).span);
        self.line(&format!("if (!({c})) {{"));
        self.indent += 1;
        self.line(&format!(
            "fprintf(stderr, \"assertion failed at %s: %s\\n\", {}, {});",
            c_string(loc.as_bytes()),
            c_string(cond_src.as_bytes())
        ));
        if let Some(m) = msg_s {
            let m_tmp = self.fresh_tmp("msg");
            self.line(&format!("const vx_string {m_tmp} = {m};"));
            self.line(&format!("fprintf(stderr, \"  message: %.*s\\n\", (int){m_tmp}.len, (const char*){m_tmp}.ptr);"));
        }
        if self.in_test {
            self.line("_vx_test_failed = 1;");
            self.ret_stmt(None);
        } else {
            self.line("abort();");
        }
        self.indent -= 1;
        self.line("}");
    }

    fn panic_stmt(&mut self, span: Span, msg: ExprId) {
        let m = self.expr(msg);
        let loc = self.span_loc(span);
        let m_tmp = self.fresh_tmp("msg");
        self.line("{");
        self.indent += 1;
        self.line(&format!("const vx_string {m_tmp} = {m};"));
        self.line(&format!(
            "fprintf(stderr, \"vex panic at %s: %.*s\\n\", {}, (int){m_tmp}.len, (const char*){m_tmp}.ptr);",
            c_string(loc.as_bytes())
        ));
        self.line("abort();");
        self.indent -= 1;
        self.line("}");
    }

    fn assert_eq_stmt(&mut self, span: Span, lhs: ExprId, rhs: ExprId) {
        let lt = self.sema.ty(lhs);
        let l_s = self.expr(lhs);
        let r_s = self.expr(rhs);
        let l_tmp = self.fresh_tmp("lhs");
        let r_tmp = self.fresh_tmp("rhs");
        let loc = self.span_loc(span);
        let l_src = self.span_text(self.ast.expr(lhs).span);
        let r_src = self.span_text(self.ast.expr(rhs).span);
        self.line("{");
        self.indent += 1;
        let ldecl = self.decl(lt, false, &l_tmp);
        let rdecl = self.decl(lt, false, &r_tmp);
        self.line(&format!("{ldecl} = {l_s};"));
        self.line(&format!("{rdecl} = {r_s};"));
        let neq = if lt == TypePool::STRING {
            format!("!vx_string_eq({l_tmp}, {r_tmp})")
        } else if let Type::Struct(d) = self.sema.types.get(lt) {
            format!("!vx_eq_{}({l_tmp}, {r_tmp})", self.sema.structs[d].c_name)
        } else {
            format!("{l_tmp} != {r_tmp}")
        };
        self.line(&format!("if ({neq}) {{"));
        self.indent += 1;
        self.line(&format!(
            "fprintf(stderr, \"assertion `%s == %s` failed at %s\\n\", {}, {}, {});",
            c_string(l_src.as_bytes()),
            c_string(r_src.as_bytes()),
            c_string(loc.as_bytes())
        ));
        match self.sema.types.get(self.sema.underlying(lt)) {
            Type::String => {
                self.line(&format!(
                    "fprintf(stderr, \"  left: \\\"%.*s\\\"\\n right: \\\"%.*s\\\"\\n\", (int){l_tmp}.len, (const char*){l_tmp}.ptr, (int){r_tmp}.len, (const char*){r_tmp}.ptr);"
                ));
            }
            Type::Struct(_) => {
                self.line("fprintf(stderr, \"  values differ\\n\");");
            }
            Type::Bool => {
                self.line(&format!(
                    "fprintf(stderr, \"  left: %s\\n right: %s\\n\", {l_tmp} ? \"true\" : \"false\", {r_tmp} ? \"true\" : \"false\");"
                ));
            }
            Type::F32 | Type::F64 => {
                self.line(&format!(
                    "fprintf(stderr, \"  left: %g\\n right: %g\\n\", (double){l_tmp}, (double){r_tmp});"
                ));
            }
            Type::Ptr { .. } | Type::Null => {
                self.line(&format!(
                    "fprintf(stderr, \"  left: %p\\n right: %p\\n\", (const void*){l_tmp}, (const void*){r_tmp});"
                ));
            }
            Type::Int(k) if !k.signed() => {
                self.line(&format!(
                    "fprintf(stderr, \"  left: %llu\\n right: %llu\\n\", (unsigned long long){l_tmp}, (unsigned long long){r_tmp});"
                ));
            }
            _ => {
                self.line(&format!(
                    "fprintf(stderr, \"  left: %lld\\n right: %lld\\n\", (long long){l_tmp}, (long long){r_tmp});"
                ));
            }
        }
        if self.in_test {
            self.line("_vx_test_failed = 1;");
            self.ret_stmt(None);
        } else {
            self.line("abort();");
        }
        self.indent -= 1;
        self.line("}");
        self.indent -= 1;
        self.line("}");
    }

    fn prec(&self, e: ExprId) -> u8 {
        match &self.ast.expr(e).kind {
            ExprKind::Unary { .. } | ExprKind::AddrOf { .. } | ExprKind::Cast { .. } => 15,
            ExprKind::Binary { op, .. } => bin_prec(*op),
            ExprKind::Coalesce { .. } => 3,
            ExprKind::Assign { .. } => 2,
            _ => 16,
        }
    }

    fn wrap(&mut self, e: ExprId, min: u8) -> String {
        let s = self.expr(e);
        if self.prec(e) < min { format!("({s})") } else { s }
    }

    fn operand(&mut self, parent: BinOp, child: ExprId, right: bool) -> String {
        let p = bin_prec(parent);
        // An integer literal typed wider than C `int` (or unsigned) must carry that type into the
        // C expression: `i64 x = 1 << 40;` would otherwise shift a 32-bit `int` (UB).
        // Comparisons need no cast: C converts to the wider operand before comparing.
        if !parent.is_logical()
            && !parent.is_comparison()
            && let ExprKind::Int(_) = self.ast.expr(child).kind
            && let Type::Int(k) = self.sema.types.get(self.sema.underlying(self.sema.ty(child)))
            && matches!(k, IntKind::I64 | IntKind::U32 | IntKind::U64 | IntKind::Isize | IntKind::Usize)
            && !self.sema.coercions.contains_key(&child)
        {
            let t = self.c_type(self.sema.ty(child));
            let lit = self.expr(child);
            return format!("({t}){lit}");
        }
        let s = self.expr(child);
        let needs = match &self.ast.expr(child).kind {
            ExprKind::Binary { op, .. } => {
                let cp = bin_prec(*op);
                cp < p
                    || (right && cp == p)
                    || (*op != parent && (parent.is_bitwise() || op.is_bitwise() || (parent.is_logical() && op.is_logical()) || (parent.is_comparison() && op.is_comparison())))
            }
            _ => self.prec(child) < p,
        };
        if needs { format!("({s})") } else { s }
    }

    /// The integer kind when `lhs op rhs` is a division or remainder that needs the checked `vx_div_*` /
    /// `vx_rem_*` helpers: not in a constant initializer, and not by a literal that can neither be zero nor
    /// overflow (`-1` for signed types).
    fn checked_int_op(&self, op: BinOp, lhs: ExprId, rhs: ExprId) -> Option<IntKind> {
        if !matches!(op, BinOp::Div | BinOp::Rem) || self.const_ctx {
            return None;
        }
        let Type::Int(k) = self.sema.types.get(self.sema.underlying(self.sema.ty(lhs))) else { return None };
        match self.lit_int(rhs) {
            Some(c) if c != 0 && !(k.signed() && c == -1) => None,
            _ => Some(*k),
        }
    }

    /// The mask for the count of a shift of an integer: the count is taken modulo the width the shift is
    /// done in (C promotes types narrower than `int` to 32 bits, so `u8 >> 8` stays 0 as in C). `None`
    /// when the count is a literal below that width.
    fn shift_mask(&self, op: BinOp, lhs: ExprId, rhs: ExprId) -> Option<String> {
        if !matches!(op, BinOp::Shl | BinOp::Shr) {
            return None;
        }
        let Type::Int(k) = self.sema.types.get(self.sema.underlying(self.sema.ty(lhs))) else { return None };
        // isize/usize are 32 bits wide on 32-bit targets.
        let bits = if matches!(k, IntKind::Isize | IntKind::Usize) { 32 } else { k.bits().max(32) };
        if matches!(self.lit_int(rhs), Some(c) if (0..bits as i128).contains(&c)) {
            return None;
        }
        Some(if matches!(k, IntKind::Isize | IntKind::Usize) { "(sizeof(size_t) * 8 - 1)".into() } else { (bits - 1).to_string() })
    }

    /// The value of an integer literal, possibly negated or cast.
    fn lit_int(&self, e: ExprId) -> Option<i128> {
        match &self.ast.expr(e).kind {
            ExprKind::Int(v) => Some(*v as i128),
            ExprKind::Char(c) => Some(*c as i128),
            ExprKind::Unary { op: UnOp::Neg, operand } => self.lit_int(*operand).map(|v| -v),
            ExprKind::Cast { expr: inner, .. } => self.lit_int(*inner),
            _ => None,
        }
    }

    /// A lane of a SIMD vector (`v[i]`), which C cannot take the address of.
    fn is_simd_lane(&self, e: ExprId) -> bool {
        matches!(&self.ast.expr(e).kind, ExprKind::Index { base, .. } if matches!(self.sema.types.get(self.sema.ty(*base)), Type::Simd { .. }))
    }

    fn is_simple(&self, e: ExprId) -> bool {
        match &self.ast.expr(e).kind {
            ExprKind::Ident(_) => true,
            ExprKind::Field { base, .. } => self.is_simple(*base),
            _ => false,
        }
    }

    fn init_expr(&mut self, e: ExprId) -> String {
        if let Some(Coercion::ArrayToSlice { .. }) = self.sema.coercions.get(&e) {
            return self.expr(e);
        }
        match &self.ast.expr(e).kind {
            ExprKind::StructLit { fields, .. } if !matches!(self.sema.expr_res[e.idx()], Res::EnumVariant(_, _)) => {
                if fields.is_empty() {
                    "{}".into()
                } else {
                    let parts: Vec<String> = fields.iter().map(|(n, v)| format!(".{} = {}", local_name(&n.name), self.init_expr(*v))).collect();
                    format!("{{ {} }}", parts.join(", "))
                }
            }
            ExprKind::ArrayLit(elems) => {
                if elems.is_empty() {
                    "{}".into()
                } else {
                    let parts: Vec<String> = elems.iter().map(|v| self.init_expr(*v)).collect();
                    format!("{{ .data = {{ {} }} }}", parts.join(", "))
                }
            }
            _ => self.expr(e),
        }
    }

    fn expr(&mut self, e: ExprId) -> String {
        if let Some(c_ty) = self.sema.c_fn_casts.get(&e).cloned() {
            let inner = self.expr_uncoerced(e);
            return format!("({c_ty})({inner})");
        }
        match self.sema.coercions.get(&e).copied() {
            Some(Coercion::ArrayToSlice { mutable }) => self.emit_array_to_slice(e, mutable),
            Some(Coercion::MutSliceToSlice) => {
                let elem = match self.sema.types.get(self.sema.ty(e)) {
                    Type::Slice { elem, .. } => *elem,
                    _ => TypePool::ERROR,
                };
                let ro = self.slice_type(elem, false).unwrap_or(TypePool::ERROR);
                let inner = self.expr_uncoerced(e);
                format!("{}_from_mut({inner})", self.c_type(ro))
            }
            Some(Coercion::ToIface { iface, strukt }) => {
                let ic = self.sema.ifaces[&iface].c_name.clone();
                let sc = self.sema.structs[&strukt].c_name.clone();
                let inner = self.expr_uncoerced(e);
                let body = format!("{{ .instance = (void*)({inner}), .vtable = &{sc}__{ic}__vtable }}");
                if self.const_ctx { body } else { format!("({ic}){body}") }
            }
            _ => self.expr_uncoerced(e),
        }
    }

    fn is_iface(&self, t: TypeId) -> bool {
        matches!(self.sema.types.get(t), Type::Iface { .. })
    }

    /// The interned slice type `T[]` / `mut T[]` for `elem`, if the program uses it.
    fn slice_type(&self, elem: TypeId, mutable: bool) -> Option<TypeId> {
        self.sema.types.types.iter().position(|t| *t == (Type::Slice { elem, mutable })).map(|i| TypeId(i as u32))
    }

    fn emit_array_to_slice(&mut self, e: ExprId, mutable: bool) -> String {
        let ex = self.ast.expr(e).clone();
        let (arr_expr, elem_ty, len) = match &ex.kind {
            ExprKind::AddrOf { operand, .. } => match self.sema.types.get(self.sema.ty(*operand)).clone() {
                Type::Array { elem, len } => (*operand, elem, len),
                _ => (e, TypePool::ERROR, 0),
            },
            _ => match self.sema.types.get(self.sema.ty(e)).clone() {
                Type::Array { elem, len } => (e, elem, len),
                _ => (e, TypePool::ERROR, 0),
            },
        };
        let slice_ty = self.slice_type(elem_ty, mutable).unwrap_or(TypePool::ERROR);
        let sc = self.c_type(slice_ty);
        if let ExprKind::ArrayLit(elems) = self.ast.expr(arr_expr).kind.clone() {
            if elems.is_empty() {
                return if self.const_ctx {
                    "{ .ptr = NULL, .len = 0 }".into()
                } else {
                    format!("({sc}){{ .ptr = NULL, .len = 0 }}")
                };
            }
            let ec = self.c_type(elem_ty);
            let qual = if mutable { "" } else { " const" };
            let parts: Vec<String> = elems.iter().map(|v| self.expr(*v)).collect();
            let ptr = format!("({ec}{qual}[]){{ {} }}", parts.join(", "));
            return if self.const_ctx {
                format!("{{ .ptr = {ptr}, .len = {len} }}")
            } else {
                format!("({sc}){{ .ptr = {ptr}, .len = {len} }}")
            };
        }
        let base_s = self.expr_uncoerced(arr_expr);
        format!("({sc}){{ .ptr = ({base_s}).data, .len = {len} }}")
    }

    fn expr_uncoerced(&mut self, e: ExprId) -> String {
        let ex = self.ast.expr(e).clone();
        let t = self.sema.ty(e);
        match &ex.kind {
            ExprKind::Int(v) => {
                let ut = self.sema.underlying(t);
                if self.sema.types.is_float(ut) {
                    let suffix = if matches!(self.sema.types.get(ut), Type::F32) { "f" } else { "" };
                    format!("{v}.0{suffix}")
                } else if *v > i64::MAX as u64 {
                    format!("{v}ULL")
                } else {
                    v.to_string()
                }
            }
            ExprKind::Float(v) => {
                let mut s = format!("{v:?}");
                if !s.contains(['.', 'e', 'E', 'n', 'N']) {
                    s.push_str(".0");
                }
                if matches!(self.sema.types.get(self.sema.underlying(t)), Type::F32) {
                    s.push('f');
                }
                s
            }
            ExprKind::Char(c) => c_char(*c),
            ExprKind::Bool(b) => b.to_string(),
            ExprKind::Null if self.is_iface(t) => {
                if self.const_ctx { "{}".into() } else { format!("({}){{}}", self.c_type(t)) }
            }
            ExprKind::Null => "nullptr".into(),
            ExprKind::Schema { .. } => match self.sema.reflects.get(&e).cloned() {
                Some(Reflect::Schema(idx)) => self.schema_value(idx, t),
                _ => format!("({}){{}}", self.c_type(t)),
            },
            ExprKind::Collect { .. } | ExprKind::Fields { .. } => {
                let (name, n) = match self.sema.reflects.get(&e).cloned() {
                    Some(Reflect::Collect { attr }) => self.collect_array(attr),
                    Some(Reflect::Fields { strukt, attr }) => self.fields_array(strukt, attr),
                    _ => (String::new(), 0),
                };
                let ptr = if n == 0 { "nullptr".to_string() } else { name };
                format!("({}){{ .ptr = {ptr}, .len = {n} }}", self.c_type(t))
            }
            ExprKind::Embed { .. } => {
                let (ptr, len) = match self.sema.embed_uses.get(&e) {
                    Some(EmbedUse::File { file, .. }) => (format!("vx_embed_{file}"), self.sema.embeds.files[*file].len as usize),
                    Some(EmbedUse::Dir(d)) if !self.sema.embeds.dirs[*d].is_empty() => (format!("vx_embed_dir_{d}"), self.sema.embeds.dirs[*d].len()),
                    _ => ("nullptr".into(), 0),
                };
                if self.const_ctx {
                    format!("{{ .ptr = {ptr}, .len = {len} }}")
                } else {
                    format!("({}){{ .ptr = {ptr}, .len = {len} }}", self.c_type(t))
                }
            }
            ExprKind::Str(bytes) => {
                if self.sema.coercions.get(&e) == Some(&Coercion::StrLitToCStr) {
                    c_string(bytes)
                } else if self.const_ctx {
                    format!("{{ (const uint8_t*){}, {} }}", c_string(bytes), bytes.len())
                } else {
                    format!("VX_STR({})", c_string(bytes))
                }
            }
            ExprKind::Ident(name) => match &self.sema.expr_res[e.idx()] {
                Res::Global(g) => self.sema.global(*g).c_name.clone(),
                Res::Func(f) => self.sema.func(*f).c_name.clone(),
                Res::Local(l) => self.local_override.get(l).cloned().unwrap_or_else(|| local_name(name)),
                _ => local_name(name),
            },
            ExprKind::Spawn { call } => self.spawn_expr(e, *call, false),
            ExprKind::Field { base, name } => match &self.sema.expr_res[e.idx()] {
                Res::Ctx(i) => self.ctx_field_expr(*i),
                Res::Global(g) => self.sema.global(*g).c_name.clone(),
                Res::Func(f) => self.sema.func(*f).c_name.clone(),
                Res::CValue(n) => n.clone(),
                Res::CppValue(idx) => format!("{}()", self.sema.cpp_shims[*idx].c_name),
                Res::EnumVariant(ed, vidx) => {
                    let einfo = &self.sema.enums[ed];
                    let vinfo = &einfo.variants[*vidx];
                    if einfo.is_tagged {
                        let body = format!("{{ .tag = {} }}", vinfo.c_tag);
                        if self.const_ctx { body } else { format!("({}){body}", einfo.c_name) }
                    } else {
                        vinfo.c_tag.clone()
                    }
                }
                _ => {
                    let bt = self.sema.ty(*base);
                    let target = match self.sema.types.get(bt) {
                        Type::Ptr { pointee, .. } => *pointee,
                        _ => bt,
                    };
                    if let Type::Simd { lanes, .. } = self.sema.types.get(target)
                        && name.name == "len"
                    {
                        return format!("((size_t){lanes})");
                    }
                    if let Type::Array { len, .. } = self.sema.types.get(target) {
                        if name.name == "len" {
                            return format!("((size_t){len})");
                        } else if name.name == "ptr" {
                            let b = self.wrap(*base, 16);
                            let arrow = if self.sema.types.is_ptr(bt) { "->" } else { "." };
                            return format!("{b}{arrow}data");
                        }
                    }
                    let b = self.wrap(*base, 16);
                    let arrow = if self.sema.types.is_ptr(bt) { "->" } else { "." };
                    format!("{b}{arrow}{}", local_name(&name.name))
                }
            },
            ExprKind::Index { base, index } => {
                let bt = self.sema.ty(*base);
                let target = match self.sema.types.get(bt) {
                    Type::Ptr { pointee, .. } => *pointee,
                    _ => bt,
                };
                let b = self.wrap(*base, 16);
                let i = self.expr(*index);
                let arrow = if self.sema.types.is_ptr(bt) { "->" } else { "." };
                match self.sema.types.get(target) {
                    Type::String => format!("vx_string_at({b}, {i})"),
                    Type::Array { len, .. } => format!("{b}{arrow}data[vx_bounds_check({i}, {len}, \"array index out of bounds\")]"),
                    Type::Slice { .. } => format!("{b}{arrow}ptr[vx_bounds_check({i}, {b}{arrow}len, \"slice index out of bounds\")]"),
                    Type::Simd { lanes, .. } => {
                        let base_expr = if self.sema.types.is_ptr(bt) { format!("(*{b})") } else { b };
                        format!("{base_expr}[vx_bounds_check({i}, {lanes}, \"simd index out of bounds\")]")
                    }
                    _ => format!("{b}[{i}]"),
                }
            }
            ExprKind::Slice { base, start, end } => {
                let bt = self.sema.ty(*base);
                let b = self.wrap(*base, 16);
                let lo = self.expr(*start);
                let hi = self.expr(*end);
                let sc = self.c_type(t);
                match self.sema.types.get(bt) {
                    Type::Array { len, .. } => {
                        format!("(vx_slice_check({lo}, {hi}, {len}), ({sc}){{ .ptr = &{b}.data[{lo}], .len = (size_t)({hi}) - (size_t)({lo}) }})")
                    }
                    Type::Slice { .. } | Type::String => {
                        format!("(vx_slice_check({lo}, {hi}, {b}.len), ({sc}){{ .ptr = &{b}.ptr[{lo}], .len = (size_t)({hi}) - (size_t)({lo}) }})")
                    }
                    _ => "{}".into(),
                }
            }
            ExprKind::ArrayLit(elems) => {
                let body = if elems.is_empty() {
                    "{}".to_string()
                } else {
                    let parts: Vec<String> = elems.iter().map(|v| self.expr(*v)).collect();
                    format!("{{ .data = {{ {} }} }}", parts.join(", "))
                };
                if self.const_ctx { body } else { format!("({}){body}", self.c_type(t)) }
            }
            ExprKind::Call { callee, args, .. } => {
                if let Some(bc) = self.sema.builtin_calls.get(&e).copied() {
                    return self.emit_builtin_call(e, bc, *callee, args);
                }
                if let Some(&(idx, adjust)) = self.sema.cpp_calls.get(&e) {
                    let item = &self.sema.cpp_shims[idx];
                    let mut parts = Vec::new();
                    if matches!(item.kind, crate::cpp_shim::CppShimKind::Method { .. } | crate::cpp_shim::CppShimKind::Dtor { .. }) {
                        let ExprKind::Field { base: recv, .. } = self.ast.expr(*callee).kind else { unreachable!() };
                        let r = match adjust {
                            RecvAdjust::None => self.expr(recv),
                            RecvAdjust::AddrOf | RecvAdjust::AddrOfMut => self.recv_addr(recv),
                            RecvAdjust::Deref => format!("*{}", self.wrap(recv, 15)),
                        };
                        parts.push(r);
                    }
                    for a in args {
                        parts.push(self.expr(*a));
                    }
                    return format!("{}({})", item.c_name, parts.join(", "));
                }
                let mut parts = Vec::new();
                if let Some((iface, idx)) = self.sema.iface_calls.get(&e).copied() {
                    let ExprKind::Field { base: recv, .. } = self.ast.expr(*callee).kind else { unreachable!() };
                    let info = &self.sema.ifaces[&iface];
                    let fname = format!("{}__{}", info.c_name, info.methods[idx].name);
                    let r = if self.sema.types.is_ptr(self.sema.ty(recv)) { format!("*{}", self.wrap(recv, 15)) } else { self.expr(recv) };
                    parts.push(r);
                    for a in args {
                        parts.push(self.expr(*a));
                    }
                    return format!("{fname}({})", parts.join(", "));
                }
                let name = if let Some(mc) = self.sema.method_calls.get(&e).copied() {
                    let ExprKind::Field { base: recv, .. } = self.ast.expr(*callee).kind else { unreachable!() };
                    let r = match mc.adjust {
                        RecvAdjust::None => self.expr(recv),
                        RecvAdjust::AddrOf | RecvAdjust::AddrOfMut => self.recv_addr(recv),
                        RecvAdjust::Deref => format!("*{}", self.wrap(recv, 15)),
                    };
                    parts.push(r);
                    self.sema.func(mc.func).c_name.clone()
                } else {
                    match &self.sema.expr_res[callee.idx()] {
                        Res::Func(f) => self.sema.func(*f).c_name.clone(),
                        _ => self.wrap(*callee, 16),
                    }
                };
                for a in args {
                    parts.push(self.expr(*a));
                }
                format!("{name}({})", parts.join(", "))
            }
            ExprKind::Unary { op, operand } => {
                let sym = match op {
                    UnOp::Neg => "-",
                    UnOp::Not => "!",
                    UnOp::BitNot => "~",
                    UnOp::Deref => "*",
                };
                let o = self.wrap(*operand, 15);
                if o.starts_with(sym) { format!("{sym}({o})") } else { format!("{sym}{o}") }
            }
            ExprKind::AddrOf { operand, .. } => {
                let o = self.wrap(*operand, 15);
                if o.starts_with('&') { format!("&({o})") } else { format!("&{o}") }
            }
            ExprKind::Binary { op, lhs, rhs } => {
                if matches!(op, BinOp::Eq | BinOp::Ne) && (self.is_iface(self.sema.ty(*lhs)) || self.is_iface(self.sema.ty(*rhs))) {
                    let side = if self.is_iface(self.sema.ty(*lhs)) { *lhs } else { *rhs };
                    let v = self.wrap(side, 16);
                    return format!("{v}.instance {} nullptr", op.symbol());
                }
                if self.sema.ty(*lhs) == TypePool::STRING && matches!(op, BinOp::Eq | BinOp::Ne) {
                    let l = self.expr(*lhs);
                    let r = self.expr(*rhs);
                    if *op == BinOp::Eq {
                        return format!("vx_string_eq({l}, {r})");
                    } else {
                        return format!("(!vx_string_eq({l}, {r}))");
                    }
                }
                if let Type::Struct(d) = self.sema.types.get(self.sema.ty(*lhs))
                    && matches!(op, BinOp::Eq | BinOp::Ne)
                {
                    let c = &self.sema.structs[d].c_name;
                    let l = self.expr(*lhs);
                    let r = self.expr(*rhs);
                    if *op == BinOp::Eq {
                        return format!("vx_eq_{c}({l}, {r})");
                    } else {
                        return format!("(!vx_eq_{c}({l}, {r}))");
                    }
                }
                if let Some(k) = self.checked_int_op(*op, *lhs, *rhs) {
                    let fname = if *op == BinOp::Div { "div" } else { "rem" };
                    let l = self.expr(*lhs);
                    let r = self.expr(*rhs);
                    return format!("vx_{fname}_{}({l}, {r})", int_suffix(k));
                }
                let l = self.operand(*op, *lhs, false);
                let r = self.operand(*op, *rhs, true);
                if let Some(mask) = self.shift_mask(*op, *lhs, *rhs) {
                    return format!("{l} {} ({} & {mask})", op.symbol(), self.wrap(*rhs, 14));
                }
                format!("{l} {} {r}", op.symbol())
            }
            ExprKind::Assign { op: Some(op), target, value } if let Some(k) = self.checked_int_op(*op, *target, *value) => {
                // `t /= v` → `t = vx_div_T(t, v)` for a plain place; other places are evaluated once, through
                // `vx_div_set_T(&t, v)`.
                let fname = if *op == BinOp::Div { "div" } else { "rem" };
                let v = self.expr(*value);
                if self.is_simple(*target) {
                    let t = self.expr(*target);
                    format!("{t} = vx_{fname}_{}({t}, {v})", int_suffix(k))
                } else if self.is_simd_lane(*target) {
                    // SIMD lanes have no address; the place is evaluated twice.
                    let t = self.expr(*target);
                    format!("{t} = vx_{fname}_{}({t}, {v})", int_suffix(k))
                } else {
                    let t = self.wrap(*target, 15);
                    format!("vx_{fname}_set_{}(&{t}, {v})", int_suffix(k))
                }
            }
            ExprKind::Assign { op, target, value } => {
                let t = self.expr(*target);
                let v = self.wrap(*value, 2);
                let sym = op.map(|o| o.symbol()).unwrap_or("");
                if let Some(op) = op
                    && let Some(mask) = self.shift_mask(*op, *target, *value)
                {
                    let v = self.wrap(*value, 14);
                    return format!("{t} {sym}= {v} & {mask}");
                }
                format!("{t} {sym}= {v}")
            }
            ExprKind::Cast { expr, .. } => {
                let inner = self.wrap(*expr, 15);
                // pointer → usize/isize goes through uintptr_t/intptr_t so it is warning-free on every target.
                if self.sema.types.is_ptr(self.sema.ty(*expr)) && !self.sema.types.is_ptr(t) {
                    let via = if matches!(self.sema.types.get(self.sema.underlying(t)), Type::Int(IntKind::Isize)) { "intptr_t" } else { "uintptr_t" };
                    return format!("({})({via}){inner}", self.c_type(t));
                }
                // float → integer saturates through `vx_f2i_*` (out-of-range casts are UB in C); constant
                // initializers keep the plain cast, which the C compiler folds and range-checks.
                if !self.const_ctx
                    && matches!(self.sema.types.get(self.sema.underlying(self.sema.ty(*expr))), Type::F32 | Type::F64)
                    && let Type::Int(k) = self.sema.types.get(self.sema.underlying(t))
                {
                    return format!("vx_f2i_{}({})", int_suffix(*k), self.expr(*expr));
                }
                format!("({}){inner}", self.c_type(t))
            }
            ExprKind::TypeLayout { ty, kind } => {
                let ct = self.sema.type_expr_ty.get(ty).map(|&ty| self.c_type(ty)).unwrap_or_else(|| "char".into());
                let op = if *kind == LayoutKind::Size { "sizeof" } else { "alignof" };
                format!("{op}({ct})")
            }
            ExprKind::PtrSlice { ptr, len } => {
                let p = self.expr(*ptr);
                let n = self.expr(*len);
                format!("({}){{ .ptr = {p}, .len = (size_t)({n}) }}", self.c_type(t))
            }
            ExprKind::StructLit { fields, .. } => {
                if let Res::EnumVariant(ed, vidx) = self.sema.expr_res[e.idx()] {
                    let einfo = &self.sema.enums[&ed];
                    let vinfo = &einfo.variants[vidx];
                    let parts: Vec<String> = fields.iter().map(|(n, v)| format!(".{} = {}", local_name(&n.name), self.expr(*v))).collect();
                    let body = if parts.is_empty() {
                        format!("{{ .tag = {} }}", vinfo.c_tag)
                    } else {
                        format!("{{ .tag = {}, .data.{} = {{ {} }} }}", vinfo.c_tag, local_name(&vinfo.name), parts.join(", "))
                    };
                    return if self.const_ctx { body } else { format!("({}){body}", einfo.c_name) };
                }
                let parts: Vec<String> = fields.iter().map(|(n, v)| format!(".{} = {}", local_name(&n.name), self.expr(*v))).collect();
                let body = if parts.is_empty() { "{}".to_string() } else { format!("{{ {} }}", parts.join(", ")) };
                if self.const_ctx { body } else { format!("({}){body}", self.c_type(t)) }
            }
            ExprKind::Try { operand } => self.try_expr(*operand),
            ExprKind::Catch { operand, handler, .. } => self.catch_expr(e, *operand, *handler),
            ExprKind::Coalesce { lhs, rhs } if let Some(shape) = self.sema.try_shape(self.ast, self.sema.ty(*lhs)) => self.coalesce_value(e, *lhs, *rhs, &shape),
            ExprKind::Coalesce { lhs, rhs } if self.is_iface(self.sema.ty(*lhs)) => {
                let ic = self.c_type(self.sema.ty(*lhs));
                if self.is_simple(*lhs) {
                    let l = self.expr(*lhs);
                    let r = self.wrap(*rhs, 3);
                    format!("{l}.instance != nullptr ? {l} : {r}")
                } else {
                    let l = self.expr(*lhs);
                    let r = self.expr(*rhs);
                    format!("{ic}__or({l}, {r})")
                }
            }
            ExprKind::Coalesce { lhs, rhs } => {
                let r = self.wrap(*rhs, 3);
                if self.is_simple(*lhs) {
                    let l = self.expr(*lhs);
                    format!("{l} ? {l} : {r}")
                } else {
                    let l = self.wrap(*lhs, 4);
                    format!("{l} ?: {r}")
                }
            }
            ExprKind::Error => "nullptr".into(),
        }
    }

    /// `&recv` for a method receiver; a temporary (a call result, ...) gets block-lifetime storage as the
    /// C compound literal `(T[1]){ recv }`, which decays to a pointer to it (the analyzer allows this only
    /// when the result cannot point into it).
    fn recv_addr(&mut self, recv: ExprId) -> String {
        if self.is_temporary(recv) {
            let ty = self.c_type(self.sema.ty(recv));
            format!("({ty}[1]){{ {} }}", self.expr(recv))
        } else {
            format!("&{}", self.wrap(recv, 15))
        }
    }

    /// An expression without a storage location in C (`&` cannot be applied to it).
    fn is_temporary(&self, e: ExprId) -> bool {
        match &self.ast.expr(e).kind {
            ExprKind::Ident(_) | ExprKind::StructLit { .. } | ExprKind::Unary { op: UnOp::Deref, .. } => false,
            ExprKind::Field { base, .. } | ExprKind::Index { base, .. } => !self.sema.types.is_ptr(self.sema.ty(*base)) && self.is_temporary(*base),
            _ => true,
        }
    }

    fn recv_ptr(&mut self, recv: ExprId) -> String {
        if self.sema.types.is_ptr(self.sema.ty(recv)) {
            self.expr(recv)
        } else {
            format!("&{}", self.wrap(recv, 15))
        }
    }

    fn emit_builtin_call(&mut self, e: ExprId, bc: BuiltinCall, callee: ExprId, args: &[ExprId]) -> String {
        if let Some(s) = self.simd_builtin(e, bc, callee, args) {
            return s;
        }
        let ExprKind::Field { base: recv, .. } = self.ast.expr(callee).kind else { unreachable!() };
        if let Some(s) = self.concurrency_builtin(e, bc, recv, args) {
            return s;
        }
        match bc {
            BuiltinCall::ArenaCreate => format!("vx_arena_create({})", self.expr(args[0])),
            BuiltinCall::ArenaAlloc(elem) => {
                let r = self.recv_ptr(recv);
                let ec = self.c_type(elem);
                format!("({ec}*)vx_arena_alloc({r}, sizeof({ec}), alignof({ec}))")
            }
            BuiltinCall::ArenaAllocSlice(elem) => {
                let r = self.recv_ptr(recv);
                let ec = self.c_type(elem);
                let sc = self.c_type(self.sema.ty(e));
                let n = self.expr(args[0]);
                format!("({sc}){{ .ptr = ({ec}*)vx_arena_alloc({r}, (size_t)({n}) * sizeof({ec}), alignof({ec})), .len = (size_t)({n}) }}")
            }
            BuiltinCall::ArenaReset => format!("vx_arena_reset({})", self.recv_ptr(recv)),
            BuiltinCall::ArenaDestroy => format!("vx_arena_destroy({})", self.recv_ptr(recv)),
            BuiltinCall::StringFormat => {
                let parts: Vec<String> = args.iter().map(|a| self.expr(*a)).collect();
                format!("vx_string_format({})", parts.join(", "))
            }
            _ => unreachable!("handled by concurrency_builtin"),
        }
    }
}

/// Suffix of the `vx_div_*` / `vx_rem_*` prelude helpers for an integer kind.
fn int_suffix(k: IntKind) -> &'static str {
    match k {
        IntKind::I32 => "i32",
        _ => k.vex_name(),
    }
}

fn bin_prec(op: BinOp) -> u8 {
    match op {
        BinOp::Mul | BinOp::Div | BinOp::Rem => 13,
        BinOp::Add | BinOp::Sub => 12,
        BinOp::Shl | BinOp::Shr => 11,
        BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => 10,
        BinOp::Eq | BinOp::Ne => 9,
        BinOp::BitAnd => 8,
        BinOp::BitXor => 7,
        BinOp::BitOr => 6,
        BinOp::And => 5,
        BinOp::Or => 4,
    }
}
