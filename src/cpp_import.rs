//! Imports C++ headers by running the toolchain's clang C++ JSON AST dump
//! (`zig c++` or `clang++` `-Xclang -ast-dump=json -std=c++20 -x c++`) and mapping
//! namespaces, classes, POD structs, methods, constructors, enums, overloads,
//! default arguments, references, and `std::string`/`std::string_view` to Vex types.

use crate::toolchain::Toolchain;
use crate::types::{IntKind, Type, TypeId, TypePool};
use crate::vmm::fnv1a_64;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CppParam {
    pub name: String,
    pub qual_type: String,
    pub has_default: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CppFunc {
    pub name: String,
    pub qualified_name: String,
    pub ns_scope: String,
    pub ret: String,
    pub params: Vec<CppParam>,
    pub variadic: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CppMethod {
    pub name: String,
    pub ret: String,
    pub params: Vec<CppParam>,
    pub is_const: bool,
    pub is_static: bool,
    pub variadic: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CppCtor {
    pub params: Vec<CppParam>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CppRecord {
    pub name: String,
    pub qualified_name: String,
    pub ns_scope: String,
    pub is_pod: bool,
    pub is_abstract: bool,
    pub has_public_dtor: bool,
    pub fields: Vec<(String, String)>,
    pub methods: HashMap<String, Vec<CppMethod>>,
    pub ctors: Vec<CppCtor>,
    pub bases: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CppEnum {
    pub name: String,
    pub qualified_name: String,
    pub ns_scope: String,
    pub scoped: bool,
    pub underlying: IntKind,
    pub constants: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CppVar {
    pub name: String,
    pub qualified_name: String,
    pub ns_scope: String,
    pub qual_type: String,
}

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct CppNamespace {
    pub name: String,
    pub qualified: String,
    pub children: HashMap<String, usize>,
    pub funcs: HashMap<String, Vec<CppFunc>>,
    pub records: HashMap<String, usize>,
    pub enums: HashMap<String, usize>,
    pub enum_consts: HashMap<String, (usize, String)>,
    pub vars: HashMap<String, CppVar>,
}

/// Parsed C++ header declarations (namespaces, POD/opaque records, methods, ctors, enums, globals, typedefs) extracted
/// from Clang's C++ JSON AST.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct CppHeader {
    pub header: String,
    pub namespaces: Vec<CppNamespace>,
    pub records: Vec<CppRecord>,
    pub enums: Vec<CppEnum>,
    pub typedefs: HashMap<String, String>,
    pub record_by_qname: HashMap<String, usize>,
    pub enum_by_qname: HashMap<String, usize>,
    #[serde(default)]
    pub long_32: bool,
}

/// How a C++ `std::string` / `std::string_view` parameter or return type is bridged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StdStringKind {
    /// `std::string_view` (by value or const ref)
    View,
    /// `std::string` (by value)
    Owned,
    /// `const std::string&`
    ConstRef,
}

/// How a single C++ parameter or return type is marshaled across the `extern "C"` shim.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CppParamKind {
    /// Plain value (primitive, pointer, POD struct, enum)
    Direct,
    /// `std::string_view` / `const std::string&` / `std::string` bridged to Vex `string`
    StdString(StdStringKind),
    /// Mutable reference `T&` bridged via `T*`
    MutRef { cpp_inner: String },
    /// Const reference `const T&` where `T` is primitive/POD/enum (passed by value from Vex)
    ConstRefVal { cpp_inner: String },
    /// Const reference `const T&` where `T` is an opaque class (passed as `const T*` from Vex)
    ConstRefPtr { cpp_inner: String },
}

static MEM_CPP_CACHE: OnceLock<Mutex<HashMap<u64, CppHeader>>> = OnceLock::new();

fn mem_cache() -> &'static Mutex<HashMap<u64, CppHeader>> {
    MEM_CPP_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn header_cache_key(header: &str, include_dirs: &[PathBuf], cxxflags: &[String], cpp_std: &str, tc: &Toolchain) -> u64 {
    let mut buf = Vec::new();
    buf.extend_from_slice(b"cpp-v1:");
    buf.extend_from_slice(header.as_bytes());
    buf.push(0);
    buf.extend_from_slice(cpp_std.as_bytes());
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
    for flag in cxxflags {
        buf.extend_from_slice(flag.as_bytes());
        buf.push(0);
    }
    fnv1a_64(&buf)
}

/// Imports and caches a C++ header using clang++ / zig c++ JSON AST dump.
pub fn import_header_cached(
    header: &str,
    include_dirs: &[PathBuf],
    cxxflags: &[String],
    cpp_std: &str,
    disk_cache_dir: Option<&Path>,
    tc: &Toolchain,
) -> Result<CppHeader, String> {
    let key = header_cache_key(header, include_dirs, cxxflags, cpp_std, tc);
    if let Ok(guard) = mem_cache().lock()
        && let Some(cached) = guard.get(&key)
    {
        return Ok(cached.clone());
    }
    if let Some(dir) = disk_cache_dir {
        let cache_file = dir.join(format!("cpp-{key:016x}.json"));
        if let Ok(bytes) = std::fs::read(&cache_file)
            && let Ok(parsed) = serde_json::from_slice::<CppHeader>(&bytes)
        {
            if let Ok(mut guard) = mem_cache().lock() {
                guard.insert(key, parsed.clone());
            }
            return Ok(parsed);
        }
    }

    let json = tc.dump_cpp_ast(&format!("#include \"{header}\"\n"), include_dirs, cxxflags, cpp_std)?;
    let root: Node = serde_json::from_slice(&json).map_err(|e| format!("could not parse clang C++ AST JSON: {e}"))?;
    let mut collected = collect(header, &root, tc.long_is_32());
    collected.long_32 = tc.long_is_32();
    if let Ok(mut guard) = mem_cache().lock() {
        guard.insert(key, collected.clone());
    }
    if let Some(dir) = disk_cache_dir
        && std::fs::create_dir_all(dir).is_ok()
        && let Ok(json) = serde_json::to_vec(&collected)
    {
        let _ = std::fs::write(dir.join(format!("cpp-{key:016x}.json")), json);
    }
    Ok(collected)
}

#[derive(Default)]
struct Node {
    kind: String,
    id: String,
    name: String,
    ty: Option<QualType>,
    inner: Vec<Node>,
    is_implicit: bool,
    is_inline: bool,
    variadic: bool,
    tag_used: Option<String>,
    complete_definition: bool,
    access: Option<String>,
    storage_class: Option<String>,
    is_virtual: bool,
    pure: bool,
    explicitly_defaulted: Option<String>,
    init: Option<String>,
    scoped_enum_tag: Option<String>,
    fixed_underlying_type: Option<QualType>,
    definition_data: Option<DefinitionData>,
    bases: Vec<BaseSpec>,
    decl: Option<DeclRef>,
}

fn needs_inner(kind: &str) -> bool {
    matches!(
        kind,
        "" | "TranslationUnitDecl"
            | "NamespaceDecl"
            | "LinkageSpecDecl"
            | "CXXRecordDecl"
            | "RecordDecl"
            | "ClassTemplateDecl"
            | "ClassTemplateSpecializationDecl"
            | "FunctionDecl"
            | "CXXMethodDecl"
            | "CXXConstructorDecl"
            | "CXXDestructorDecl"
            | "EnumDecl"
            | "TypeAliasDecl"
            | "TypedefDecl"
            | "ElaboratedType"
            | "TemplateSpecializationType"
            | "RecordType"
            | "TypedefType"
            | "UsingType"
    )
}

// Clang's C++ `-ast-dump=json` occasionally emits duplicate keys (notably `"type"`) on
// standard-library AST nodes; a manual Visitor accepts duplicate keys and skips function
// bodies (`CompoundStmt`, expressions) so deeply nested STL headers parse fast and safely.
impl<'de> Deserialize<'de> for Node {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct NodeVisitor;
        impl<'de> serde::de::Visitor<'de> for NodeVisitor {
            type Value = Node;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a Clang AST JSON node object")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Node, A::Error> {
                let mut n = Node::default();
                while let Some(key) = map.next_key::<std::borrow::Cow<'de, str>>()? {
                    match key.as_ref() {
                        "kind" => n.kind = map.next_value()?,
                        "id" => n.id = map.next_value()?,
                        "name" => n.name = map.next_value()?,
                        "type" => {
                            let val: serde_json::Value = map.next_value()?;
                            if let Ok(qt) = serde_json::from_value::<QualType>(val) {
                                n.ty = Some(qt);
                            }
                        }
                        "inner" => {
                            if needs_inner(&n.kind) {
                                n.inner = map.next_value()?;
                            } else {
                                let _ = map.next_value::<serde::de::IgnoredAny>()?;
                            }
                        }
                        "isImplicit" => n.is_implicit = map.next_value()?,
                        "isInline" => n.is_inline = map.next_value()?,
                        "variadic" => n.variadic = map.next_value()?,
                        "tagUsed" => n.tag_used = map.next_value()?,
                        "completeDefinition" => n.complete_definition = map.next_value()?,
                        "access" => n.access = map.next_value()?,
                        "storageClass" => n.storage_class = map.next_value()?,
                        "virtual" => n.is_virtual = map.next_value()?,
                        "pure" => n.pure = map.next_value()?,
                        "explicitlyDefaulted" => n.explicitly_defaulted = map.next_value()?,
                        "init" => n.init = map.next_value()?,
                        "scopedEnumTag" => n.scoped_enum_tag = map.next_value()?,
                        "fixedUnderlyingType" => n.fixed_underlying_type = map.next_value()?,
                        "definitionData" => n.definition_data = map.next_value()?,
                        "bases" => n.bases = map.next_value()?,
                        "decl" => n.decl = map.next_value()?,
                        _ => {
                            let _ = map.next_value::<serde::de::IgnoredAny>()?;
                        }
                    }
                }
                Ok(n)
            }
        }
        deserializer.deserialize_map(NodeVisitor)
    }
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct QualType {
    qual_type: String,
    desugared_qual_type: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct DefinitionData {
    #[serde(rename = "isPOD")]
    is_pod: bool,
    is_trivially_copyable: bool,
    is_polymorphic: bool,
    is_abstract: bool,
    has_user_declared_constructor: bool,
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
struct BaseSpec {
    access: Option<String>,
    #[serde(rename = "type")]
    ty: Option<QualType>,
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

    fn desugared(&self) -> Option<&str> {
        self.ty.as_ref().and_then(|t| t.desugared_qual_type.as_deref())
    }

    fn children(&self, kind: &str) -> impl Iterator<Item = &Node> {
        self.inner.iter().filter(move |n| n.kind == kind)
    }

    fn is_deleted(&self) -> bool {
        self.explicitly_defaulted.as_deref() == Some("deleted")
            || self.inner.iter().any(|c| c.kind == "DeleteAttr")
    }
}

fn qualify(scope: &str, name: &str) -> String {
    if scope.is_empty() { name.to_string() } else { format!("{scope}::{name}") }
}

fn extract_ret_type(func_qual: &str) -> String {
    // Handles `"int (int, int) const"` -> `"int"` and skips function-pointer return types with `(*`.
    match func_qual.split_once('(') {
        Some((r, _)) if !func_qual.contains("(*") => r.trim().to_string(),
        _ => String::new(),
    }
}

fn method_is_const(func_qual: &str) -> bool {
    if let Some((_, after)) = func_qual.rsplit_once(')') {
        after.split_whitespace().any(|w| w == "const")
    } else {
        false
    }
}

fn collect(header: &str, root: &Node, long_32: bool) -> CppHeader {
    let mut h = CppHeader {
        header: header.to_string(),
        namespaces: vec![CppNamespace { name: String::new(), qualified: String::new(), ..Default::default() }],
        long_32,
        ..Default::default()
    };
    let mut spec_by_id: HashMap<String, usize> = HashMap::new();
    collect_ns(&mut h, 0, &root.inner, &mut spec_by_id);
    inherit_base_methods(&mut h);
    recompute_pod_flags(&mut h);
    h
}

fn collect_ns(h: &mut CppHeader, ns_idx: usize, nodes: &[Node], spec_by_id: &mut HashMap<String, usize>) {
    for node in nodes.iter().filter(|n| !n.is_implicit) {
        match node.kind.as_str() {
            "NamespaceDecl" => {
                if node.name.is_empty() || node.is_inline {
                    // Anonymous or inline namespace: flatten into current namespace.
                    collect_ns(h, ns_idx, &node.inner, spec_by_id);
                } else {
                    let child_idx = if let Some(&existing) = h.namespaces[ns_idx].children.get(&node.name) {
                        existing
                    } else {
                        let parent_q = h.namespaces[ns_idx].qualified.clone();
                        let q = qualify(&parent_q, &node.name);
                        let idx = h.namespaces.len();
                        h.namespaces.push(CppNamespace { name: node.name.clone(), qualified: q, ..Default::default() });
                        h.namespaces[ns_idx].children.insert(node.name.clone(), idx);
                        idx
                    };
                    collect_ns(h, child_idx, &node.inner, spec_by_id);
                }
            }
            "LinkageSpecDecl" => {
                // `extern "C" { ... }` or `extern "C++" { ... }`
                collect_ns(h, ns_idx, &node.inner, spec_by_id);
            }
            "FunctionDecl" if !node.name.is_empty() && !node.name.starts_with("operator") => {
                let scope = h.namespaces[ns_idx].qualified.clone();
                let qname = qualify(&scope, &node.name);
                let ret = extract_ret_type(&node.qual());
                let params: Vec<CppParam> = node
                    .children("ParmVarDecl")
                    .enumerate()
                    .map(|(i, p)| CppParam {
                        name: if p.name.is_empty() { format!("arg{i}") } else { p.name.clone() },
                        qual_type: p.qual(),
                        has_default: p.init.is_some(),
                    })
                    .collect();
                let func = CppFunc {
                    name: node.name.clone(),
                    qualified_name: qname,
                    ns_scope: scope,
                    ret,
                    params,
                    variadic: node.variadic,
                };
                let entry = h.namespaces[ns_idx].funcs.entry(node.name.clone()).or_default();
                // Avoid duplicate forward declarations with identical signatures.
                let dup = entry.iter().any(|existing| {
                    existing.params.len() == func.params.len()
                        && existing.params.iter().zip(&func.params).all(|(a, b)| a.qual_type == b.qual_type)
                });
                if !dup {
                    entry.push(func);
                }
            }
            "CXXRecordDecl" | "RecordDecl" if !node.name.is_empty() => {
                let scope = h.namespaces[ns_idx].qualified.clone();
                let qname = qualify(&scope, &node.name);
                let rec = parse_record(node, &node.name, &qname, &scope);
                let idx = if let Some(&existing) = h.record_by_qname.get(&qname) {
                    if node.complete_definition {
                        h.records[existing] = rec;
                    }
                    existing
                } else {
                    let idx = h.records.len();
                    h.records.push(rec);
                    h.record_by_qname.insert(qname, idx);
                    idx
                };
                h.namespaces[ns_idx].records.insert(node.name.clone(), idx);
            }
            "ClassTemplateDecl" => {
                // Record any concrete instantiations Clang produced so `using Alias = T<...>` can find them.
                let scope = h.namespaces[ns_idx].qualified.clone();
                for child in node.children("ClassTemplateSpecializationDecl") {
                    let qname = qualify(&scope, &child.name);
                    let rec = parse_record(child, &child.name, &qname, &scope);
                    let idx = h.records.len();
                    h.records.push(rec);
                    spec_by_id.insert(child.id.clone(), idx);
                }
            }
            "TypeAliasDecl" | "TypedefDecl" if !node.name.is_empty() => {
                let scope = h.namespaces[ns_idx].qualified.clone();
                let qname = qualify(&scope, &node.name);
                let underlying = node.desugared().map(str::to_string).unwrap_or_else(|| node.qual());
                h.typedefs.insert(qname.clone(), underlying.clone());
                if scope.is_empty() {
                    h.typedefs.insert(node.name.clone(), underlying.clone());
                }
                // Check if this alias points to a concrete ClassTemplateSpecializationDecl (e.g. `using IntBox = Box<int>;`).
                if let Some(spec_id) = find_record_decl_id(node)
                    && let Some(&spec_idx) = spec_by_id.get(spec_id)
                {
                    let mut cloned = h.records[spec_idx].clone();
                    cloned.name = node.name.clone();
                    cloned.qualified_name = qname.clone();
                    cloned.ns_scope = scope;
                    let idx = h.records.len();
                    h.records.push(cloned);
                    h.record_by_qname.insert(qname, idx);
                    h.namespaces[ns_idx].records.insert(node.name.clone(), idx);
                } else if let Some(&rec_idx) = h.record_by_qname.get(strip_elaborated(&underlying)) {
                    // Alias to an existing class/struct (e.g. `using Vec = demo::Vec2;`)
                    h.namespaces[ns_idx].records.insert(node.name.clone(), rec_idx);
                } else if let Some(&enum_idx) = h.enum_by_qname.get(strip_elaborated(&underlying)) {
                    h.namespaces[ns_idx].enums.insert(node.name.clone(), enum_idx);
                }
            }
            "EnumDecl" => {
                let scope = h.namespaces[ns_idx].qualified.clone();
                let scoped = node.scoped_enum_tag.is_some();
                let underlying = node
                    .fixed_underlying_type
                    .as_ref()
                    .and_then(|qt| parse_int_kind(&qt.qual_type, h.long_32))
                    .unwrap_or(IntKind::I32);
                let constants: Vec<String> = node.children("EnumConstantDecl").map(|c| c.name.clone()).collect();
                let qname = if node.name.is_empty() { String::new() } else { qualify(&scope, &node.name) };
                let enum_idx = h.enums.len();
                h.enums.push(CppEnum {
                    name: node.name.clone(),
                    qualified_name: qname.clone(),
                    ns_scope: scope.clone(),
                    scoped,
                    underlying,
                    constants: constants.clone(),
                });
                if !node.name.is_empty() {
                    h.enum_by_qname.insert(qname, enum_idx);
                    h.namespaces[ns_idx].enums.insert(node.name.clone(), enum_idx);
                }
                if !scoped {
                    for c in constants {
                        let cq = qualify(&scope, &c);
                        h.namespaces[ns_idx].enum_consts.insert(c, (enum_idx, cq));
                    }
                }
            }
            "VarDecl" if !node.name.is_empty() => {
                let scope = h.namespaces[ns_idx].qualified.clone();
                let qname = qualify(&scope, &node.name);
                h.namespaces[ns_idx].vars.insert(
                    node.name.clone(),
                    CppVar {
                        name: node.name.clone(),
                        qualified_name: qname,
                        ns_scope: scope,
                        qual_type: node.qual(),
                    },
                );
            }
            _ => {}
        }
    }
}

fn find_record_decl_id(node: &Node) -> Option<&str> {
    if node.kind == "RecordType"
        && let Some(d) = &node.decl
        && !d.id.is_empty()
    {
        return Some(d.id.as_str());
    }
    for c in &node.inner {
        if let Some(id) = find_record_decl_id(c) {
            return Some(id);
        }
    }
    None
}

fn parse_record(node: &Node, name: &str, qname: &str, scope: &str) -> CppRecord {
    let mut cur_access = if node.tag_used.as_deref() == Some("class") { "private" } else { "public" };
    let mut fields = Vec::new();
    let mut all_fields_public = true;
    let mut methods: HashMap<String, Vec<CppMethod>> = HashMap::new();
    let mut ctors = Vec::new();
    let mut has_public_dtor = true;

    for child in &node.inner {
        match child.kind.as_str() {
            "AccessSpecDecl" => {
                if let Some(acc) = &child.access {
                    cur_access = match acc.as_str() {
                        "public" => "public",
                        "protected" => "protected",
                        _ => "private",
                    };
                }
            }
            "FieldDecl" if !child.name.is_empty() => {
                if cur_access == "public" {
                    fields.push((child.name.clone(), child.qual()));
                } else {
                    all_fields_public = false;
                }
            }
            "CXXMethodDecl" if !child.is_implicit && !child.name.is_empty() && !child.name.starts_with("operator") => {
                if cur_access == "public" && !child.is_deleted() {
                    let q = child.qual();
                    let ret = extract_ret_type(&q);
                    let is_const = method_is_const(&q);
                    let is_static = child.storage_class.as_deref() == Some("static");
                    let params: Vec<CppParam> = child
                        .children("ParmVarDecl")
                        .enumerate()
                        .map(|(i, p)| CppParam {
                            name: if p.name.is_empty() { format!("arg{i}") } else { p.name.clone() },
                            qual_type: p.qual(),
                            has_default: p.init.is_some(),
                        })
                        .collect();
                    let m = CppMethod { name: child.name.clone(), ret, params, is_const, is_static, variadic: child.variadic };
                    let list = methods.entry(child.name.clone()).or_default();
                    let dup = list.iter().any(|e| {
                        e.is_static == m.is_static
                            && e.is_const == m.is_const
                            && e.params.len() == m.params.len()
                            && e.params.iter().zip(&m.params).all(|(a, b)| a.qual_type == b.qual_type)
                    });
                    if !dup {
                        list.push(m);
                    }
                }
            }
            "CXXConstructorDecl" if !child.is_implicit => {
                if cur_access == "public" && !child.is_deleted() {
                    let params: Vec<CppParam> = child
                        .children("ParmVarDecl")
                        .enumerate()
                        .map(|(i, p)| CppParam {
                            name: if p.name.is_empty() { format!("arg{i}") } else { p.name.clone() },
                            qual_type: p.qual(),
                            has_default: p.init.is_some(),
                        })
                        .collect();
                    ctors.push(CppCtor { params });
                }
            }
            "CXXDestructorDecl" if !child.is_implicit && (cur_access != "public" || child.is_deleted()) => {
                has_public_dtor = false;
            }
            _ => {}
        }
    }

    let dd = node.definition_data.as_ref();
    let is_abstract = dd.is_some_and(|d| d.is_abstract);
    let has_user_ctor = dd.is_some_and(|d| d.has_user_declared_constructor);
    if !has_user_ctor && !is_abstract && node.complete_definition {
        ctors.push(CppCtor { params: Vec::new() });
    }
    let bases: Vec<String> = node
        .bases
        .iter()
        .filter(|b| b.access.as_deref().unwrap_or("public") == "public")
        .filter_map(|b| b.ty.as_ref().map(|t| strip_elaborated(&t.qual_type).to_string()))
        .collect();
    let is_pod = node.complete_definition
        && all_fields_public
        && bases.is_empty()
        && dd.is_some_and(|d| (d.is_pod || d.is_trivially_copyable) && !d.is_polymorphic && !d.is_abstract);

    CppRecord {
        name: name.to_string(),
        qualified_name: qname.to_string(),
        ns_scope: scope.to_string(),
        is_pod,
        is_abstract,
        has_public_dtor,
        fields,
        methods,
        ctors,
        bases,
    }
}

fn inherit_base_methods(h: &mut CppHeader) {
    // Fixed-point propagation of public methods from public base classes (e.g. COM/Slang interfaces).
    let n = h.records.len();
    for _ in 0..8 {
        let mut changed = false;
        for i in 0..n {
            let bases = h.records[i].bases.clone();
            let scope = h.records[i].ns_scope.clone();
            for base_name in bases {
                let Some(bi) = h.lookup_record_idx(&scope, &base_name) else { continue };
                if bi == i {
                    continue;
                }
                let base_methods = h.records[bi].methods.clone();
                for (mname, mlist) in base_methods {
                    let target = h.records[i].methods.entry(mname).or_default();
                    for m in mlist {
                        let exists = target.iter().any(|e| {
                            e.is_static == m.is_static
                                && e.params.len() == m.params.len()
                                && e.params.iter().zip(&m.params).all(|(a, b)| a.qual_type == b.qual_type)
                        });
                        if !exists {
                            target.push(m);
                            changed = true;
                        }
                    }
                }
            }
        }
        if !changed {
            break;
        }
    }
}

fn recompute_pod_flags(h: &mut CppHeader) {
    // A struct is only C23-POD if all its fields are C23-representable POD types (no references,
    // no std::string, no non-POD records, no fixed arrays/function pointers we can't lay out).
    for _ in 0..4 {
        let mut changed = false;
        for i in 0..h.records.len() {
            if !h.records[i].is_pod {
                continue;
            }
            let scope = h.records[i].ns_scope.clone();
            let ok = h.records[i].fields.iter().all(|(_, q)| field_is_c23_pod(h, &scope, q, 0));
            if !ok {
                h.records[i].is_pod = false;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
}

fn field_is_c23_pod(h: &CppHeader, scope: &str, q: &str, depth: u32) -> bool {
    let q = q.trim();
    if q.is_empty() || q.contains('&') || q.contains('(') || q.contains('[') || depth > 16 {
        return false;
    }
    if classify_std_string(q).is_some() {
        return false;
    }
    if q.contains('*') {
        // Any pointer field is trivially a C pointer (void* / T*).
        return true;
    }
    let base = strip_cv_and_tags(q);
    if prim(&base, h.long_32).is_some() || stdint_kind(&base).is_some() {
        return true;
    }
    if h.lookup_enum_idx(scope, &base).is_some() {
        return true;
    }
    if let Some(ri) = h.lookup_record_idx(scope, &base) {
        return h.records[ri].is_pod;
    }
    if let Some(under) = h.lookup_typedef(scope, &base) {
        return field_is_c23_pod(h, scope, under, depth + 1);
    }
    false
}

pub fn classify_std_string(q: &str) -> Option<StdStringKind> {
    let t = q.trim();
    let is_const = t.starts_with("const ") || t.contains(" const");
    let is_ref = t.ends_with('&') && !t.ends_with("&&");
    let core = t.trim_end_matches('&').trim();
    let core = core.strip_prefix("const ").unwrap_or(core).trim();
    let core = core.strip_suffix(" const").unwrap_or(core).trim();
    let core = strip_elaborated(core);

    if core == "std::string_view"
        || core == "std::__1::string_view"
        || core.starts_with("std::basic_string_view<char")
        || core.starts_with("std::__1::basic_string_view<char")
    {
        return Some(StdStringKind::View);
    }
    if core == "std::string"
        || core == "std::__1::string"
        || core.starts_with("std::basic_string<char")
        || core.starts_with("std::__1::basic_string<char")
        || core.starts_with("std::__cxx11::basic_string<char")
    {
        if is_ref {
            return if is_const { Some(StdStringKind::ConstRef) } else { None };
        }
        return Some(StdStringKind::Owned);
    }
    None
}

fn strip_elaborated(s: &str) -> &str {
    let s = s.trim();
    for p in ["struct ", "class ", "enum ", "union "] {
        if let Some(rest) = s.strip_prefix(p) {
            return rest.trim();
        }
    }
    s
}

fn strip_cv_and_tags(q: &str) -> String {
    let cleaned: String = q
        .split_whitespace()
        .filter(|w| !matches!(*w, "const" | "volatile" | "restrict" | "__restrict" | "_Nullable" | "_Nonnull" | "struct" | "class" | "enum" | "union"))
        .collect::<Vec<_>>()
        .join(" ");
    cleaned
}

fn stdint_kind(base: &str) -> Option<IntKind> {
    match base {
        "size_t" | "__size_t" | "std::size_t" => Some(IntKind::Usize),
        "ptrdiff_t" | "ssize_t" | "__signed_size_t" | "__ptrdiff_t" | "std::ptrdiff_t" => Some(IntKind::Isize),
        "int8_t" | "std::int8_t" => Some(IntKind::I8),
        "int16_t" | "std::int16_t" => Some(IntKind::I16),
        "int32_t" | "std::int32_t" => Some(IntKind::I32),
        "int64_t" | "std::int64_t" => Some(IntKind::I64),
        "uint8_t" | "std::uint8_t" => Some(IntKind::U8),
        "uint16_t" | "std::uint16_t" => Some(IntKind::U16),
        "uint32_t" | "std::uint32_t" => Some(IntKind::U32),
        "uint64_t" | "std::uint64_t" => Some(IntKind::U64),
        _ => None,
    }
}

fn parse_int_kind(q: &str, long_32: bool) -> Option<IntKind> {
    let base = strip_cv_and_tags(q);
    if let Some(k) = stdint_kind(&base) {
        return Some(k);
    }
    match prim(&base, long_32) {
        Some(Type::Int(k)) => Some(k),
        _ => None,
    }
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

impl CppHeader {
    pub fn lookup_record_idx(&self, scope: &str, name: &str) -> Option<usize> {
        let name = strip_elaborated(name);
        if let Some(&idx) = self.record_by_qname.get(name) {
            return Some(idx);
        }
        let mut cur = scope;
        loop {
            let cand = qualify(cur, name);
            if let Some(&idx) = self.record_by_qname.get(&cand) {
                return Some(idx);
            }
            match cur.rsplit_once("::") {
                Some((parent, _)) => cur = parent,
                None if !cur.is_empty() => cur = "",
                None => return None,
            }
        }
    }

    pub fn lookup_enum_idx(&self, scope: &str, name: &str) -> Option<usize> {
        let name = strip_elaborated(name);
        if let Some(&idx) = self.enum_by_qname.get(name) {
            return Some(idx);
        }
        let mut cur = scope;
        loop {
            let cand = qualify(cur, name);
            if let Some(&idx) = self.enum_by_qname.get(&cand) {
                return Some(idx);
            }
            match cur.rsplit_once("::") {
                Some((parent, _)) => cur = parent,
                None if !cur.is_empty() => cur = "",
                None => return None,
            }
        }
    }

    pub fn lookup_typedef(&self, scope: &str, name: &str) -> Option<&str> {
        if let Some(v) = self.typedefs.get(name) {
            return Some(v.as_str());
        }
        let mut cur = scope;
        loop {
            let cand = qualify(cur, name);
            if let Some(v) = self.typedefs.get(&cand) {
                return Some(v.as_str());
            }
            match cur.rsplit_once("::") {
                Some((parent, _)) => cur = parent,
                None if !cur.is_empty() => cur = "",
                None => return None,
            }
        }
    }

    /// Resolves a C++ `qual_type` in `scope` to a Vex `TypeId` plus how it is marshaled across the shim.
    pub fn resolve_param(&self, header_idx: usize, scope: &str, q: &str, pool: &mut TypePool) -> (TypeId, CppParamKind) {
        let q = q.trim();
        if let Some(sk) = classify_std_string(q) {
            return (TypePool::STRING, CppParamKind::StdString(sk));
        }
        if let Some(inner_raw) = q.strip_suffix('&').filter(|s| !s.ends_with('&')) {
            let inner_raw = inner_raw.trim();
            let is_const = inner_raw.starts_with("const ") || inner_raw.ends_with(" const");
            let inner_no_const = inner_raw
                .strip_prefix("const ")
                .unwrap_or(inner_raw)
                .strip_suffix(" const")
                .unwrap_or(inner_raw)
                .trim();
            let inner_ty = self.resolve_type(header_idx, scope, inner_no_const, pool);
            let cpp_inner = self.cpp_spell(scope, inner_no_const);
            if is_const {
                // Const ref to opaque class -> const T*; const ref to primitive/POD/enum -> pass by value.
                let is_opaque = matches!(pool.get(inner_ty), Type::CppRecord { record, .. } if !self.records[*record].is_pod);
                if is_opaque {
                    return (pool.ptr(inner_ty, false, false), CppParamKind::ConstRefPtr { cpp_inner });
                }
                return (inner_ty, CppParamKind::ConstRefVal { cpp_inner });
            }
            return (pool.ptr(inner_ty, true, false), CppParamKind::MutRef { cpp_inner });
        }
        (self.resolve_type(header_idx, scope, q, pool), CppParamKind::Direct)
    }

    /// Resolves a C++ return type to a Vex `TypeId` plus shim marshaling kind.
    pub fn resolve_return(&self, header_idx: usize, scope: &str, q: &str, pool: &mut TypePool) -> (TypeId, CppParamKind) {
        let q = q.trim();
        if let Some(sk) = classify_std_string(q) {
            return (TypePool::STRING, CppParamKind::StdString(sk));
        }
        if let Some(inner_raw) = q.strip_suffix('&').filter(|s| !s.ends_with('&')) {
            let inner_raw = inner_raw.trim();
            let is_const = inner_raw.starts_with("const ") || inner_raw.ends_with(" const");
            let inner_no_const = inner_raw
                .strip_prefix("const ")
                .unwrap_or(inner_raw)
                .strip_suffix(" const")
                .unwrap_or(inner_raw)
                .trim();
            let inner_ty = self.resolve_type(header_idx, scope, inner_no_const, pool);
            let cpp_inner = self.cpp_spell(scope, inner_no_const);
            return (pool.ptr(inner_ty, !is_const, false), if is_const { CppParamKind::ConstRefPtr { cpp_inner } } else { CppParamKind::MutRef { cpp_inner } });
        }
        (self.resolve_type(header_idx, scope, q, pool), CppParamKind::Direct)
    }

    /// Spells an unqualified/relative C++ type name as a fully-qualified C++ type when known.
    pub fn cpp_spell(&self, scope: &str, q: &str) -> String {
        let clean = strip_cv_and_tags(q);
        if let Some(ri) = self.lookup_record_idx(scope, &clean) {
            return self.records[ri].qualified_name.clone();
        }
        if let Some(ei) = self.lookup_enum_idx(scope, &clean) {
            return self.enums[ei].qualified_name.clone();
        }
        q.trim().to_string()
    }

    pub fn resolve_type(&self, header_idx: usize, scope: &str, q: &str, pool: &mut TypePool) -> TypeId {
        self.resolve_depth(header_idx, scope, q, pool, 0)
    }

    fn resolve_depth(&self, header_idx: usize, scope: &str, q: &str, pool: &mut TypePool, depth: u32) -> TypeId {
        let q = q.trim();
        if q.is_empty() || q.contains('(') || q.contains('[') || depth > 16 {
            return TypePool::C_UNKNOWN;
        }
        if classify_std_string(q).is_some() {
            return TypePool::STRING;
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
            let pointee = self.resolve_depth(header_idx, scope, inner, pool, depth + 1);
            return pool.ptr(pointee, !inner_const, true);
        }
        let base = strip_cv_and_tags(q);
        if let Some(t) = prim(&base, self.long_32) {
            return pool.intern(t);
        }
        if let Some(k) = stdint_kind(&base) {
            return pool.intern(Type::Int(k));
        }
        if let Some(ei) = self.lookup_enum_idx(scope, &base) {
            return pool.intern(Type::CppEnum { header: header_idx, enum_idx: ei });
        }
        if let Some(ri) = self.lookup_record_idx(scope, &base) {
            return pool.intern(Type::CppRecord { header: header_idx, record: ri });
        }
        if let Some(under) = self.lookup_typedef(scope, &base) {
            let under = under.to_string();
            return self.resolve_depth(header_idx, scope, &under, pool, depth + 1);
        }
        TypePool::C_UNKNOWN
    }
}
