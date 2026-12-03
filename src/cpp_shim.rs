//! Emits the companion `extern "C"` C++ shim file (`vx_cpp_shim.cpp`) for `@cpp_import`.
//!
//! Vex's own generated code stays 100% clean C23 and never includes C++ headers. Only the C++
//! functions, methods, constructors, destructors, globals, and enum constants actually referenced
//! by Vex code get thin `extern "C"` wrappers here, compiled with `zig c++` / `clang++`.

use crate::binder::Sema;
use crate::cpp_import::{CppHeader, CppParamKind, StdStringKind};
use crate::types::{IntKind, Type, TypeId, TypePool};
use std::collections::BTreeSet;
use std::fmt::Write as _;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum CppShimKind {
    FreeFunc { qualified_name: String },
    StaticMethod { record_qname: String, method: String },
    Method { header: usize, record: usize, record_qname: String, method: String, is_const: bool },
    Ctor { header: usize, record: usize, record_qname: String },
    Dtor { header: usize, record: usize, record_qname: String },
    GlobalRead { qualified_name: String },
    EnumConst { qualified_expr: String },
}

#[derive(Clone, Debug)]
pub struct CppShimItem {
    pub c_name: String,
    pub kind: CppShimKind,
    pub params: Vec<(TypeId, CppParamKind)>,
    pub ret: (TypeId, CppParamKind),
}

/// Deterministic C/C++ bridge typedef name for a C++ record `(header, record)`.
pub fn cpp_record_c_name(header: usize, record: usize) -> String {
    format!("vx_cpp_r_{header}_{record}")
}

/// Maps an `IntKind` to its exact C/C++ stdint name.
pub fn int_c_name(k: IntKind) -> &'static str {
    match k {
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

/// Formats a Vex `TypeId` as a C ABI type shared between the C23 emitter and the C++ shim.
pub fn abi_c_type(sema: &Sema, id: TypeId) -> String {
    match sema.types.get(id) {
        Type::Void => "void".into(),
        Type::Bool => "bool".into(),
        Type::CChar => "char".into(),
        Type::Int(k) => int_c_name(*k).into(),
        Type::F32 => "float".into(),
        Type::F64 => "double".into(),
        Type::String => "vx_string".into(),
        Type::Ptr { pointee, mutable, .. } => {
            let base = abi_c_type(sema, *pointee);
            if *mutable { format!("{base}*") } else { format!("const {base}*") }
        }
        Type::CppRecord { header, record } => cpp_record_c_name(*header, *record),
        Type::CppEnum { header, enum_idx } => int_c_name(sema.cpp_headers[*header].enums[*enum_idx].underlying).into(),
        Type::CNamed(n) => n.clone(),
        _ => "void*".into(),
    }
}

/// Formats a Vex `TypeId` as the real C++ type spelling used inside the shim body.
fn real_cpp_type(sema: &Sema, id: TypeId) -> String {
    match sema.types.get(id) {
        Type::Void => "void".into(),
        Type::Bool => "bool".into(),
        Type::CChar => "char".into(),
        Type::Int(k) => int_c_name(*k).into(),
        Type::F32 => "float".into(),
        Type::F64 => "double".into(),
        Type::String => "std::string_view".into(),
        Type::Ptr { pointee, mutable, .. } => {
            let base = real_cpp_type(sema, *pointee);
            if *mutable { format!("{base}*") } else { format!("const {base}*") }
        }
        Type::CppRecord { header, record } => sema.cpp_headers[*header].records[*record].qualified_name.clone(),
        Type::CppEnum { header, enum_idx } => sema.cpp_headers[*header].enums[*enum_idx].qualified_name.clone(),
        Type::CNamed(n) => n.clone(),
        _ => "void*".into(),
    }
}

/// Collects all `(header, record)` pairs referenced by `sema.cpp_used_records` and `sema.cpp_shims`,
/// ordered so POD field dependencies come before enclosing POD structs.
pub fn collect_ordered_records(sema: &Sema) -> Vec<(usize, usize)> {
    let mut visited = BTreeSet::new();
    let mut order = Vec::new();
    let mut roots: BTreeSet<(usize, usize)> = sema.cpp_used_records.iter().copied().collect();
    for item in &sema.cpp_shims {
        match &item.kind {
            CppShimKind::Method { header, record, .. }
            | CppShimKind::Ctor { header, record, .. }
            | CppShimKind::Dtor { header, record, .. } => {
                roots.insert((*header, *record));
            }
            _ => {}
        }
        for (t, _) in &item.params {
            collect_records_in_type(&sema.types, *t, &mut roots);
        }
        collect_records_in_type(&sema.types, item.ret.0, &mut roots);
    }
    for r in roots {
        visit_record(sema, r, &mut visited, &mut order);
    }
    order
}

fn collect_records_in_type(pool: &TypePool, id: TypeId, out: &mut BTreeSet<(usize, usize)>) {
    match pool.get(id) {
        Type::CppRecord { header, record } => {
            out.insert((*header, *record));
        }
        Type::Ptr { pointee, .. } => collect_records_in_type(pool, *pointee, out),
        _ => {}
    }
}

fn visit_record(sema: &Sema, key: (usize, usize), visited: &mut BTreeSet<(usize, usize)>, order: &mut Vec<(usize, usize)>) {
    if !visited.insert(key) {
        return;
    }
    let (hi, ri) = key;
    let hdr = &sema.cpp_headers[hi];
    let rec = &hdr.records[ri];
    if rec.is_pod {
        // Visit any POD struct fields first so C/C++ definitions are in dependency order.
        let mut dummy = sema.types.clone();
        for (_, fq) in &rec.fields {
            let ft = hdr.resolve_type(hi, &rec.ns_scope, fq, &mut dummy);
            let mut deps = BTreeSet::new();
            collect_records_in_type(&dummy, ft, &mut deps);
            for d in deps {
                if d != key {
                    visit_record(sema, d, visited, order);
                }
            }
        }
    }
    order.push(key);
}

/// Emits C/C++ typedef declarations for all used C++ records (POD definitions + opaque forward decls).
pub fn emit_record_typedefs(sema: &Sema, out: &mut String, emit_static_asserts: bool) {
    let ordered = collect_ordered_records(sema);
    // Forward-declare all records first so pointer fields can reference any record.
    for &(hi, ri) in &ordered {
        let cname = cpp_record_c_name(hi, ri);
        let _ = writeln!(out, "typedef struct {cname} {cname};");
    }
    // Emit full struct layouts for POD records.
    for &(hi, ri) in &ordered {
        let hdr = &sema.cpp_headers[hi];
        let rec = &hdr.records[ri];
        if !rec.is_pod {
            continue;
        }
        let cname = cpp_record_c_name(hi, ri);
        let _ = writeln!(out, "struct {cname} {{");
        let mut dummy = sema.types.clone();
        if rec.fields.is_empty() {
            let _ = writeln!(out, "    uint8_t _empty;");
        } else {
            for (fname, fq) in &rec.fields {
                let ft = hdr.resolve_type(hi, &rec.ns_scope, fq, &mut dummy);
                let fty = abi_c_type_with_pool(sema, &dummy, ft);
                let _ = writeln!(out, "    {fty} {fname};");
            }
        }
        let _ = writeln!(out, "}};");
        if emit_static_asserts {
            let _ = writeln!(
                out,
                "static_assert(sizeof({cname}) == sizeof({}), \"Vex POD layout mismatch for {}\");",
                rec.qualified_name, rec.qualified_name
            );
        }
    }
}

fn abi_c_type_with_pool(sema: &Sema, pool: &TypePool, id: TypeId) -> String {
    match pool.get(id) {
        Type::Void => "void".into(),
        Type::Bool => "bool".into(),
        Type::CChar => "char".into(),
        Type::Int(k) => int_c_name(*k).into(),
        Type::F32 => "float".into(),
        Type::F64 => "double".into(),
        Type::String => "vx_string".into(),
        Type::Ptr { pointee, mutable, .. } => {
            let base = abi_c_type_with_pool(sema, pool, *pointee);
            if *mutable { format!("{base}*") } else { format!("const {base}*") }
        }
        Type::CppRecord { header, record } => cpp_record_c_name(*header, *record),
        Type::CppEnum { header, enum_idx } => int_c_name(sema.cpp_headers[*header].enums[*enum_idx].underlying).into(),
        Type::CNamed(n) => n.clone(),
        _ => "void*".into(),
    }
}

/// Emits `extern` C23 prototypes for every C++ shim function into `out`.
pub fn emit_c_prototypes(sema: &Sema, out: &mut String) {
    for item in &sema.cpp_shims {
        let ret = abi_c_type(sema, item.ret.0);
        let mut params = Vec::new();
        match &item.kind {
            CppShimKind::Method { header, record, is_const, .. } => {
                let cname = cpp_record_c_name(*header, *record);
                if *is_const {
                    params.push(format!("const {cname}* _self"));
                } else {
                    params.push(format!("{cname}* _self"));
                }
            }
            CppShimKind::Dtor { header, record, .. } => {
                let cname = cpp_record_c_name(*header, *record);
                params.push(format!("{cname}* _self"));
            }
            _ => {}
        }
        for (i, (pt, _)) in item.params.iter().enumerate() {
            params.push(format!("{} _a{i}", abi_c_type(sema, *pt)));
        }
        let plist = if params.is_empty() { "void".to_string() } else { params.join(", ") };
        let _ = writeln!(out, "extern {ret} {}({plist});", item.c_name);
    }
}

/// Emits the complete `vx_cpp_shim.cpp` file, or `None` if the program has no `@cpp_import`.
pub fn emit_shim(sema: &Sema) -> Option<String> {
    if sema.cpp_includes.is_empty() {
        return None;
    }
    let mut out = String::new();
    out.push_str("// Generated by Vex (@cpp_import shim). Do not edit.\n");
    out.push_str("#include <cstdint>\n");
    out.push_str("#include <cstddef>\n");
    out.push_str("#include <cstdio>\n");
    out.push_str("#include <cstdlib>\n");
    out.push_str("#include <cstring>\n");
    out.push_str("#include <exception>\n");
    out.push_str("#include <string>\n");
    out.push_str("#include <string_view>\n");
    for h in &sema.cpp_includes {
        let _ = writeln!(out, "#include \"{h}\"");
    }
    out.push_str("\nextern \"C\" {\n\n");
    out.push_str("typedef struct vx_string { const uint8_t* ptr; size_t len; } vx_string;\n\n");
    out.push_str("[[noreturn]] static void vx_cpp_panic(const char* msg) {\n");
    out.push_str("    std::fprintf(stderr, \"vex panic (C++): %s\\n\", msg ? msg : \"unknown error\");\n");
    out.push_str("    std::abort();\n");
    out.push_str("}\n\n");

    emit_record_typedefs(sema, &mut out, true);
    out.push('\n');

    for item in &sema.cpp_shims {
        emit_shim_fn(sema, item, &mut out);
    }

    out.push_str("} // extern \"C\"\n");
    Some(out)
}

fn emit_shim_fn(sema: &Sema, item: &CppShimItem, out: &mut String) {
    let ret_c = abi_c_type(sema, item.ret.0);
    let mut sig_params = Vec::new();
    match &item.kind {
        CppShimKind::Method { header, record, is_const, .. } => {
            let cname = cpp_record_c_name(*header, *record);
            if *is_const {
                sig_params.push(format!("const {cname}* _self"));
            } else {
                sig_params.push(format!("{cname}* _self"));
            }
        }
        CppShimKind::Dtor { header, record, .. } => {
            let cname = cpp_record_c_name(*header, *record);
            sig_params.push(format!("{cname}* _self"));
        }
        _ => {}
    }
    for (i, (pt, _)) in item.params.iter().enumerate() {
        sig_params.push(format!("{} _a{i}", abi_c_type(sema, *pt)));
    }
    let _ = writeln!(out, "{ret_c} {}({}) {{", item.c_name, sig_params.join(", "));
    out.push_str("    try {\n");

    // Marshal incoming arguments from C ABI to real C++ expressions.
    let mut call_args = Vec::new();
    for (i, (pt, pk)) in item.params.iter().enumerate() {
        let expr = marshal_arg(sema, *pt, pk, i, out);
        call_args.push(expr);
    }
    let arg_list = call_args.join(", ");

    let call_expr = match &item.kind {
        CppShimKind::FreeFunc { qualified_name } => format!("{qualified_name}({arg_list})"),
        CppShimKind::StaticMethod { record_qname, method } => format!("{record_qname}::{method}({arg_list})"),
        CppShimKind::Method { record_qname, method, is_const, .. } => {
            let cast_ty = if *is_const { format!("const {record_qname}*") } else { format!("{record_qname}*") };
            format!("reinterpret_cast<{cast_ty}>(_self)->{method}({arg_list})")
        }
        CppShimKind::Ctor { record_qname, .. } => format!("new {record_qname}({arg_list})"),
        CppShimKind::Dtor { record_qname, .. } => {
            let _ = writeln!(out, "        delete reinterpret_cast<{record_qname}*>(_self);");
            out.push_str("    } catch (const std::exception& _e) {\n");
            out.push_str("        vx_cpp_panic(_e.what());\n");
            out.push_str("    } catch (...) {\n");
            out.push_str("        vx_cpp_panic(\"uncaught C++ exception\");\n");
            out.push_str("    }\n");
            out.push_str("}\n\n");
            return;
        }
        CppShimKind::GlobalRead { qualified_name } => qualified_name.clone(),
        CppShimKind::EnumConst { qualified_expr } => qualified_expr.clone(),
    };

    emit_return_marshal(sema, item.ret.0, &item.ret.1, &call_expr, out);

    out.push_str("    } catch (const std::exception& _e) {\n");
    out.push_str("        vx_cpp_panic(_e.what());\n");
    out.push_str("    } catch (...) {\n");
    out.push_str("        vx_cpp_panic(\"uncaught C++ exception\");\n");
    out.push_str("    }\n");
    out.push_str("}\n\n");
}

fn marshal_arg(sema: &Sema, ty: TypeId, kind: &CppParamKind, i: usize, out: &mut String) -> String {
    match kind {
        CppParamKind::StdString(StdStringKind::View) => {
            format!("std::string_view(reinterpret_cast<const char*>(_a{i}.ptr), _a{i}.len)")
        }
        CppParamKind::StdString(StdStringKind::Owned | StdStringKind::ConstRef) => {
            format!("std::string(reinterpret_cast<const char*>(_a{i}.ptr), _a{i}.len)")
        }
        CppParamKind::MutRef { cpp_inner } => {
            // `_a{i}` is `T*` in C ABI. If T is a POD struct, we can reinterpret_cast<cpp_inner*>(_a{i}).
            format!("*reinterpret_cast<{cpp_inner}*>(_a{i})")
        }
        CppParamKind::ConstRefPtr { cpp_inner } => {
            format!("*reinterpret_cast<const {cpp_inner}*>(_a{i})")
        }
        CppParamKind::ConstRefVal { .. } | CppParamKind::Direct => match sema.types.get(ty) {
            Type::CppRecord { header, record } => {
                let qn = &sema.cpp_headers[*header].records[*record].qualified_name;
                let _ = writeln!(out, "        {qn} _p{i};");
                let _ = writeln!(out, "        std::memcpy(&_p{i}, &_a{i}, sizeof(_p{i}));");
                format!("_p{i}")
            }
            Type::CppEnum { header, enum_idx } => {
                let qn = &sema.cpp_headers[*header].enums[*enum_idx].qualified_name;
                format!("static_cast<{qn}>(_a{i})")
            }
            Type::Ptr { .. } => {
                let real = real_cpp_type(sema, ty);
                let abi = abi_c_type(sema, ty);
                if real == abi { format!("_a{i}") } else { format!("reinterpret_cast<{real}>(_a{i})") }
            }
            _ => format!("_a{i}"),
        },
    }
}

fn emit_return_marshal(sema: &Sema, ret_ty: TypeId, ret_kind: &CppParamKind, call_expr: &str, out: &mut String) {
    if ret_ty == TypePool::VOID {
        let _ = writeln!(out, "        {call_expr};");
        return;
    }
    match ret_kind {
        CppParamKind::StdString(StdStringKind::View) => {
            let _ = writeln!(out, "        std::string_view _res = {call_expr};");
            let _ = writeln!(out, "        return vx_string{{ reinterpret_cast<const uint8_t*>(_res.data()), _res.size() }};");
        }
        CppParamKind::StdString(StdStringKind::Owned | StdStringKind::ConstRef) => {
            let _ = writeln!(out, "        const std::string& _res = {call_expr};");
            let _ = writeln!(out, "        uint8_t* _buf = static_cast<uint8_t*>(std::malloc(_res.size() + 1));");
            let _ = writeln!(out, "        if (!_buf) vx_cpp_panic(\"out of memory bridging std::string\");");
            let _ = writeln!(out, "        if (_res.size() > 0) std::memcpy(_buf, _res.data(), _res.size());");
            let _ = writeln!(out, "        _buf[_res.size()] = 0;");
            let _ = writeln!(out, "        return vx_string{{ _buf, _res.size() }};");
        }
        CppParamKind::MutRef { .. } | CppParamKind::ConstRefPtr { .. } => {
            let ret_c = abi_c_type(sema, ret_ty);
            let _ = writeln!(out, "        auto& _res = {call_expr};");
            let _ = writeln!(out, "        return reinterpret_cast<{ret_c}>(&_res);");
        }
        CppParamKind::Direct | CppParamKind::ConstRefVal { .. } => match sema.types.get(ret_ty) {
            Type::CppRecord { .. } => {
                let ret_c = abi_c_type(sema, ret_ty);
                let _ = writeln!(out, "        auto _res = {call_expr};");
                let _ = writeln!(out, "        {ret_c} _out;");
                let _ = writeln!(out, "        std::memcpy(&_out, &_res, sizeof(_out));");
                let _ = writeln!(out, "        return _out;");
            }
            Type::CppEnum { header, enum_idx } => {
                let ut = int_c_name(sema.cpp_headers[*header].enums[*enum_idx].underlying);
                let _ = writeln!(out, "        return static_cast<{ut}>({call_expr});");
            }
            Type::Ptr { .. } => {
                let ret_c = abi_c_type(sema, ret_ty);
                let real = real_cpp_type(sema, ret_ty);
                if ret_c == real {
                    let _ = writeln!(out, "        return {call_expr};");
                } else {
                    let _ = writeln!(out, "        return reinterpret_cast<{ret_c}>({call_expr});");
                }
            }
            _ => {
                let _ = writeln!(out, "        return {call_expr};");
            }
        },
    }
}

/// Helper to look up a `CppHeader` field type for POD structs.
pub fn cpp_field_type(headers: &[CppHeader], header: usize, record: usize, field: &str, pool: &mut TypePool) -> Option<TypeId> {
    let hdr = &headers[header];
    let rec = &hdr.records[record];
    let (_, fq) = rec.fields.iter().find(|(n, _)| n == field)?;
    Some(hdr.resolve_type(header, &rec.ns_scope, fq, pool))
}
