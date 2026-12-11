//! Imports C headers by running the toolchain's clang JSON AST dump (`zig cc` or `clang`
//! `-Xclang -ast-dump=json`) and mapping C declarations to Vex types.

use crate::toolchain::Toolchain;
use crate::types::{IntKind, Type, TypeId, TypePool};
use crate::vmm::fnv1a_64;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CFunc {
    pub name: String,
    pub ret: String,
    pub params: Vec<String>,
    pub variadic: bool,
}

/// Declarations imported from a C header, keyed by C name with raw C type spellings; long_32 marks LLP64 targets
/// (Windows) where C long maps to i32/u32.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct CHeader {
    pub header: String,
    pub funcs: HashMap<String, CFunc>,
    pub typedefs: HashMap<String, String>,
    pub records: HashMap<String, Vec<(String, String)>>,
    pub values: HashMap<String, String>,
    /// `long` is 32 bits on the import target (Windows/LLP64).
    #[serde(default)]
    pub long_32: bool,
}

static MEM_HEADER_CACHE: OnceLock<Mutex<HashMap<u64, CHeader>>> = OnceLock::new();

fn mem_cache() -> &'static Mutex<HashMap<u64, CHeader>> {
    MEM_HEADER_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn header_cache_key(header: &str, include_dirs: &[PathBuf], cflags: &[String], tc: &Toolchain) -> u64 {
    let mut buf = Vec::new();
    buf.extend_from_slice(header.as_bytes());
    buf.push(0);
    buf.extend_from_slice(tc.cache_tag().as_bytes());
    buf.push(0);
    for dir in include_dirs {
        buf.extend_from_slice(dir.to_string_lossy().as_bytes());
        buf.push(0);
        let candidate = dir.join(header);
        if let Ok(meta) = std::fs::metadata(&candidate) {
            if let Ok(mtime) = meta.modified()
                && let Ok(dur) = mtime.duration_since(std::time::UNIX_EPOCH)
            {
                buf.extend_from_slice(&dur.as_nanos().to_le_bytes());
            }
            buf.extend_from_slice(&meta.len().to_le_bytes());
        }
    }
    for flag in cflags {
        buf.extend_from_slice(flag.as_bytes());
        buf.push(0);
    }
    fnv1a_64(&buf)
}

/// Runs clang's JSON AST dump on `#include "header"` and collects functions, records, typedefs, enum constants and
/// globals.
pub fn import_header(header: &str, include_dirs: &[PathBuf]) -> Result<CHeader, String> {
    import_header_with_flags(header, include_dirs, &[])
}

/// Imports a header with the auto-detected native toolchain (memory cache only).
pub fn import_header_with_flags(header: &str, include_dirs: &[PathBuf], cflags: &[String]) -> Result<CHeader, String> {
    let tc = Toolchain::detect_default().ok_or("no C toolchain found for importing C headers; run `vex toolchain install`")?;
    import_header_cached(header, include_dirs, cflags, None, &tc)
}

/// Imports a C header via Toolchain::dump_ast with memory and optional disk caching keyed by header mtime, include
/// dirs, cflags, toolchain and target.
pub fn import_header_cached(
    header: &str,
    include_dirs: &[PathBuf],
    cflags: &[String],
    disk_cache_dir: Option<&Path>,
    tc: &Toolchain,
) -> Result<CHeader, String> {
    let key = header_cache_key(header, include_dirs, cflags, tc);
    if let Ok(guard) = mem_cache().lock()
        && let Some(cached) = guard.get(&key)
    {
        return Ok(cached.clone());
    }
    if let Some(dir) = disk_cache_dir {
        let cache_file = dir.join(format!("{key:016x}.json"));
        if let Ok(bytes) = std::fs::read(&cache_file)
            && let Ok(parsed) = serde_json::from_slice::<CHeader>(&bytes)
        {
            if let Ok(mut guard) = mem_cache().lock() {
                guard.insert(key, parsed.clone());
            }
            return Ok(parsed);
        }
    }

    let json = tc.dump_ast(&format!("#include \"{header}\"\n"), include_dirs, cflags)?;
    let root: Node = serde_json::from_slice(&json).map_err(|e| format!("could not parse clang AST JSON: {e}"))?;
    let mut collected = collect(header, &root);
    collected.long_32 = tc.long_is_32();
    if let Ok(mut guard) = mem_cache().lock() {
        guard.insert(key, collected.clone());
    }
    if let Some(dir) = disk_cache_dir
        && std::fs::create_dir_all(dir).is_ok()
        && let Ok(json) = serde_json::to_vec(&collected)
    {
        let _ = std::fs::write(dir.join(format!("{key:016x}.json")), json);
    }
    Ok(collected)
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct Node {
    kind: String,
    id: String,
    name: String,
    #[serde(rename = "type")]
    ty: Option<QualType>,
    inner: Vec<Node>,
    is_implicit: bool,
    variadic: bool,
    tag_used: Option<String>,
    complete_definition: bool,
    decl: Option<DeclRef>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct QualType {
    qual_type: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct DeclRef {
    id: String,
}

impl Node {
    fn qual(&self) -> String {
        self.ty.as_ref().map(|t| t.qual_type.clone()).unwrap_or_default()
    }

    fn children(&self, kind: &str) -> impl Iterator<Item = &Node> {
        self.inner.iter().filter(move |n| n.kind == kind)
    }

    fn fields(&self) -> Vec<(String, String)> {
        self.children("FieldDecl").filter(|f| !f.name.is_empty()).map(|f| (f.name.clone(), f.qual())).collect()
    }
}

fn collect(header: &str, root: &Node) -> CHeader {
    let mut h = CHeader { header: header.to_string(), ..Default::default() };
    let mut records_by_id: HashMap<&str, Vec<(String, String)>> = HashMap::new();
    for node in root.inner.iter().filter(|n| !n.is_implicit) {
        match node.kind.as_str() {
            "FunctionDecl" if !node.name.is_empty() => {
                let q = node.qual();
                let ret = match q.split_once('(') {
                    Some((r, _)) if !q.contains("(*") => r.trim().to_string(),
                    _ => String::new(),
                };
                let params = node.children("ParmVarDecl").map(Node::qual).collect();
                h.funcs.insert(node.name.clone(), CFunc { name: node.name.clone(), ret, params, variadic: node.variadic });
            }
            "RecordDecl" => {
                let fields = node.fields();
                if !node.name.is_empty() && node.complete_definition {
                    let tag = node.tag_used.as_deref().unwrap_or("struct");
                    h.records.insert(format!("{tag} {}", node.name), fields.clone());
                }
                records_by_id.insert(&node.id, fields);
            }
            "TypedefDecl" if !node.name.is_empty() => {
                h.typedefs.insert(node.name.clone(), node.qual());
                let record = node.inner.first().filter(|t| t.kind == "RecordType").and_then(|t| t.decl.as_ref());
                if let Some(fields) = record.and_then(|d| records_by_id.get(d.id.as_str())) {
                    h.records.insert(node.name.clone(), fields.clone());
                }
            }
            "EnumDecl" => {
                for c in node.children("EnumConstantDecl") {
                    h.values.insert(c.name.clone(), "int".to_string());
                }
                if !node.name.is_empty() {
                    h.typedefs.entry(format!("enum {}", node.name)).or_insert_with(|| "int".to_string());
                }
            }
            "VarDecl" if !node.name.is_empty() => {
                h.values.insert(node.name.clone(), node.qual());
            }
            _ => {}
        }
    }
    h
}

fn prim(base: &str, long_32: bool) -> Option<Type> {
    let words: Vec<&str> = base.split_whitespace().filter(|w| *w != "int" || base.split_whitespace().count() == 1).collect();
    let key = words.join(" ");
    Some(match key.as_str() {
        "void" => Type::Void,
        "_Bool" | "bool" => Type::Bool,
        "char" => Type::CChar,
        "signed char" => Type::Int(IntKind::I8),
        "unsigned char" => Type::Int(IntKind::U8),
        "short" | "signed short" => Type::Int(IntKind::I16),
        "unsigned short" => Type::Int(IntKind::U16),
        "int" | "signed" => Type::Int(IntKind::I32),
        "unsigned" => Type::Int(IntKind::U32),
        "long" | "signed long" if long_32 => Type::Int(IntKind::I32),
        "unsigned long" if long_32 => Type::Int(IntKind::U32),
        "long" | "signed long" | "long long" | "signed long long" => Type::Int(IntKind::I64),
        "unsigned long" | "unsigned long long" => Type::Int(IntKind::U64),
        "float" => Type::F32,
        "double" => Type::F64,
        _ => return None,
    })
}

impl CHeader {
    /// Whether the C type spelled `q` is plain data: numbers, enums, and arrays or records (structs) of
    /// plain data, so no pointer can be read out of or smuggled into it. Unions, pointers, function types
    /// and unknown records are not.
    pub fn is_plain_data(&self, q: &str) -> bool {
        self.plain_depth(q, 0)
    }

    fn plain_depth(&self, q: &str, depth: u32) -> bool {
        let q = q.trim();
        if depth > 16 || q.is_empty() || q.contains('*') || q.contains('(') {
            return false;
        }
        if let Some(open) = q.find('[') {
            return self.plain_depth(&q[..open], depth + 1);
        }
        let base: String = q
            .split_whitespace()
            .filter(|w| !matches!(*w, "const" | "volatile" | "restrict" | "__restrict" | "_Nullable" | "_Nonnull"))
            .collect::<Vec<_>>()
            .join(" ");
        if base.starts_with("union ") {
            return false;
        }
        if let Some(fields) = self.records.get(&base) {
            return fields.iter().all(|(_, fq)| self.plain_depth(fq, depth + 1));
        }
        if let Some(under) = self.typedefs.get(&base) {
            return self.plain_depth(under, depth + 1);
        }
        let mut pool = TypePool::default();
        let t = self.resolve(&base, &mut pool);
        matches!(pool.get(t), Type::Void | Type::Bool | Type::Int(_) | Type::F32 | Type::F64 | Type::CChar)
    }

    /// Maps a C type spelling (qualType) to a Vex type; C pointers become nullable, typedefs of primitives collapse.
    pub fn resolve(&self, q: &str, pool: &mut TypePool) -> TypeId {
        self.resolve_depth(q, pool, 0)
    }

    fn resolve_depth(&self, q: &str, pool: &mut TypePool, depth: u32) -> TypeId {
        let q = q.trim();
        if q.is_empty() || q.contains('(') || q.contains('[') || depth > 16 {
            return TypePool::C_UNKNOWN;
        }
        if let Some(star) = q.rfind('*') {
            let after: Vec<&str> = q[star + 1..].split_whitespace().collect();
            if after.iter().any(|w| !matches!(*w, "const" | "restrict" | "volatile" | "_Nullable" | "_Nonnull")) {
                return TypePool::C_UNKNOWN;
            }
            let inner = &q[..star];
            let top_quals = match inner.rfind('*') {
                Some(s) => &inner[s + 1..],
                None => inner,
            };
            let inner_const = top_quals.split_whitespace().any(|w| w == "const");
            let inner_q = inner;
            let pointee = self.resolve_depth(inner_q, pool, depth + 1);
            return pool.ptr(pointee, !inner_const, true);
        }
        let base: String = q
            .split_whitespace()
            .filter(|w| !matches!(*w, "const" | "volatile" | "restrict" | "__restrict" | "_Nullable" | "_Nonnull"))
            .collect::<Vec<_>>()
            .join(" ");
        if let Some(t) = prim(&base, self.long_32) {
            return pool.intern(t);
        }
        if let Some(t) = match base.as_str() {
            // `__size_t` / `__signed_size_t` / `__ptrdiff_t`: predefined sugar clang >= 22 uses in
            // implicit builtin declarations (e.g. `fread`), never declared by a TypedefDecl.
            "size_t" | "__size_t" => Some(IntKind::Usize),
            "ptrdiff_t" | "ssize_t" | "__signed_size_t" | "__ptrdiff_t" => Some(IntKind::Isize),
            "int8_t" => Some(IntKind::I8),
            "int16_t" => Some(IntKind::I16),
            "int32_t" => Some(IntKind::I32),
            "int64_t" => Some(IntKind::I64),
            "uint8_t" => Some(IntKind::U8),
            "uint16_t" => Some(IntKind::U16),
            "uint32_t" => Some(IntKind::U32),
            "uint64_t" => Some(IntKind::U64),
            _ => None,
        } {
            return pool.intern(Type::Int(t));
        }
        if base.starts_with("enum ") {
            return pool.intern(Type::Int(IntKind::I32));
        }
        if base.starts_with("struct ") || base.starts_with("union ") {
            return pool.intern(Type::CNamed(base));
        }
        if let Some(under) = self.typedefs.get(&base) {
            let resolved = self.resolve_depth(under, pool, depth + 1);
            if matches!(pool.get(resolved), Type::Void | Type::Bool | Type::Int(_) | Type::F32 | Type::F64 | Type::CChar) {
                return resolved;
            }
            return pool.intern(Type::CNamed(base));
        }
        if base.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == ' ') {
            return pool.intern(Type::CNamed(base));
        }
        TypePool::C_UNKNOWN
    }
}
